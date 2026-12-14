//! Primary-side handling of the private replica handshake.
//!
//! The accepting connection becomes a bounded push stream: the `RREPLSYNC`
//! handshake registers a sink for acknowledged writes and opens one snapshot
//! job, then every socket poll appends at most one bounded snapshot slice until
//! the snapshot is complete and `RREPLEND` is written. No further client
//! commands are interpreted on that connection.

use crate::engine::{
    Execution, RESYNC_BUSY_REPLY, SNAPSHOT_END_COMMAND, SNAPSHOT_LIMIT_REPLY, SnapshotChunk,
    valid_announced_port,
};
use crate::protocol::encode_request;

use super::Session;
use super::command::arity;

impl Session {
    /// True while this connection is an outbound replica stream.
    pub fn is_replicating(&self) -> bool {
        self.replication_link
    }

    /// Handle `RREPLSYNC <listen-port>` from another Rillcache process.
    pub(super) fn replication_sync<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) {
        if arguments.len() != 1 {
            arity("rreplsync", output);
            return;
        }
        if self.replication_link {
            output.extend_from_slice(b"-ERR this connection is already a replication link\r\n");
            return;
        }
        let Some(port) = valid_announced_port(arguments[0]) else {
            output.extend_from_slice(
                b"-ERR RREPLSYNC requires the replica listening port in 1..=65535\r\n",
            );
            return;
        };
        let Some(sender) = self.pubsub_sender.clone() else {
            output.extend_from_slice(b"-ERR replication is unavailable on this connection\r\n");
            return;
        };
        let peer = store.client_address(self.id).unwrap_or_default();
        let Some(start) = store.open_replication(self.id, sender, port, peer) else {
            output.extend_from_slice(RESYNC_BUSY_REPLY);
            return;
        };
        let _ = std::io::Write::write_fmt(
            output,
            format_args!("+FULLRESYNC {} {}\r\n", start.replid, start.offset),
        );
        self.replication_link = true;
        self.snapshot_job = Some(start.job);
    }

    /// Append one bounded snapshot slice, or the terminal marker. Returns true
    /// when this pass produced output that the transport must flush.
    pub(crate) fn pump_replication<E: Execution>(
        &mut self,
        store: &E,
        output: &mut Vec<u8>,
    ) -> bool {
        let Some(job) = self.snapshot_job else {
            return false;
        };
        match store.replication_snapshot_chunk(job, crate::engine::SNAPSHOT_PUMP_BYTES) {
            Some(SnapshotChunk::Data(bytes)) => {
                output.extend_from_slice(&bytes);
                true
            }
            Some(SnapshotChunk::Done) => {
                let mut frame = Vec::new();
                encode_request(&[SNAPSHOT_END_COMMAND], &mut frame);
                output.extend_from_slice(&frame);
                self.snapshot_job = None;
                true
            }
            Some(SnapshotChunk::Error) => {
                output.extend_from_slice(SNAPSHOT_LIMIT_REPLY);
                self.snapshot_job = None;
                self.replication_link = false;
                self.close_requested = true;
                true
            }
            // The owner could not serve this pass; retry on the next poll.
            None => false,
        }
    }
}
