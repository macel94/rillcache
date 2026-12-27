# Statistics and INFO observability

Rillcache exposes a deliberately small set of server counters through
`INFO stats` (also included by `INFO` and `INFO all`), a bounded per-command
table through `INFO commandstats`, and bounded reply-code counts through
`INFO errorstats`. Values are process-local and reset on restart. There is no
Prometheus endpoint, latency histogram or per-link replication traffic statistics.
`SLOWLOG` and `LATENCY` provide bounded, process-local timing as described below.
`MONITOR` provides a bounded live command stream for debugging.

## Error statistics

`INFO errorstats` (and `INFO all`) returns a `# Errorstats` block with one
`errorstat_<CODE>:count` line per error code seen at command dispatch, such as
`ERR`, `WRONGTYPE`, `NOAUTH` or `NOPERM`. Codes are the bounded first token of the
error reply (at most 32 bytes), the table is capped at 64 distinct codes, and
`CONFIG RESETSTAT` clears retained samples; the `RESETSTAT` command itself may
be recorded after the clearing point because command accounting is its epilogue. Protocol-level framing
errors are not command replies and are not counted.

## Fields

| Field | Meaning |
| --- | --- |
| `total_connections_received` | TCP sockets accepted by the listener, including a socket rejected because `max_clients` was already full |
| `total_commands_processed` | Client command dispatches admitted to `Session::execute`; includes session/pub-sub/admin commands and `INFO` itself |
| `total_net_input_bytes` | RESP connection bytes actually read at the application boundary from accepted TCP/TLS/Unix listeners; plain bytes on TCP/Unix and decrypted plaintext bytes on TLS (not estimated request sizes or encrypted TLS records/handshake bytes). Includes partial reads, non-command/framing traffic, inline commands, protocol-error input and accepted replication-link input; excludes the metrics HTTP listener, outbound replica links and healthcheck-process I/O. |
| `total_net_output_bytes` | RESP connection bytes actually written at the application boundary to accepted TCP/TLS/Unix listeners; plain bytes successfully written on TCP/Unix and plaintext bytes accepted by the TLS application stream on TLS (not encrypted wire bytes or estimated reply lengths). Successful partial writes are counted once per returned/accepted chunk; includes status/error/protocol replies, empty pipelines and accepted replication streams; excludes the metrics HTTP listener and outbound replica links. |
| `rejected_connections` | Accepted sockets closed with `ERR max number of clients reached` |
| `command_budget_rejections` | Commands refused by an enabled global/per-user command budget; the command was not executed or recorded |
| `expired_keys` | Live keys removed by lazy expiration or the bounded maintenance reaper |
| `expired_subkeys` | Hash fields removed by lazy per-field TTL expiry (Redis 7.4 `expired_subkeys`) |
| `evicted_keys` | Keys removed by an enabled payload-budget eviction policy |
| `pubsub_channels` | Distinct channels with at least one live subscription |
| `pubsub_patterns` | Number of distinct active subscription patterns |
| `pubsub_queue_full_drops` | Process-lifetime failed Pub/Sub enqueue attempts due to a full subscriber queue. Excludes disconnected queues and does not reset on `CONFIG RESETSTAT`. |

`INFO keyspace` reports `keys`, `expires`, `avg_ttl` (exact mean remaining
milliseconds across live keys with a deadline, `0` when none) and `subexpiry`
(the number of live hash keys with at least one field deadline). `expired_subkeys` resets with
`CONFIG RESETSTAT`; `subexpiry` is live state and is not a counter.

The [overload policy](overload-policy.md) lists the enforced admission,
frame-assembly, write-stall and command-budget thresholds. A connection shed by
the write-stall deadline disappears from `connected_clients` and its admission
slot becomes reusable; the shedding itself is silent at the protocol level and
has no dedicated counter. `command_budget_rejections` counts only refused
commands, and resets with `CONFIG RESETSTAT` like the other counters.

`INFO clients` reports `connected_clients` (the process-local registry size),
`cluster_connections:0` and `maxclients` (the live connection limit, changeable
through `CONFIG SET maxclients`). `CLIENT LIST` exposes per-connection address/name/user/
RESP/subscription metadata.

`INFO memory` and `INFO all` report `rillcache_payload_headroom_bytes`: the
logical key/value limit minus the accounted payload, with a minimum of zero.
This is not RSS, cgroup or allocator headroom, nor a promise that any particular
write will fit.

`INFO memory` also reports the live `maxmemory_policy` and `notify_keyspace_events`,
plus `used_memory_rss`/`used_memory_rss_human` from Linux `/proc/self/status`
and an explicit `used_memory_rss_scope`. RSS is an observation: it includes
allocator, index, thread, socket and shared pages, and is not used for payload
admission or `maxmemory` enforcement. On platforms without a readable resident
set the value is `0` and the scope says `unavailable_on_this_platform`.
When a cgroup v2 (or v1 fallback) memory file is readable, `INFO memory` also
reports `used_memory_cgroup`, `used_memory_cgroup_human`, `max_memory_cgroup`
(`-1` when the limit is `max`/effectively unlimited), `max_memory_cgroup_human`
and `used_memory_cgroup_scope`. These fields are observational only and are not
used for admission, eviction or OOM handling; they are absent when no cgroup
memory files are readable. `MEMORY MALLOC-STATS` returns a short text stating
that the Rust system allocator exposes no internal statistics; `MEMORY PURGE`
replies `+OK` because there is no rillcache-owned pool to force-purge.
`MEMORY STATS` reports the RSS pair under
`used_memory_rss` / `used_memory_rss_human` with `rillcache.rss.scope` and, when
readable, the same cgroup current/limit pair with `rillcache.cgroup.scope`. `evicted_keys` resets with
`CONFIG RESETSTAT`; the policy itself does not.

## INFO commandstats

`INFO commandstats` (and the commandstats block of `INFO all`) lists only
commands with at least one recorded network dispatch. Each line uses the Redis
shape `cmdstat_<name>:calls=<n>,usec=<n>,usec_per_call=<n>,rejected_calls=<n>,failed_calls=<n>`.

Recording is **opt-in** because the merge gate requires the default dispatch path
to stay free of the per-command lookup and atomic updates. `CONFIG SET
commandstats-enabled yes` starts recording (default `no`); `CONFIG GET
commandstats-enabled` reports the live setting. Enabling begins from an empty
table on each disabled-to-enabled transition; setting `yes` while already enabled
does not reset it. Disabling keeps the existing counters readable until reset or
re-enable. Disabled commandstats performs no lookup, counter update or extra
elapsed-clock read; ordinary commands need no instrumentation timer when all
observers are disabled. A client-pause query also checks the existing atomic
zero-deadline sentinel before sampling wall time; nonzero pause states retain
their existing deadline/mode and concurrency behavior. CONFIG outside MULTI and
EXEC retain timing when needed to observe a commandstats enable during their own
dispatch, including a queued CONFIG applied by EXEC. That enabling EXEC counts
once; its individually queued commands do not.

Basic PING/GET/SET/ECHO dispatch precedes unrelated extension probes. The session
shortcut applies only after authentication/ACL and subscriber checks and outside
MULTI; RESP2 subscriber PING and RESP3 framing retain their original paths. This
is targeted dispatch work reduction, not an all-command performance claim.

- `calls` counts dispatches through a client `Session`; direct embedded
  `Store::execute` calls and commands executed inside `MULTI` are not counted
  separately. `EXEC` is counted once.
- `usec` is measured around client dispatch. Blocking wait time is excluded: a
  blocked command is accounted when it blocks, unlike `SLOWLOG`, which records
  the full wait. A blocked command that disconnects before completion keeps its
  call count but contributes only pre-block time.
- `failed_calls` counts replies whose top-level RESP frame is an error.
  `rejected_calls` counts the subset rejected with `NOAUTH` or `NOPERM`.
- Unknown commands are not tracked. Subcommands share their top-level command
  name. `INFO commandstats` does not include its own in-progress call.
- Counters are relaxed atomics and may be observed slightly asynchronously
  across worker threads. They are diagnostic, not a billing ledger.

## INFO latencystats

Enabling `commandstats-enabled` also records a bounded 32-bucket logarithmic
per-command latency histogram from the same dispatch timer. `INFO latencystats`
(and `INFO all`) emits one line per command with measured calls:

```text
latency_percentiles_usec_ping:p50=15,p99=31,p99.9=63
```

Values are microseconds and are the upper bounds of the bucket containing each
percentile, not exact HDR percentiles. Bucket zero is zero microseconds; bucket
n covers `2^(n-1)..=2^n-1` up to a saturating last bucket. Commands without
recorded calls are omitted, the disabled state returns an empty section,
`CONFIG RESETSTAT` clears the histograms, and enabling commandstats starts fresh.
No timer, histogram update or latency distribution exists while the collector is
disabled. `LATENCY HISTOGRAM` exposes the same buckets through the `LATENCY`
command.

`INFO server`, `memory` and `keyspace` remain available. Payload fields
(`rillcache_payload_*`, `total.allocated`, `dataset.bytes`) are logical key/value
accounting; process RSS is reported separately and is not allocator `used_memory`.
`used_memory` itself is not fabricated. Counters deliberately include no keyspace
hit/miss, CPU, latency, fork or replication-offset fields because those values
are not measured; the connection byte totals above are measured at the RESP
application boundary as defined in the field table. Missing fields are honest
gaps, not zero claims. This RSS field does not enforce a memory bound;
`maxmemory` remains a payload budget.

## SLOWLOG

`SLOWLOG GET [count]`, `SLOWLOG LEN`, `SLOWLOG RESET` and `SLOWLOG HELP` expose
the most recent commands whose measured duration reached
`slowlog-log-slower-than` microseconds. `GET` returns the newest entries first,
defaults to 10, treats `-1` as all entries and `0` as an empty array. Each entry
is `[id, unix_seconds, duration_us, argv, client_address, client_name]`.

`CONFIG GET slowlog-log-slower-than slowlog-max-len` reports the active values and
`CONFIG SET` updates them at runtime. The default threshold is 10000 microseconds
and the default maximum length is 128 entries. A negative threshold disables
recording; a zero maximum length clears and disables recording. The maximum length
is bounded at 1,000,000 entries, and lowering it trims the log immediately.
Client address/name lookup and cloning happen only after a measured command
passes the duration threshold, not for every fast command.

Retention is deliberately bounded independently of request size: at most 32
arguments are kept, with the last slot replaced by
`... (N more arguments)`, and each argument is cut at 128 bytes with a
`... (N more bytes)` suffix. `AUTH`, `HELLO AUTH`, sensitive `CONFIG SET` values
and `ACL SETUSER`/`DELUSER`/`GETUSER` arguments are stored as `(redacted)`.

Durations are measured around a client command, so a blocking command records
the total wait until it succeeds or times out. Commands queued inside `MULTI` are
not logged separately; `EXEC` is logged as one entry whose duration covers the
batch. This differs from Redis's per-queued-command entries and is intentional
for this session-level implementation. The log is in-memory, process-local and
not included in `INFO` or persisted across restart.

## MONITOR

`MONITOR` registers the calling connection for a process-local stream of commands
received from other clients. Each line is a simple string shaped as
`+<seconds>.<microseconds> [0 <peer-address>] "command" "argument" ...`; quotes,
backslashes and control bytes are escaped. Arguments are capped at 128 bytes and
lines at 4 KiB. The stream uses the same bounded queue capacity as pub/sub, so a
slow monitor drops lines instead of blocking command execution; it is
best-effort and not a durable or complete audit trail.

Credentials are redacted before formatting: `AUTH` shows `AUTH (redacted)`,
`HELLO ... AUTH ...` hides the password, `ACL SETUSER` hides `>`, `<`, `#` and
`!` credential rules, and `CONFIG SET requirepass` hides the value. `RESET` or a
disconnect leaves monitor mode. MONITOR is an admin/dangerous command and cannot
be queued inside `MULTI`.

## LATENCY

`LATENCY LATEST` returns `[event, latest_timestamp_seconds, latest_ms, max_ms]`
for each event series, sorted by event name. `LATENCY HISTORY event` returns the
oldest-to-newest `[timestamp_seconds, latency_ms]` samples, up to 160 per event.
`LATENCY GRAPH event` returns a plain-text ASCII graph derived from the same
retained samples. `LATENCY RESET [event ...]` clears one or more series (or all
without names) and returns the number removed. `LATENCY DOCTOR` returns a
plain-text report derived only from measured series, and `LATENCY HELP` lists
the supported subcommands. Unknown history events return an empty array and
resetting unknown events returns zero.

`LATENCY GRAPH event` first takes one bounded snapshot of at most 160 samples
under the latency read lock and renders afterwards. Output is a bulk string in
RESP2 and RESP3 (pinned Redis/Valkey send RESP3 verbatim `txt:` frames; Rillcache
deliberately does not emit verbatim frames, a documented RESP3 dialect
difference). Event names are matched case-insensitively like Rillcache
`LATENCY HISTORY`; pinned Redis/Valkey dictionary lookups are case-sensitive, so
the portable spelling is lowercase `command` or `expire-cycle`. Unknown/empty
events return `-ERR No samples available for event '<event>'`, and wrong arity
returns `-ERR unknown subcommand or wrong number of arguments for '<subcommand>'.
Try LATENCY HELP.` matching the pinned wording.

The graph layout matches the pinned reference: a header line
`<event> - high <observed high> ms, low <observed low> ms (all time high <series max> ms)`,
80 `-` characters, then four sparkline rows using the `_o#` fill scale (with `|`
for the top overflow row), a blank margin row and vertical age labels
(`Ns`/`Nm`/`Nh`/`Nd`, oldest-to-newest, one column per sample). Every 80 samples
forms one chunk separated by a blank line; values are integer milliseconds and
the step calculation uses checked integer math so flat, single, sparse and
`u64::MAX` samples cannot divide by zero, overflow or invent samples. Output is
bounded by the 160-sample cap, 80-column chunks, fixed header and bounded labels.
The help/discovery surface lists `GRAPH <event>`, and no new sampling source or
chart dependency is added.

`LATENCY HISTOGRAM [command ...]` returns the bounded per-command latency
histogram collected by `commandstats-enabled`, as an array of
`[command, [calls, <count>, histogram_usec, [bucket_usec, <count>, ...]]]`
entries in registry order. Bucket keys are inclusive upper bounds in
microseconds for the same 32 logarithmic buckets as [INFO
latencystats](#info-latencystats); bucket 0 (zero microseconds) has upper bound
0, and bucket `n` covers `2^(n-1)..=2^n-1`. Only non-empty buckets are listed,
in increasing order. If no command names are given, every command with recorded
dispatches is returned; otherwise only the named ones (case-insensitive) that
have recorded data, so unknown names simply match nothing. The reply is empty
while `commandstats-enabled` is `no` or after `CONFIG RESETSTAT`. Bin counts are
relaxed-atomic observations, not exact per-request timings, and the reply is a
RESP2 array shape for both protocols (this server does not emit RESP3 map
frames).

Samples are recorded only when `latency-monitor-threshold` milliseconds is
non-zero and a measured event reaches that threshold. The default is `0`
(disabled); `CONFIG GET/SET latency-monitor-threshold` exposes and updates it at
runtime and rejects negative or non-integer values. The server measures exactly
two event classes:

- `command`: the duration of a client command attempt, excluding a blocking
  wait; blocked commands record their immediate attempt only.
- `expire-cycle`: bounded expiry reclamation in the maintenance loop.

Fork, AOF write/fsync, eviction-cycle, active-defrag and replication latency are
not measured and are never fabricated. `LATENCY GRAPH` only renders retained
samples for the two measured classes and reports the reference no-samples error
for any other event rather than fabricating data. Event samples and command
histograms are process-local, in-memory and reset on restart or benchmark/manual
reset; `LATENCY RESET` therefore makes a later `LATENCY GRAPH command` return
the no-samples error again. Evidence: `tests/latency.rs` covers graph errors,
help and wire output before sampling, after sampling and after reset in all
worker modes; unit fixtures in `src/engine/latency.rs` cover single, flat,
sparse, extreme (`u64::MAX`) and >80-sample chunked shapes.

## Metrics, logs and health contract

This is the supported operational surface. Anything not listed is not a contract.

### Metrics

`INFO` sections and their units: `server` (versions, uptime seconds), `clients`
(connection counts, `maxclients`, auth budgets), `memory` (logical key/value
bytes and limits, process RSS and cgroup current/limit with an explicit scope,
`maxmemory_policy`), `persistence` (journal enabled state, rewrite phase,
`aof_last_write_status`/`aof_last_bgrewrite_status`), `stats` (command/expiry/
eviction/key-miss counters), `replication` (`role:master`, zero offsets),
`keyspace` (`db0` keys/expires/avg_ttl), `commandstats` (per-command calls,
usec, usec_per_call), `latencystats` (`p50`/`p99`/`p99.9` **32-bucket
logarithmic approximations**, not exact percentiles) and `errorstats`
(per-error counters). Sampling limits: histograms update only while
`commandstats-enabled` is on; counters are process-lifetime unless
`CONFIG RESETSTAT`; rates are not computed.

### Redaction

Metrics and logs never carry credentials or values: `MONITOR` redacts `AUTH`
arguments, `SLOWLOG` truncates arguments, `CLIENT LIST/INFO` omit passwords,
audit lines hex-encode user and command without keys/values, and healthcheck
diagnostics omit paths and values so they can be retained. `INFO` reports
logical payload accounting, not allocator internals.

### Logs

Startup reports the bound listener and TLS listener; shutdown reports received
signal, completion, or `forced termination: <reason>` (nonzero exit); the audit
path reports denials and a redacted collector-failure count; all failure
messages are bounded and avoid echoing secrets.

### Health probe

`--healthcheck ADDR [--healthcheck-user U --healthcheck-password-file P]
[--healthcheck-tls-ca-file CA [--healthcheck-server-name NAME]
[--healthcheck-tls-cert-file CERT --healthcheck-tls-key-file KEY]]
[--healthcheck-require-aof] [--healthcheck-require-replica]
[--healthcheck-min-payload-headroom BYTES]
[--healthcheck-aof-write-probe DIR]` returns exit 0 on success and nonzero on
any failure within a one-second deadline. It fails closed when the server cannot
admit the probe (overload), when authentication or ACL denies it, when
`--healthcheck-require-aof` sees `aof_enabled:0` or a non-`ok` write/rewrite
status, when `--healthcheck-require-replica` sees a non-replica role, an
incomplete full synchronization, a down link or malformed/duplicate status, when
the payload headroom is below the requested minimum, and when the optional
temporary write probe cannot publish and fsync. Replica readiness requires
`+ping` and `+info|replication` for the probe user (or `+info`) and reports
constants that do not echo peer values or credentials. It does **not** prove
durability, recovery from a torn journal, full storage capacity, zero
replication lag or read-your-writes.

Evidence: `tests/observability_contract.rs` proves the probe fails under
admission saturation and recovers after capacity is released, fails when a
journal is required but disabled, and rejects an impossible headroom
requirement; `tests/cli.rs` covers authenticated/ACL-denied probes and redacted
password-file handling; `tests/healthcheck_mtls.rs` covers mTLS client
identities, rejection of missing/untrusted/mismatched identities and wrong
server names/CAs, and mapped ACL users; `tests/healthcheck_replica.rs` covers
standalone, syncing, connected, disconnected and reconnected replicas plus the
minimum ACL; the signal suites cover shutdown logging.

## Scope and reset

`total_commands_processed` covers connection-level dispatch, so embedding
`Store::execute` directly without a `Session` does not increment it. A `MULTI`
counts `MULTI`, each queued command and `EXEC` as separate dispatches. A rejected
command still counts as processed; it does not increment data-specific counters.
Health-check PING probes are ordinary connections and commands.

`CONFIG RESETSTAT` zeroes the connection, command, network-byte, rejected,
expired, evicted, pub/sub and per-command counters. It does not delete data,
clear subscriptions, reset the keyspace or reset payload accounting. The reset
request's input bytes were counted before dispatch and are cleared by the reset;
its `+OK` reply is written after the reset and therefore counts as output. The
next `INFO` reports `total_commands_processed:1` (the `INFO` command) and its own
request input bytes in `total_net_input_bytes`; that `INFO` reply is written
after the snapshot and does not include itself in `total_net_output_bytes`.
`total_net_input_bytes`/`total_net_output_bytes` are relaxed atomics incremented
once per successful read/write return (or accepted TLS plaintext chunk), with no
per-command lock; a write error after a partial successful write keeps the bytes
already counted. `INFO stats`, `INFO` and `INFO all` include both fields.
Evidence: `tests/network_bytes.rs` asserts exact known deltas with explicit
accounting for the measuring `INFO` probes across default, fixed-worker and
Tokio plain TCP, TLS, Unix sockets, binary pipelines, partial large replies,
disconnects and `CONFIG RESETSTAT`, and verifies metrics HTTP listener traffic is
excluded in all worker modes.

Counters are relaxed atomics and may be observed slightly asynchronously across
worker threads; they are diagnostic, not a transaction ledger or billing source.
Expiration counts are exact for removals observed by this process but never include
keys that merely crossed their deadline and were not yet reaped/lazily removed.

## INFO persistence

`INFO persistence` (and `INFO all`) reports only measured append-only journal
state:

```text
# Persistence
loading:0
aof_enabled:1
aof_rewrite_in_progress:0
aof_rewrite_phase:none
aof_rewrite_keys_done:0
aof_rewrite_keys_total:0
aof_last_bgrewrite_status:ok
aof_last_write_status:ok
aof_rewrite_bytes_written:0
aof_current_size:1234
```

With persistence disabled only `loading:0` and `aof_enabled:0` plus the RDB
fields are returned. RDB export status is reported in every mode:

```text
rdb_bgsave_in_progress:0
rdb_last_save_time:1797225600
rdb_last_bgsave_status:ok
rdb_last_bgsave_time_sec:0
rdb_current_bgsave_time_sec:-1
```

`rdb_last_save_time` is the epoch published after a verified `rename`; it starts
at the process start epoch and is not a file timestamp or a durability proof.
`rdb_last_bgsave_status` is `ok` before any attempt and reflects the last
background attempt. The duration fields are omitted/`-1` when no corresponding
attempt is known. `aof_last_write_status` reflects the journal's latched failure state and
`aof_last_bgrewrite_status` the last completed `BGREWRITEAOF`. Since the
cooperative rewrite change, `aof_rewrite_in_progress` reports whether a rewrite is
currently running, `aof_rewrite_phase` reports the bounded phase, and
`aof_rewrite_keys_done`/`aof_rewrite_keys_total` report stable snapshot progress.
Reconciliation may revisit keys, so key progress never exceeds the snapshot
total. `aof_rewrite_bytes_written` counts bytes written to the temporary file,
including headers, integrity records and reconciliation. It resets to zero
after completion or abort, is omitted if journal status cannot be read, and
is not a durability or percent-complete metric. `aof_current_size` still
describes the live journal, not the temporary file.
`aof_last_rewrite_start_usec` is absent before the first successful setup. It
measures setup (snapshot key collection and staging writes), not the full
rewrite or client-observed latency. `aof_last_rewrite_finish_usec` measures
successful finalization under exclusive data access, including tail
reconciliation and publication. It is absent before the first successful
completion, and a failed rewrite does not replace it. Both timings are
process-local and not persisted.
Backlog, bio, fork and copy-on-write fields are omitted because they are not
implemented or measured; the RDB status above is the complete RDB subset.


## OpenMetrics endpoint

`--metrics-bind 127.0.0.1:PORT` (also `metrics-bind` in a startup file) enables
one bounded, read-only HTTP listener. It is disabled by default and accepts only
a loopback IP; startup rejects any other address. The listener serves `GET
/metrics` with `application/openmetrics-text; version=1.0.0` and closes the
connection after one response. Other paths return 404 and other methods 400.
There is no authentication, TLS or command protocol on this listener: the
supported contract is to bind loopback and scrape it locally or through a
sidecar, exactly like the existing healthcheck binary.

The body has a fixed cardinality with no key, user, client or command-name
labels. Only histogram `le` labels are emitted. Counters are process-lifetime
values and are reset by authenticated `CONFIG RESETSTAT`; gauges are sampled at
scrape time. A scrape renders one internal `INFO all` snapshot plus the aggregate
histogram, so it does not count itself as a command or connection.

| Metric | Type | Unit | Source |
| --- | --- | --- | --- |
| `rillcache_commands_processed_total` | counter | commands | `INFO stats` |
| `rillcache_connections_received_total` | counter | connections | `INFO stats` |
| `rillcache_connections_rejected_total` | counter | connections | `INFO stats` |
| `rillcache_expired_keys_total` | counter | keys | `INFO stats` |
| `rillcache_expired_subkeys_total` | counter | fields | `INFO stats` |
| `rillcache_evicted_keys_total` | counter | keys | `INFO stats` |
| `rillcache_errors_total` | counter | error replies | sum of `INFO errorstats` |
| `rillcache_audit_log_write_failures_total` | counter | failures | `INFO stats` |
| `rillcache_audit_syslog_write_failures_total` | counter | failures | `INFO stats` |
| `rillcache_connected_clients` | gauge | clients | `INFO clients` |
| `rillcache_blocked_clients` | gauge | clients | `INFO clients` |
| `rillcache_max_clients` | gauge | clients | `INFO clients` |
| `rillcache_keys` | gauge | keys | `INFO keyspace` |
| `rillcache_expiring_keys` | gauge | keys | `INFO keyspace` |
| `rillcache_avg_ttl_milliseconds` | gauge | milliseconds | `INFO keyspace` |
| `rillcache_payload_bytes` | gauge | bytes | `INFO memory` |
| `rillcache_payload_limit_bytes` | gauge | bytes | `INFO memory` |
| `rillcache_resident_memory_bytes` | gauge | bytes | `INFO memory`, omitted when unavailable |
| `rillcache_pubsub_channels` | gauge | channels | `INFO stats` |
| `rillcache_pubsub_patterns` | gauge | patterns | `INFO stats` |
| `rillcache_aof_enabled` | gauge | 0/1 | `INFO persistence` |
| `rillcache_aof_rewrite_in_progress` | gauge | 0/1 | `INFO persistence` |
| `rillcache_aof_rewrite_keys_done` | gauge | keys | `INFO persistence` |
| `rillcache_aof_rewrite_keys_total` | gauge | keys | `INFO persistence` |
| `rillcache_aof_last_bgrewrite_ok` | gauge | 0/1 | `INFO persistence` |
| `rillcache_aof_last_write_ok` | gauge | 0/1 | `INFO persistence` |
| `rillcache_aof_current_size_bytes` | gauge | bytes | `INFO persistence` |

`rillcache_command_latency_seconds` is a bounded aggregate histogram of network
command dispatch latency. Bucket zero is exactly zero; bucket *n* covers
`2^(n-1)..=2^n-1` microseconds, saturating at 32 buckets, and the series is
cumulative with an explicit `+Inf` bucket. It is recorded only while the metrics
listener is enabled, so the default hot path keeps a disabled-collector load.
`CONFIG RESETSTAT` clears retained samples; the `RESETSTAT` command itself may
be recorded after the clearing point because command accounting is its epilogue. It is an approximation, not
an HDR or exact-percentile contract; `INFO latencystats` remains the per-command
percentile view.

The payload gauge is key and value bytes, not RSS, allocator overhead or a
memory limit; `rillcache_resident_memory_bytes` is the platform process probe and
is not enforced. The endpoint does not publish per-client, per-database,
network-byte, persistence-duration or SLO data. Scrapes are sequential, bounded
to an 8 KiB request and a 64 KiB response, and may take one bounded store turn,
so they are not a high-frequency distributed telemetry pipeline.

## Deliberate gaps

- No per-policy eviction latency or memory-pressure counters beyond `evicted_keys`.
- Per-client `fd` (server-side descriptor, `-1` where unavailable) and `idle`
  (seconds since the last accepted command, sampled per command) are reported by
  `CLIENT INFO`/`CLIENT LIST`. Last command name, per-connection input/output
  buffer bytes, allocator/memory and a cross-process client view remain absent;
  `INFO clients` reports only the aggregate counters listed above.
- `INFO latencystats` uses a bounded 32-bucket logarithmic approximation, not an
  HDR histogram or exact percentile contract. There is no CPU accounting,
  per-connection byte counter or per-database stats. `LATENCY` exposes only the two
  measured event series listed above; the commandstats histogram is opt-in and
  its bucket upper bounds are the documented unit. RSS is reported but not enforced.
- The opt-in OpenMetrics listener is a fixed-cardinality exporter, not a metrics
  platform: there is no OpenTelemetry, structured logging, alert set, SLO
  dashboard or long-running soak evidence. No per-client, per-key or
  per-command-name series are exported.
- Error statistics are a bounded per-code count, not a full error log or message
  history.
- No persistence/ACL/auth telemetry beyond the journal and RDB fields above.
  Journal replay durations are not reported. A future observability increment must preserve the same no-fabrication
  rule instead of filling Redis-shaped fields with guesses.

## Evidence

`tests/observability.rs` runs in all worker modes and verifies connection/command
counts across two clients, reset behavior, maximum-client rejection visibility and
lazy expiration counting. `tests/commandstats.rs` verifies per-command calls,
failed/rejected classification, unknown-command exclusion, `INFO all` inclusion
and `CONFIG RESETSTAT` clearing in every worker mode. `tests/errorstats.rs`
verifies per-code counts, `INFO all` inclusion and reset clearing.
`tests/metrics.rs` runs the listener in the default, fixed-one-worker,
four-worker and TLS modes and checks the HTTP contract, fixed label set, INFO
counter agreement, no secret leakage and reset-visible counters. These wire
tests parse INFO replies as real RESP bulk values rather than asserting on
implementation strings alone. `tests/commandstats_exec.rs` covers enabling from
a queued CONFIG with every observer initially disabled. `tests/core_dispatch.rs`
guards authentication, ACLs, MULTI queueing, RESP3 binary/null framing and
subscriber PING distinctions.
