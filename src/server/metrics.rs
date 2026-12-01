//! Opt-in, read-only OpenMetrics listener.
//!
//! The endpoint is deliberately tiny: one bounded HTTP/1.1 request per
//! connection, a fixed-cardinality text body rendered from the same `INFO`
//! counters operators already read, and no labels for keys, users or command
//! names. It binds only to a loopback address so the documented contract is
//! "bind loopback and scrape locally or through a sidecar" rather than a second
//! authenticated public surface.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crate::engine::Store;

const MAX_REQUEST_BYTES: usize = 8192;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const CLIENT_TIMEOUT: Duration = Duration::from_secs(2);
const ACCEPT_POLL: Duration = Duration::from_millis(10);

pub(super) fn serve(
    listener: TcpListener,
    store: Arc<Store>,
    local_stop: Arc<AtomicBool>,
    outer_stop: Arc<AtomicBool>,
) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    while !local_stop.load(Ordering::Acquire) && !outer_stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                let store = Arc::clone(&store);
                let _ = handle(stream, &store);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn handle(mut stream: TcpStream, store: &Store) -> io::Result<()> {
    stream.set_read_timeout(Some(CLIENT_TIMEOUT))?;
    stream.set_write_timeout(Some(CLIENT_TIMEOUT))?;
    let request = read_request(&mut stream)?;
    let (status, content_type, body) = match request {
        None => (
            "400 Bad Request",
            "text/plain; charset=utf-8",
            "bad request\n".to_owned(),
        ),
        Some(path) if path == "/metrics" => (
            "200 OK",
            "application/openmetrics-text; version=1.0.0; charset=utf-8",
            render(store),
        ),
        Some(_) => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            "not found\n".to_owned(),
        ),
    };
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(io::Error::other("metrics response exceeded its bound"));
    }
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(response.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

/// Read one bounded request and return its path when the request line is a
/// plain GET. Other methods and malformed framing return `Ok(None)`.
fn read_request(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_REQUEST_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "request too large",
            ));
        }
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let text = std::str::from_utf8(&buffer)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "request is not UTF-8"))?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();
    let version = parts.next().unwrap_or_default();
    if method != "GET" || !version.starts_with("HTTP/1.") || parts.next().is_some() {
        return Ok(None);
    }
    Ok(Some(path.split('?').next().unwrap_or_default().to_owned()))
}

/// Render the fixed metric set from one internal `INFO all` snapshot and the
/// aggregate latency histogram. Internal `Store::execute` dispatch bypasses the
/// session epilogue, so rendering does not increment the counters it reports.
fn render(store: &Store) -> String {
    let mut info = Vec::new();
    store.execute(&[b"INFO", b"all"], &mut info);
    let text = String::from_utf8_lossy(&info).into_owned();
    let fields = parse_info(&text);
    let mut out = String::with_capacity(4096);
    counter(
        &mut out,
        "rillcache_commands_processed_total",
        "Commands dispatched since process start.",
        field(&fields, "total_commands_processed"),
    );
    counter(
        &mut out,
        "rillcache_connections_received_total",
        "Connections accepted since process start.",
        field(&fields, "total_connections_received"),
    );
    counter(
        &mut out,
        "rillcache_connections_rejected_total",
        "Connections rejected by admission since process start.",
        field(&fields, "rejected_connections"),
    );
    counter(
        &mut out,
        "rillcache_expired_keys_total",
        "Main keys expired since process start.",
        field(&fields, "expired_keys"),
    );
    counter(
        &mut out,
        "rillcache_expired_subkeys_total",
        "Hash-field deadlines reclaimed since process start.",
        field(&fields, "expired_subkeys"),
    );
    counter(
        &mut out,
        "rillcache_evicted_keys_total",
        "Keys evicted by the payload-budget policy since process start.",
        field(&fields, "evicted_keys"),
    );
    counter(
        &mut out,
        "rillcache_errors_total",
        "Error replies recorded in the bounded errorstats table since process start.",
        error_total(&fields),
    );
    counter(
        &mut out,
        "rillcache_ocsp_refresh_attempts_total",
        "OCSP refresh passes started.",
        field(&fields, "ocsp_refresh_attempts"),
    );
    counter(
        &mut out,
        "rillcache_ocsp_refresh_successes_total",
        "OCSP staples validated and published.",
        field(&fields, "ocsp_refresh_successes"),
    );
    counter(
        &mut out,
        "rillcache_ocsp_refresh_failures_total",
        "OCSP refresh passes that published nothing.",
        field(&fields, "ocsp_refresh_failures"),
    );
    gauge(
        &mut out,
        "rillcache_ocsp_staple_expires_at_seconds",
        "Unix expiry of the served OCSP staple (0 when none).",
        field(&fields, "ocsp_staple_expires_at"),
    );
    counter(
        &mut out,
        "rillcache_audit_log_write_failures_total",
        "Audit log write failures since process start.",
        field(&fields, "audit_log_write_failures"),
    );
    counter(
        &mut out,
        "rillcache_audit_syslog_write_failures_total",
        "Audit syslog send failures since process start.",
        field(&fields, "audit_syslog_write_failures"),
    );
    gauge(
        &mut out,
        "rillcache_connected_clients",
        "Currently admitted client connections.",
        field(&fields, "connected_clients"),
    );
    gauge(
        &mut out,
        "rillcache_blocked_clients",
        "Clients currently blocked on a data command.",
        field(&fields, "blocked_clients"),
    );
    gauge(
        &mut out,
        "rillcache_max_clients",
        "Configured admission ceiling for client connections.",
        field(&fields, "maxclients"),
    );
    gauge(
        &mut out,
        "rillcache_keys",
        "Currently live keys in database 0.",
        db0(&fields, "keys"),
    );
    gauge(
        &mut out,
        "rillcache_expiring_keys",
        "Live keys with a key deadline in database 0.",
        db0(&fields, "expires"),
    );
    gauge(
        &mut out,
        "rillcache_avg_ttl_milliseconds",
        "Average remaining key TTL in milliseconds, or zero with no expiring keys.",
        db0(&fields, "avg_ttl"),
    );
    gauge(
        &mut out,
        "rillcache_payload_bytes",
        "Admitted key and value bytes, not allocator or RSS usage.",
        field(&fields, "rillcache_payload_bytes"),
    );
    gauge(
        &mut out,
        "rillcache_payload_limit_bytes",
        "Configured key and value payload budget.",
        field(&fields, "rillcache_payload_limit_bytes"),
    );
    if let Some(resident) = fields
        .get("used_memory_rss")
        .and_then(|value| value.parse::<u64>().ok())
    {
        gauge(
            &mut out,
            "rillcache_resident_memory_bytes",
            "Process resident set from the platform probe; includes shared pages and allocator overhead.",
            resident,
        );
    }
    gauge(
        &mut out,
        "rillcache_pubsub_channels",
        "Current non-sharded Pub/Sub channels with subscribers.",
        field(&fields, "pubsub_channels"),
    );
    gauge(
        &mut out,
        "rillcache_pubsub_patterns",
        "Current non-sharded Pub/Sub patterns with subscribers.",
        field(&fields, "pubsub_patterns"),
    );
    gauge(
        &mut out,
        "rillcache_aof_enabled",
        "1 when the private append-only journal is enabled, otherwise 0.",
        field(&fields, "aof_enabled"),
    );
    if field(&fields, "aof_enabled") == 1 {
        gauge(
            &mut out,
            "rillcache_aof_rewrite_in_progress",
            "1 while a cooperative journal rewrite is running.",
            field(&fields, "aof_rewrite_in_progress"),
        );
        gauge(
            &mut out,
            "rillcache_aof_rewrite_keys_done",
            "Stable snapshot keys copied by the active journal rewrite.",
            field(&fields, "aof_rewrite_keys_done"),
        );
        gauge(
            &mut out,
            "rillcache_aof_rewrite_keys_total",
            "Keys admitted to the active journal rewrite snapshot.",
            field(&fields, "aof_rewrite_keys_total"),
        );
        gauge(
            &mut out,
            "rillcache_aof_last_bgrewrite_ok",
            "1 when the last journal rewrite completed without error.",
            u64::from(
                fields
                    .get("aof_last_bgrewrite_status")
                    .copied()
                    .unwrap_or("ok")
                    == "ok",
            ),
        );
        gauge(
            &mut out,
            "rillcache_aof_last_write_ok",
            "1 when the last journal write completed without error.",
            u64::from(fields.get("aof_last_write_status").copied().unwrap_or("ok") == "ok"),
        );
        if let Some(size) = fields
            .get("aof_current_size")
            .and_then(|value| value.parse::<u64>().ok())
        {
            gauge(
                &mut out,
                "rillcache_aof_current_size_bytes",
                "Current journal size in bytes.",
                size,
            );
        }
    }
    render_latency(&mut out, store);
    out.push_str("# EOF\n");
    out
}

fn counter(out: &mut String, name: &str, help: &str, value: u64) {
    out.push_str(&format!(
        "# HELP {name} {help}\n# TYPE {name} counter\n{name} {value}\n"
    ));
}

fn gauge(out: &mut String, name: &str, help: &str, value: u64) {
    out.push_str(&format!(
        "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value}\n"
    ));
}

fn render_latency(out: &mut String, store: &Store) {
    let (counts, usec, total) = store.metrics_latency_histogram();
    out.push_str(
        "# HELP rillcache_command_latency_seconds Command-dispatch latency as a bounded logarithmic histogram.\n# TYPE rillcache_command_latency_seconds histogram\n",
    );
    let mut cumulative = 0u64;
    for (index, count) in counts.iter().enumerate() {
        cumulative = cumulative.saturating_add(*count);
        let upper_us = if index == 0 {
            0
        } else {
            1u64.checked_shl(u32::try_from(index).unwrap_or(u32::MAX))
                .map_or(u64::MAX, |value| value.saturating_sub(1))
        };
        out.push_str(&format!(
            "rillcache_command_latency_seconds_bucket{{le=\"{}\"}} {cumulative}\n",
            boundary_seconds(upper_us)
        ));
    }
    out.push_str(&format!(
        "rillcache_command_latency_seconds_bucket{{le=\"+Inf\"}} {total}\n"
    ));
    out.push_str(&format!(
        "rillcache_command_latency_seconds_sum {}\n",
        boundary_seconds(usec)
    ));
    out.push_str(&format!(
        "rillcache_command_latency_seconds_count {total}\n"
    ));
}

fn boundary_seconds(micros: u64) -> String {
    if micros == 0 {
        return "0".to_owned();
    }
    let mut text = format!("{:.6}", micros as f64 / 1_000_000.0);
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn parse_info(text: &str) -> BTreeMap<&str, &str> {
    let mut fields = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            fields.insert(name, value);
        }
    }
    fields
}

fn field(fields: &BTreeMap<&str, &str>, name: &str) -> u64 {
    fields
        .get(name)
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
}

fn db0(fields: &BTreeMap<&str, &str>, key: &str) -> u64 {
    let Some(value) = fields.get("db0") else {
        return 0;
    };
    let line = value.strip_prefix("db0:").unwrap_or(value);
    line.split(',')
        .find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name == key).then(|| value.parse::<u64>().ok()).flatten()
        })
        .unwrap_or(0)
}

fn error_total(fields: &BTreeMap<&str, &str>) -> u64 {
    fields
        .iter()
        .filter(|(name, _)| name.starts_with("errorstat_"))
        .fold(0u64, |total, (_, value)| {
            total.saturating_add(value.parse::<u64>().unwrap_or(0))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Server\r\nrillcache_version:0.1.0\r\n# Memory\r\nrillcache_payload_bytes:42\r\nrillcache_payload_limit_bytes:1000\r\nused_memory_rss:8192\r\n# Stats\r\ntotal_connections_received:3\r\ntotal_commands_processed:9\r\nrejected_connections:1\r\nexpired_keys:2\r\nexpired_subkeys:1\r\nevicted_keys:4\r\npubsub_channels:1\r\npubsub_patterns:0\r\naudit_log_write_failures:0\r\naudit_syslog_write_failures:0\r\n# Keyspace\r\ndb0:keys=5,expires=2,avg_ttl=3000,subexpiry=0\r\n# Clients\r\nconnected_clients:2\r\nblocked_clients:1\r\nmaxclients:128\r\n# Persistence\r\nloading:0\r\naof_enabled:1\r\naof_rewrite_in_progress:0\r\naof_rewrite_phase:none\r\naof_rewrite_keys_done:0\r\naof_rewrite_keys_total:0\r\naof_last_bgrewrite_status:ok\r\naof_last_write_status:ok\r\naof_current_size:99\r\n# Errorstats\r\nerrorstat_ERR:2\r\nerrorstat_WRONGTYPE:1\r\n";

    #[test]
    fn parser_reads_fixed_fields_and_db0() {
        let fields = parse_info(SAMPLE);
        assert_eq!(field(&fields, "total_commands_processed"), 9);
        assert_eq!(db0(&fields, "keys"), 5);
        assert_eq!(db0(&fields, "expires"), 2);
        assert_eq!(db0(&fields, "avg_ttl"), 3000);
        assert_eq!(error_total(&fields), 3);
    }

    #[test]
    fn boundaries_are_stable_decimal_seconds() {
        assert_eq!(boundary_seconds(0), "0");
        assert_eq!(boundary_seconds(1), "0.000001");
        assert_eq!(boundary_seconds(1_500_000), "1.5");
        assert_eq!(boundary_seconds(1_000_000_000), "1000");
        assert_eq!(boundary_seconds(2_147_483_647), "2147.483647");
    }
}
