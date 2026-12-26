//! HELLO negotiation, CLIENT metadata/list/kill and connection metadata sync.

use crate::engine::Execution;
use std::io::Write;

use crate::engine::{AuthError, UnblockMode};
use crate::protocol::encode_bulk;

use super::auth::AUTH_THROTTLED;
use super::command::arity;
use super::{MAX_LIBRARY_FIELD_BYTES, MAX_NAME_BYTES, Protocol, ReplyMode, Session};

impl Session {
    pub(super) fn hello<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) {
        let (requested, options) = match arguments.split_first() {
            None => (self.protocol, &[][..]),
            Some((&version, rest)) => {
                let protocol = match version {
                    b"2" => Protocol::Resp2,
                    b"3" => Protocol::Resp3,
                    _ => {
                        output.extend_from_slice(b"-NOPROTO unsupported protocol version\r\n");
                        return;
                    }
                };
                (protocol, rest)
            }
        };
        if arguments.is_empty() {
            self.hello_reply(requested, output);
            return;
        }

        // Parse and validate every option before changing either protocol,
        // metadata or authentication state.
        let mut name = None;
        let mut credentials = None;
        let mut index = 0;
        while index < options.len() {
            if options[index].eq_ignore_ascii_case(b"AUTH") {
                if credentials.is_some() || index + 2 >= options.len() {
                    output.extend_from_slice(b"-ERR syntax error\r\n");
                    return;
                }
                credentials = Some((options[index + 1], options[index + 2]));
                index += 3;
                continue;
            }
            if options[index].eq_ignore_ascii_case(b"SETNAME") {
                if name.is_some()
                    || index + 1 >= options.len()
                    || !valid_metadata(options[index + 1], MAX_NAME_BYTES)
                {
                    output.extend_from_slice(b"-ERR syntax error\r\n");
                    return;
                }
                name = Some(options[index + 1]);
                index += 2;
                continue;
            }
            output.extend_from_slice(b"-ERR syntax error\r\n");
            return;
        }
        if let Some((username, password)) = credentials {
            if self
                .peer_ip
                .is_some_and(|source| store.auth_source_locked(source))
            {
                output.extend_from_slice(AUTH_THROTTLED);
                return;
            }
            match store.authenticate_client_user(self.id, Some(username), password) {
                Ok(name) => {
                    self.authenticated_user = Some(name);
                    self.failed_auth = 0;
                    self.close_requested = false;
                    if let Some(source) = self.peer_ip {
                        store.reset_auth_source(source);
                    }
                }
                Err(AuthError::NoPassword) => {
                    output.extend_from_slice(
                        b"-ERR AUTH <password> called without any password configured for the default user. Are you sure your configuration is correct?\r\n",
                    );
                    return;
                }
                Err(AuthError::WrongPassword) => {
                    output.extend_from_slice(
                        b"-WRONGPASS invalid username-password pair or user is disabled.\r\n",
                    );
                    if let Some(source) = self.peer_ip {
                        store.note_auth_source_failure(source);
                    }
                    self.note_auth_failure(store);
                    return;
                }
                Err(AuthError::ConnectionLimit) => {
                    output.extend_from_slice(b"-ERR max connections reached for user\r\n");
                    return;
                }
                Err(AuthError::Internal) => {
                    output.extend_from_slice(b"-ERR internal authentication error\r\n");
                    return;
                }
            }
        }
        self.protocol = requested;
        if let Some(name) = name {
            self.set_name(name);
        }
        self.hello_reply(requested, output);
    }

    pub(super) fn hello_reply(&self, protocol: Protocol, output: &mut Vec<u8>) {
        // These fields identify this server without claiming a Redis version,
        // modules, replication role, or unsupported capability.
        enum Value<'a> {
            Bulk(&'a [u8]),
            Integer(u64),
        }
        let fields = [
            (b"server".as_slice(), Value::Bulk(b"rillcache")),
            (
                b"version".as_slice(),
                Value::Bulk(env!("CARGO_PKG_VERSION").as_bytes()),
            ),
            (
                b"proto".as_slice(),
                Value::Integer(if protocol == Protocol::Resp3 { 3 } else { 2 }),
            ),
            (b"id".as_slice(), Value::Integer(self.id)),
            (b"mode".as_slice(), Value::Bulk(b"standalone")),
        ];
        if protocol == Protocol::Resp3 {
            output.extend_from_slice(b"%5\r\n");
        } else {
            output.extend_from_slice(b"*10\r\n");
        }
        for (key, value) in fields {
            encode_bulk(Some(key), output);
            match value {
                Value::Bulk(value) => encode_bulk(Some(value), output),
                Value::Integer(value) => {
                    let _ = write!(output, ":{value}\r\n");
                }
            }
        }
    }
    pub(super) fn sync_client_metadata<E: Execution>(&self, store: &E) {
        let user = store.whoami(self.authenticated_user.as_deref());
        store.update_client_metadata(
            self.id,
            self.name.as_deref(),
            self.library_name.as_deref(),
            self.library_version.as_deref(),
            self.protocol == Protocol::Resp3,
            self.no_touch,
            user.as_deref(),
        );
    }
    pub(super) fn client<E: Execution>(
        &mut self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) {
        let Some((subcommand, rest)) = arguments.split_first() else {
            output.extend_from_slice(b"-ERR wrong number of arguments for 'client' command\r\n");
            return;
        };
        if subcommand.eq_ignore_ascii_case(b"HELP") {
            if !rest.is_empty() {
                arity("client|help", output);
                return;
            }
            const HELP: &[&[u8]] = &[
                b"CLIENT <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
                b"GETNAME",
                b"    Return the current connection name.",
                b"GETREDIR",
                b"    Return the tracking redirect id (-1 when tracking is off).",
                b"ID",
                b"    Return the client id.",
                b"INFO",
                b"    Return information about the current client.",
                b"KILL <ip:port> | <id> | USER <username> ...",
                b"    Close matching client connections.",
                b"LIST [TYPE normal|pubsub]",
                b"    Return information about connected clients.",
                b"NO-EVICT ON|OFF",
                b"    Request client eviction protection (clients are never evicted).",
                b"NO-TOUCH ON|OFF",
                b"    Suppress implicit read-side LFU access updates for this connection.",
                b"PAUSE <timeout> [WRITE|ALL]",
                b"    Suspend command processing for the given milliseconds.",
                b"REPLY ON|OFF|SKIP",
                b"    Control command-reply suppression.",
                b"SETINFO <LIB-NAME|LIB-VER> <value>",
                b"    Set client library metadata.",
                b"SETNAME <name>",
                b"    Set the current connection name.",
                b"TRACKINGINFO",
                b"    Return the disabled client-tracking state.",
                b"UNBLOCK <id> [TIMEOUT|ERROR]",
                b"    Unblock a blocked client.",
                b"UNPAUSE",
                b"    Resume command processing.",
                b"HELP",
                b"    Show this help.",
            ];
            let _ = write!(output, "*{}\r\n", HELP.len());
            for line in HELP {
                encode_bulk(Some(line), output);
            }
        } else if subcommand.eq_ignore_ascii_case(b"ID") && rest.is_empty() {
            let _ = write!(output, ":{}\r\n", self.id);
        } else if subcommand.eq_ignore_ascii_case(b"SETNAME") && rest.len() == 1 {
            if !valid_metadata(rest[0], MAX_NAME_BYTES) {
                output.extend_from_slice(b"-ERR invalid client name\r\n");
            } else {
                self.set_name(rest[0]);
                output.extend_from_slice(b"+OK\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"GETNAME") && rest.is_empty() {
            if self.protocol == Protocol::Resp3 && self.name.is_none() {
                output.extend_from_slice(b"_\r\n");
            } else {
                encode_bulk(self.name.as_deref(), output);
            }
        } else if subcommand.eq_ignore_ascii_case(b"SETINFO") && rest.len() == 2 {
            let target = if rest[0].eq_ignore_ascii_case(b"LIB-NAME") {
                &mut self.library_name
            } else if rest[0].eq_ignore_ascii_case(b"LIB-VER") {
                &mut self.library_version
            } else {
                output.extend_from_slice(b"-ERR syntax error\r\n");
                return;
            };
            if !valid_metadata(rest[1], MAX_LIBRARY_FIELD_BYTES) {
                output.extend_from_slice(b"-ERR invalid client metadata\r\n");
            } else {
                *target = Some(rest[1].to_vec());
                output.extend_from_slice(b"+OK\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"PAUSE") {
            if rest.is_empty() || rest.len() > 2 {
                arity("client|pause", output);
                return;
            }
            let Some(timeout) = std::str::from_utf8(rest[0])
                .ok()
                .and_then(|text| text.parse::<i64>().ok())
            else {
                output.extend_from_slice(b"-ERR timeout is not an integer or out of range\r\n");
                return;
            };
            if timeout < 0 {
                output.extend_from_slice(b"-ERR timeout is negative\r\n");
                return;
            }
            let writes_only = match rest.get(1) {
                None => false,
                Some(mode) if mode.eq_ignore_ascii_case(b"WRITE") => true,
                Some(mode) if mode.eq_ignore_ascii_case(b"ALL") => false,
                Some(_) => {
                    output.extend_from_slice(b"-ERR CLIENT PAUSE mode must be WRITE or ALL\r\n");
                    return;
                }
            };
            store.pause_clients(timeout, writes_only);
            output.extend_from_slice(b"+OK\r\n");
        } else if subcommand.eq_ignore_ascii_case(b"UNPAUSE") {
            if !rest.is_empty() {
                arity("client|unpause", output);
                return;
            }
            store.unpause_clients();
            output.extend_from_slice(b"+OK\r\n");
        } else if subcommand.eq_ignore_ascii_case(b"UNBLOCK") {
            if rest.is_empty() || rest.len() > 2 {
                arity("client|unblock", output);
                return;
            }
            let Some(id) = parse_client_id(rest[0]) else {
                output.extend_from_slice(b"-ERR invalid client ID\r\n");
                return;
            };
            let mode = match rest.get(1) {
                None => UnblockMode::Timeout,
                Some(value) if value.eq_ignore_ascii_case(b"TIMEOUT") => UnblockMode::Timeout,
                Some(value) if value.eq_ignore_ascii_case(b"ERROR") => UnblockMode::Error,
                Some(_) => {
                    output.extend_from_slice(
                        b"-ERR CLIENT UNBLOCK reason should be TIMEOUT or ERROR\r\n",
                    );
                    return;
                }
            };
            let requested = store.request_unblock(id, mode);
            let _ = write!(output, ":{}\r\n", u8::from(requested));
        } else if subcommand.eq_ignore_ascii_case(b"NO-TOUCH") {
            if rest.len() != 1 {
                arity("client|no-touch", output);
                return;
            }
            if rest[0].eq_ignore_ascii_case(b"ON") {
                self.no_touch = true;
                output.extend_from_slice(b"+OK\r\n");
            } else if rest[0].eq_ignore_ascii_case(b"OFF") {
                self.no_touch = false;
                output.extend_from_slice(b"+OK\r\n");
            } else {
                output.extend_from_slice(b"-ERR syntax error\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"NO-EVICT") {
            if rest.len() != 1 {
                arity("client|no-evict", output);
                return;
            }
            if rest[0].eq_ignore_ascii_case(b"ON") || rest[0].eq_ignore_ascii_case(b"OFF") {
                // Rejection at max_clients is the only capacity policy; this
                // server never evicts an established client.
                output.extend_from_slice(b"+OK\r\n");
            } else {
                output.extend_from_slice(b"-ERR syntax error\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"GETREDIR") && rest.is_empty() {
            // Client-side caching is unsupported, so no tracking redirect exists.
            output.extend_from_slice(b":-1\r\n");
        } else if subcommand.eq_ignore_ascii_case(b"TRACKINGINFO") && rest.is_empty() {
            output.extend_from_slice(
                b"*6\r\n$5\r\nflags\r\n*1\r\n$3\r\noff\r\n$8\r\nredirect\r\n:-1\r\n$8\r\nprefixes\r\n*0\r\n",
            );
        } else if subcommand.eq_ignore_ascii_case(b"CACHING") {
            if rest.len() != 1 {
                arity("client|caching", output);
                return;
            }
            if rest[0].eq_ignore_ascii_case(b"YES") || rest[0].eq_ignore_ascii_case(b"NO") {
                output.extend_from_slice(
                    b"-ERR CLIENT CACHING can be called only when the client is in tracking mode with OPTIN or OPTOUT mode enabled\r\n",
                );
            } else {
                output.extend_from_slice(b"-ERR syntax error\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"REPLY") {
            if rest.len() != 1 {
                arity("client|reply", output);
                return;
            }
            if rest[0].eq_ignore_ascii_case(b"ON") {
                self.reply_mode = ReplyMode::On;
                output.extend_from_slice(b"+OK\r\n");
            } else if rest[0].eq_ignore_ascii_case(b"OFF") {
                self.reply_mode = ReplyMode::Off;
            } else if rest[0].eq_ignore_ascii_case(b"SKIP") {
                self.reply_mode = ReplyMode::Skip;
            } else {
                output.extend_from_slice(b"-ERR syntax error\r\n");
            }
        } else if subcommand.eq_ignore_ascii_case(b"LIST") {
            self.client_list(store, rest, output);
        } else if subcommand.eq_ignore_ascii_case(b"KILL") {
            self.client_kill(store, rest, output);
        } else if subcommand.eq_ignore_ascii_case(b"INFO") && rest.is_empty() {
            let mut info = format!("id={} db=0", self.id).into_bytes();
            append_info(&mut info, b"name", self.name.as_deref());
            append_info(&mut info, b"lib-name", self.library_name.as_deref());
            append_info(&mut info, b"lib-ver", self.library_version.as_deref());
            let (age, idle, fd, blocked, sub, psub, ssub, addr, laddr, resp, user) =
                match store.client_snapshot(self.id) {
                    Some(snapshot) => (
                        Some(snapshot.age_seconds),
                        Some(snapshot.idle_seconds),
                        snapshot.fd,
                        snapshot.blocked,
                        snapshot.sub,
                        snapshot.psub,
                        snapshot.ssub,
                        Some(snapshot.addr),
                        Some(snapshot.laddr),
                        if snapshot.resp3 { 3 } else { 2 },
                        Some(snapshot.user),
                    ),
                    None => (None, None, -1, false, 0, 0, 0, None, None, 2, None),
                };
            if let Some(addr) = addr.as_deref() {
                append_info(&mut info, b"addr", Some(addr.as_bytes()));
            }
            if let Some(laddr) = laddr.as_deref() {
                append_info(&mut info, b"laddr", Some(laddr.as_bytes()));
            }
            if let Some(age) = age {
                let _ = write!(info, " age={age}");
            }
            if let Some(idle) = idle {
                let _ = write!(info, " idle={idle}");
            }
            let _ = write!(info, " fd={fd}");
            let mut flags = String::new();
            if blocked {
                flags.push('b');
            }
            flags.push(if sub + psub + ssub > 0 { 'P' } else { 'N' });
            if self.no_touch {
                flags.push('T');
            }
            let _ = write!(info, " flags={flags} sub={sub} psub={psub} ssub={ssub}");
            let watch = self.watched.tokens().len();
            let _ = write!(info, " watch={watch}");
            append_info(&mut info, b"resp", Some(resp.to_string().as_bytes()));
            if let Some(user) = user.as_deref() {
                append_info(&mut info, b"user", Some(user));
            }
            encode_bulk(Some(&info), output);
        } else {
            output
                .extend_from_slice(b"-ERR unsupported CLIENT subcommand or invalid arguments\r\n");
        }
    }

    pub(super) fn client_list<E: Execution>(
        &self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) {
        let mut type_filter = None;
        let mut absent_type = false;
        let mut ids: Option<Vec<u64>> = None;
        let mut index = 0;
        while index < arguments.len() {
            if arguments[index].eq_ignore_ascii_case(b"TYPE") {
                let Some(value) = arguments.get(index + 1) else {
                    output.extend_from_slice(b"-ERR syntax error\r\n");
                    return;
                };
                if value.eq_ignore_ascii_case(b"normal") {
                    type_filter = Some(false);
                } else if value.eq_ignore_ascii_case(b"pubsub") {
                    type_filter = Some(true);
                } else if value.eq_ignore_ascii_case(b"master")
                    || value.eq_ignore_ascii_case(b"replica")
                    || value.eq_ignore_ascii_case(b"slave")
                {
                    // Standalone servers have no master/replica clients.
                    absent_type = true;
                } else {
                    output.extend_from_slice(b"-ERR unknown client type\r\n");
                    return;
                }
                index += 2;
            } else if arguments[index].eq_ignore_ascii_case(b"ID") {
                let mut parsed = Vec::new();
                for raw in &arguments[index + 1..] {
                    let Some(id) = parse_client_id(raw) else {
                        output.extend_from_slice(b"-ERR invalid client ID\r\n");
                        return;
                    };
                    parsed.push(id);
                }
                ids = Some(parsed);
                index = arguments.len();
            } else {
                output.extend_from_slice(b"-ERR syntax error\r\n");
                return;
            }
        }
        let snapshots = if absent_type {
            Vec::new()
        } else {
            store.client_snapshots(type_filter)
        };
        let mut text = String::new();
        for snapshot in snapshots {
            if ids.as_ref().is_some_and(|ids| !ids.contains(&snapshot.id)) {
                continue;
            }
            let name = snapshot
                .name
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let lib_name = snapshot
                .library_name
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let lib_version = snapshot
                .library_version
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let user = String::from_utf8_lossy(&snapshot.user);
            let mut flags = String::new();
            if snapshot.blocked {
                flags.push('b');
            }
            flags.push(if snapshot.sub + snapshot.psub + snapshot.ssub > 0 {
                'P'
            } else {
                'N'
            });
            if snapshot.no_touch {
                flags.push('T');
            }
            use std::fmt::Write as _;
            let _ = writeln!(
                text,
                "id={} addr={} laddr={} name={} age={} idle={} fd={} flags={} db=0 sub={} psub={} ssub={} resp={} user={} lib-name={} lib-ver={}",
                snapshot.id,
                snapshot.addr,
                snapshot.laddr,
                name,
                snapshot.age_seconds,
                snapshot.idle_seconds,
                snapshot.fd,
                flags,
                snapshot.sub,
                snapshot.psub,
                snapshot.ssub,
                if snapshot.resp3 { 3 } else { 2 },
                user,
                lib_name,
                lib_version
            );
        }
        encode_bulk(Some(text.as_bytes()), output);
    }

    pub(super) fn client_kill<E: Execution>(
        &self,
        store: &E,
        arguments: &[&[u8]],
        output: &mut Vec<u8>,
    ) {
        if arguments.is_empty() {
            arity("client|kill", output);
            return;
        }
        let legacy = arguments.len() == 1;
        let mut addr_filter: Option<Vec<u8>> = None;
        let mut laddr_filter: Option<Vec<u8>> = None;
        let mut id_filter = None;
        let mut type_filter = None;
        let mut absent_type = false;
        let mut skip_caller = true;
        let mut user_filter: Option<Vec<u8>> = None;
        let mut max_age = None;
        if legacy {
            addr_filter = Some(arguments[0].to_vec());
        } else {
            let mut index = 0;
            while index < arguments.len() {
                let Some(value) = arguments.get(index + 1) else {
                    output.extend_from_slice(b"-ERR syntax error\r\n");
                    return;
                };
                if arguments[index].eq_ignore_ascii_case(b"ID") {
                    let Some(id) = parse_client_id(value) else {
                        output.extend_from_slice(b"-ERR invalid client ID\r\n");
                        return;
                    };
                    id_filter = Some(id);
                } else if arguments[index].eq_ignore_ascii_case(b"ADDR") {
                    addr_filter = Some(value.to_vec());
                } else if arguments[index].eq_ignore_ascii_case(b"LADDR") {
                    laddr_filter = Some(value.to_vec());
                } else if arguments[index].eq_ignore_ascii_case(b"TYPE") {
                    if value.eq_ignore_ascii_case(b"normal") {
                        type_filter = Some(false);
                    } else if value.eq_ignore_ascii_case(b"pubsub") {
                        type_filter = Some(true);
                    } else if value.eq_ignore_ascii_case(b"master")
                        || value.eq_ignore_ascii_case(b"replica")
                        || value.eq_ignore_ascii_case(b"slave")
                    {
                        absent_type = true;
                    } else {
                        output.extend_from_slice(b"-ERR unknown client type\r\n");
                        return;
                    }
                } else if arguments[index].eq_ignore_ascii_case(b"USER") {
                    user_filter = Some(value.to_vec());
                } else if arguments[index].eq_ignore_ascii_case(b"MAXAGE") {
                    let Some(age) = std::str::from_utf8(value)
                        .ok()
                        .and_then(|value| value.parse::<u64>().ok())
                    else {
                        output.extend_from_slice(b"-ERR invalid client MAXAGE\r\n");
                        return;
                    };
                    max_age = Some(age);
                } else if arguments[index].eq_ignore_ascii_case(b"SKIPME") {
                    if value.eq_ignore_ascii_case(b"yes") {
                        skip_caller = true;
                    } else if value.eq_ignore_ascii_case(b"no") {
                        skip_caller = false;
                    } else {
                        output.extend_from_slice(b"-ERR syntax error\r\n");
                        return;
                    }
                } else {
                    output.extend_from_slice(b"-ERR syntax error\r\n");
                    return;
                }
                index += 2;
            }
        }
        let mut ids = Vec::new();
        let snapshots = if absent_type {
            Vec::new()
        } else {
            store.client_snapshots(type_filter)
        };
        for snapshot in snapshots {
            if id_filter.is_some_and(|id| snapshot.id != id) {
                continue;
            }
            if addr_filter
                .as_deref()
                .is_some_and(|addr| snapshot.addr.as_bytes() != addr)
            {
                continue;
            }
            if laddr_filter
                .as_deref()
                .is_some_and(|addr| snapshot.laddr.as_bytes() != addr)
            {
                continue;
            }
            if user_filter
                .as_deref()
                .is_some_and(|user| snapshot.user.as_slice() != user)
            {
                continue;
            }
            if max_age.is_some_and(|age| snapshot.age_ms < age) {
                continue;
            }
            ids.push(snapshot.id);
        }
        let killed = store.client_kill_ids(&ids, if skip_caller { self.id } else { 0 });
        if legacy {
            if killed == 0 {
                output.extend_from_slice(b"-ERR No such client\r\n");
            } else {
                output.extend_from_slice(b"+OK\r\n");
            }
        } else {
            let _ = write!(output, ":{killed}\r\n");
        }
    }
    pub(super) fn set_name(&mut self, name: &[u8]) {
        self.name = (!name.is_empty()).then(|| name.to_vec());
    }
}

pub(super) fn parse_client_id(raw: &[u8]) -> Option<u64> {
    if raw.is_empty() || !raw.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(raw).ok()?.parse().ok()
}

pub(super) fn valid_metadata(bytes: &[u8], maximum: usize) -> bool {
    bytes.len() <= maximum && bytes.iter().all(|byte| (b'!'..=b'~').contains(byte))
}

pub(super) fn append_info(output: &mut Vec<u8>, key: &[u8], value: Option<&[u8]>) {
    if let Some(value) = value {
        output.push(b' ');
        output.extend_from_slice(key);
        output.push(b'=');
        output.extend_from_slice(value);
    }
}

pub(super) fn select(arguments: &[&[u8]], output: &mut Vec<u8>) {
    if arguments.len() != 1
        || arguments[0].is_empty()
        || !arguments[0].iter().all(u8::is_ascii_digit)
    {
        output.extend_from_slice(b"-ERR invalid DB index\r\n");
    } else if arguments[0].iter().all(|byte| *byte == b'0') {
        output.extend_from_slice(b"+OK\r\n");
    } else {
        output.extend_from_slice(b"-ERR DB index is out of range\r\n");
    }
}
