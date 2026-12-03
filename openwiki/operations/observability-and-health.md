---
type: operations
title: Observability and health
description: Reference for the bounded INFO, command and latency accounting, slowlog, MONITOR, memory and persistence status surfaces, plus health-probe failure semantics. It distinguishes tested health and readiness behaviour from durability measurements, stated SLOs and performance evidence.
tags: [observability, metrics, introspection, healthcheck, operations]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
sources:
  - id: openwiki-source-4fa3524567a5716d4731b072
    resource: repo://ci/slo-v1.json
  - id: openwiki-source-305ffd806180900c66f1a2a1
    resource: repo://docs/availability.md
  - id: openwiki-source-22a3c0b93000f81a593a9bcb
    resource: repo://docs/durability-benchmarks.md
  - id: openwiki-source-d7644d9029aaf56c189e640b
    resource: repo://docs/observability.md
  - id: openwiki-source-87b43b9ea0e6d6fda3d9563a
    resource: repo://docs/slo-and-capacity.md
  - id: openwiki-source-0aeec8340bbf1272cfe00cec
    resource: repo://scripts/check_slo_baseline.py
  - id: openwiki-source-dd2f779bd1f7e74e51653d2a
    resource: repo://scripts/controlled_run.py
  - id: openwiki-source-72728abb32f3fcdc6deb8320
    resource: repo://src/bin/rillcache-audit-collector.rs
  - id: openwiki-source-ccfe8cc4504f25c304787a46
    resource: repo://src/engine.rs
  - id: openwiki-source-dcedc59bb75342f3fd4dfb6b
    resource: repo://src/engine/acl_log.rs
  - id: openwiki-source-422879bcd26a517422fa714b
    resource: repo://src/engine/audit_syslog.rs
  - id: openwiki-source-eb3011597a053fe1616e8f54
    resource: repo://src/engine/audit.rs
  - id: openwiki-source-39b0609b5d3153459fb6d632
    resource: repo://src/engine/bridge.rs
  - id: openwiki-source-48c84a451bc541a1bb256a33
    resource: repo://src/engine/discovery/mod.rs
  - id: openwiki-source-ec63893b3c530e2d112f1b96
    resource: repo://src/engine/introspection.rs
  - id: openwiki-source-350cb0ce838ab0c30fe785a9
    resource: repo://src/engine/journal.rs
  - id: openwiki-source-84304c3a8d6d447af08a384f
    resource: repo://src/engine/latency.rs
  - id: openwiki-source-4391be2df097d2c8de6ea07e
    resource: repo://src/engine/monitor.rs
  - id: openwiki-source-c705f67bddee0ab9f486f1ec
    resource: repo://src/engine/process_memory.rs
  - id: openwiki-source-9607bfe862332e4141e98c0b
    resource: repo://src/engine/slowlog.rs
  - id: openwiki-source-a49be758573b96f47b54fa8f
    resource: repo://src/healthcheck.rs
  - id: openwiki-source-b55a21a31ede1b56cd31a6a6
    resource: repo://src/main.rs
  - id: openwiki-source-6e0f976f17448d8c76977167
    resource: repo://src/memory_bound.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-b5d80c32e4037525d0580506
    resource: repo://src/server/metrics.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-bf6cda76234f60dd7eecaa7f
    resource: repo://src/session/mod.rs
  - id: openwiki-source-37f17626b3a21801ddbbcf46
    resource: repo://src/session/observability_tests.rs
  - id: openwiki-source-fd222562a32f9d03b2eda002
    resource: repo://tests/commandstats.rs
  - id: openwiki-source-91329e7682db8d2c87e1aac4
    resource: repo://tests/metrics.rs
  - id: openwiki-source-62c560bed8d7003365782d31
    resource: repo://tests/observability_contract.rs
  - id: openwiki-source-6abc84868eb7671d62b63495
    resource: repo://tests/persistence_info.rs
  - id: openwiki-source-80947940e183a54d01f593c5
    resource: repo://tests/readiness.rs
  - id: openwiki-source-67be2bd7d87f3d0c5f362413
    resource: repo://tests/shutdown_deadline.rs
  - id: openwiki-source-341fd2f595f4be1920e978e5
    resource: repo://tests/shutdown.rs
  - id: openwiki-source-b6ada455759c2274aaf2834c
    resource: repo://tests/slo_contract.rs
  - id: openwiki-source-b07bbc792e3e438bc741cc0a
    resource: repo://tests/slowlog.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Observability and health

Rillcache exposes bounded, process-local operational state. Most counters and
histories reset on restart; relaxed atomic snapshots can lag concurrent work.
The surface is diagnostic rather than a billing ledger. There is no tracing
pipeline, structured log schema, alerting or dashboard, and missing fields are
omissions rather than zero measurements. An optional loopback-only OpenMetrics
listener is available when `--metrics-bind` is configured; it is a bounded local
scrape surface, not an external monitoring contract. The INFO section
selection and field rendering are implemented at the discovery boundary
([`src/engine/discovery/mod.rs`](../../src/engine/discovery/mod.rs#L1120-L1318));
network-session accounting and observer timing are applied around dispatch
([`src/session/mod.rs`](../../src/session/mod.rs#L181-L308)). The session has a
specialized bare-`PING` path, but it preserves command accounting, MONITOR and
enabled timing collectors; ordinary commands use the common observation and
error-accounting epilogue. Deferred blocking commands are not finalized until
their owner reply is produced, so their eventual slowlog record is ordered with
the reply rather than with the initial blocking attempt
([`src/session/mod.rs`](../../src/session/mod.rs#L181-L307)). Direct embedded
`Store::execute` calls bypass this network-session epilogue, which is why the
metrics renderer can take an internal snapshot without incrementing the
reported network counters ([`src/server/metrics.rs`](../../src/server/metrics.rs#L119-L137)).
In multi-owner mode, keyspace and lifecycle snapshots are aggregated across
owners by a barrier; the owner bridge also exposes a terminal owner-failed
status to the server shutdown result, rather than inventing a health field in
INFO. This is an ownership/lifecycle signal for the server and supervisor, not
a production-readiness guarantee.

## INFO and accounting

`INFO` with no argument returns `server`, `memory`, `keyspace`, `stats`,
`clients` and `errorstats`. A named section is returned on its own. `INFO all`
adds the supported `commandstats`, `latencystats`, `replication` and
`persistence` sections; `default` is accepted as the combined default view.
Unknown sections return `ERR unsupported INFO section`, and malformed argument
counts return the normal INFO arity error.

```mermaid
flowchart TD
    Session["network Session dispatch"] --> Counters["process counters"]
    Session --> Commandstats["optional commandstats and histograms"]
    Session --> Slowlog["optional SLOWLOG"]
    Session --> Monitor["best effort MONITOR queue"]
    Reaper["bounded expiry maintenance"] --> Latency["optional LATENCY expire-cycle"]
    Counters --> Info["INFO sections"]
    Commandstats --> Info
    Persistence["journal ownership and rewrite state"] --> Info
```

This diagram shows the independent observation paths and their INFO boundary.

### OpenMetrics scrape surface

```mermaid
flowchart LR
    Owners["owner snapshots"] --> Store["direct Store execute INFO all"]
    Dispatch["network dispatch epilogue"] --> Counters["counters and histograms"]
    Counters --> Store
    Store --> Parse["bounded INFO field parser"]
    Parse --> Render["fixed-cardinality OpenMetrics renderer"]
    Counters --> Render
    Render --> Listener["loopback HTTP listener"]
```

This flow shows that scraping reads an internal snapshot and does not enter the
network-session accounting epilogue.

`--metrics-bind 127.0.0.1:PORT` enables a separate HTTP/1.1 listener; startup
rejects a non-loopback address and the default is off ([`src/server/metrics.rs`](../../src/server/metrics.rs#L20-L72),
[`tests/metrics.rs`](../../tests/metrics.rs#L225-L293)). This endpoint has no
application authentication layer: loopback binding is its network boundary,
so expose it through a separately controlled local sidecar or tunnel if remote
scraping is required. `GET /metrics` is the only successful route; a
well-formed non-GET request returns `400`, and an unknown path returns `404`.
Malformed framing is rejected, and an over-sized request may close the
connection without a response. The listener accepts one bounded request per
connection, limits the request to 8 KiB and the response to 64 KiB, uses a
two-second socket timeout, sends `Cache-Control: no-store`, and closes the
connection.

The body is OpenMetrics text ending in `# EOF`. It has a bounded metric-name set
with no labels for keys, users or command names; the only labels are the bounded
`le` histogram boundaries. RSS and journal metrics are conditional on those
observations or modes being available. It includes process counters,
client/keyspace gauges, logical payload fields, optional RSS and journal gauges,
error and audit-failure counters, plus the aggregate command-dispatch latency
histogram. It is rendered from one internal `INFO all` snapshot and the
aggregate histogram. Rendering uses direct `Store::execute`, so a scrape does
not increment the counters it reports; an ordinary network `INFO` command does
count as a dispatch. Scrapes are therefore read-only with respect to the
reported counters, although they still consume a local listener connection and
perform the bounded snapshot work. The aggregate histogram is recorded only
while this listener is enabled, and `CONFIG RESETSTAT` clears its retained
samples (the reset command may then be recorded by the dispatch epilogue). The
output contains logical payload bytes, not resident memory; RSS, when
available, is a separate observational gauge including allocator and
shared-page overhead. The endpoint exposes no per-key, per-user or per-command
metric series.

### Server, memory and keyspace

`INFO memory` separates logical payload accounting from process observations.
`rillcache_payload_bytes` counts key and value bytes, with payload limit and
headroom fields, and is labelled `key_and_value_bytes_not_RSS`. The same section
may report `used_memory_rss` and its scope (resident pages include allocator,
index, thread, socket and shared pages), plus cgroup current/limit observations
when readable. These observations are not allocator statistics and do not
replace payload admission or eviction policy. A memory-bound service can also
report the derived RSS bound, baseline, cgroup limit, payload limit and its
payload-admission enforcement scope. `/proc/self/status` and cgroup reads are
observational only ([`src/engine/process_memory.rs`](../../src/engine/process_memory.rs#L1-L58));
the INFO renderer labels the derived bound as not a hard RSS cap
([`src/engine/discovery/mod.rs`](../../src/engine/discovery/mod.rs#L1145-L1180)).

`INFO keyspace` reports `db0:keys`, `expires`, exact mean remaining `avg_ttl` for
live keys with deadlines (zero if none), and `subexpiry`, the number of live hash
keys with at least one field deadline. Expiry counters are separate from this
live state. With storage owners enabled, each owner computes its own live,
expiry, payload and lifecycle values and the router sums them under a snapshot
barrier; the INFO view therefore represents the logical dataset across owners,
not an unsynchronised read of one worker. If an external storage owner fails,
the bridge records that terminal condition and the server returns it after the
serving loop ends.

### Stats, clients and errors

`INFO stats` includes connection and dispatch totals, rejected connections,
expired keys and subkeys, evictions, Pub/Sub channels and patterns, queue-full
Pub/Sub drops, command-budget rejections, audit log/syslog write failures, and
OCSP refresh attempts, successes, failures and the served staple expiry time.
The OCSP values are process-local service observations: a successful refresh
publishes a newly validated staple, while a failed refresh leaves the previous
usable generation in place (and startup fails closed if configured refresh cannot
produce a usable staple). `INFO replication` is a compatibility-shaped local
view (`role:master` with zero replication offsets and no connected replicas), not
evidence of replication service. It is included by `INFO all` but does not add
replication telemetry.
`total_connections_received` includes accepted sockets rejected at the client
limit; `rejected_connections` counts those rejections. `total_commands_processed`
counts network session dispatches, including admin, Pub/Sub and INFO commands,
but not direct embedded `Store::execute` calls. `INFO clients` reports the live
registry size, `maxclients`, blocked clients, auth limits and
`cluster_connections:0` (cluster support is absent).

`INFO errorstats` keeps counts by the bounded first token of error replies (up to
32 bytes and 64 distinct codes). Framing errors have no command reply and are
not counted. `CONFIG RESETSTAT` clears the ordinary counters and error table;
process-local queue-drop accounting is intentionally not presented as a durable
log. The end-to-end counter, reset and rejected-connection contract is covered
by [`tests/observability.rs`](../../tests/observability.rs#L83-L153), while the
section and field shapes are exercised by [`tests/observability_contract.rs`](../../tests/observability_contract.rs#L1-L40).

### Command statistics and latency statistics

`INFO commandstats` is opt-in:

```text
CONFIG SET commandstats-enabled yes
INFO commandstats
```

It lists only commands with recorded network dispatches in Redis-shaped lines
such as `cmdstat_set:calls=...,usec=...,usec_per_call=...,rejected_calls=...,failed_calls=...`.
`calls` counts recorded top-level network dispatches: `MULTI` and its queued
constituents are not recorded as executed command statistics, while `EXEC` counts
once for the batch. The separate overall dispatch counter still counts the
queueing commands. Dispatch timing excludes blocking wait, while `failed_calls`
counts top-level error replies and `rejected_calls` counts the `NOAUTH`/`NOPERM`
subset. Unknown commands are not tracked and subcommands use
their top-level name. Enabling after being disabled starts an empty table;
disabling leaves values readable until reset or re-enable.

With commandstats enabled, the same dispatch timer feeds bounded logarithmic
per-command histograms. `INFO latencystats` reports approximate p50, p99 and
p99.9 bucket upper bounds in microseconds; `LATENCY HISTOGRAM` exposes the
buckets directly ([`src/engine/latency.rs`](../../src/engine/latency.rs#L145-L210)). When the OpenMetrics listener is enabled, its separate
aggregate histogram is collected from the same dispatch timing even if
commandstats is disabled ([`src/server/metrics.rs`](../../src/server/metrics.rs#L299-L329)). These are approximate relaxed-atomic observations,
not exact HDR percentiles.

## SLOWLOG and MONITOR

`SLOWLOG GET [count]`, `LEN`, `RESET` and `HELP` expose an in-memory bounded log.
The default threshold is 10,000 microseconds and the default maximum is 128
entries (runtime configuration caps it at 1,000,000); negative threshold
disables recording and zero maximum clears/disables it. Entries contain id, Unix
seconds, duration, up to 32 bounded/redacted arguments, client address and client
name. Each retained argument is capped at 128 bytes. Unlike commandstats, a
blocking command's slowlog duration includes the complete wait. `MULTI`
constituents are not logged separately; `EXEC` is one batch entry. The log is
not persisted or included in INFO. `tests/slowlog.rs` verifies defaults,
threshold disabling, ordering, truncation and bounded retention across default,
one-worker and fixed-worker modes ([`tests/slowlog.rs`](../../tests/slowlog.rs#L151-L220)).

`MONITOR` sends a best-effort simple-string command stream from other clients.
Arguments are escaped, capped at 128 bytes each and the line at 4 KiB. Its
bounded queue drops output rather than blocking command execution. Credentials
are redacted for `AUTH`, `HELLO ... AUTH`, `ACL SETUSER` credential rules and
sensitive `CONFIG SET` values. `RESET` or disconnect exits monitor mode; it is a
debugging stream, not a complete audit trail.

## LATENCY

`LATENCY` monitoring is enabled only when `latency-monitor-threshold` is
non-zero and an event reaches the threshold. `LATEST`, `HISTORY`, `RESET`,
`DOCTOR` and `HELP` operate on process-local series; each event retains at most
160 samples. The measured classes are exactly `command` (attempt duration,
excluding blocking wait) and `expire-cycle` (bounded expiry reclamation).
`LATENCY GRAPH` is explicitly unsupported. `LATENCY HISTOGRAM` is supported
through commandstats as described above; it is not the event-history histogram
implied by older documentation. Fork, AOF fsync, eviction-cycle, defragmentation
and replication latency are not fabricated. Thresholding, bounded history,
reset and unsupported-graph behaviour are exercised by the focused latency
contract in [`tests/latency.rs`](../../tests/latency.rs#L1-L190).

## OBJECT, MEMORY and TIME

`TIME` returns wall-clock Unix seconds and microseconds and is not monotonic.
`OBJECT ENCODING` reports actual storage encodings such as `raw`, `listpack`,
`quicklist`, `intset`, `hashtable`, `skiplist` and `stream`; `OBJECT REFCOUNT`
returns one for uniquely owned values. `OBJECT IDLETIME` and `OBJECT FREQ` return
explicit capability errors rather than invented metrics. The encoding, refcount,
missing-key and unsupported-capability contract is exercised in
[`src/engine/introspection.rs`](../../src/engine/introspection.rs#L128-L187) and
[`tests/introspection.rs`](../../tests/introspection.rs#L1-L190).

`MEMORY USAGE` is a deterministic logical entry-size estimate (fixed header plus
key and payload lengths). `MEMORY STATS` and `MEMORY DOCTOR` use the same bounded
snapshot and distinguish payload, RSS and optional cgroup observations. The
Rust system allocator has no server-owned allocator statistics; RSS and cgroup
fields are not evidence of a hard RSS cap.

## Persistence and ownership status

`INFO persistence` always reports `loading:0` and `aof_enabled`. When AOF is
enabled it reports current size (when available), write and last-rewrite status,
`aof_rewrite_in_progress`, rewrite phase, keys done/total and optional bytes and
start/finish timestamps. Disabled AOF deliberately omits AOF size and rewrite
fields. RDB, fork, backlog and background-I/O fields are absent.

## Audit collector integration

ACL denials can be retained in the bounded in-memory `ACL LOG`, written as
newline-delimited redacted records to the configured append-only audit file, and
sent best-effort to the optional UDP syslog sink. `INFO stats` exposes separate
`audit_log_write_failures` and `audit_syslog_write_failures` counters; a sink
failure does not make the denied command succeed or turn the audit path into a
transactional command log. Audit records contain bounded reason/context tokens
and hexadecimal username/object fields, never the key or value. An optional
per-line HMAC authenticates the record body; it does not provide transport
confidentiality.

The `rillcache-audit-collector` accepts bounded UDP datagrams, optionally checks
one active HMAC key or a keyring (up to eight keys), appends to a mode-0600 output
file and keeps one rotated generation. It can reject oversized, invalid or
wrong-key datagrams and reports accepted/rejected counts on exit. UDP can lose,
duplicate or reorder datagrams, so the local audit file remains the authoritative
configured evidence path; bind the collector to loopback or a private network.
The collector is an integration boundary, not a replacement for durable metrics
or a complete audit trail.

Journal rewrite is owned cooperatively by the command-serving engine: it advances
in bounded slices between commands rather than using a background fork. The
status therefore describes journal ownership and rewrite progress, not a claim
that persistence latency is measured or that a rewrite is independent of command
work. AOF write failures are surfaced through the persistence status; they are
not conflated with audit-sink failures.

## Memory bounds and observations

The optional memory bound is a startup admission policy, not a resident-set
hard cap. `--memory-bound-bytes` and
`--memory-bound-headroom-bytes` must be supplied together; both must be
positive, headroom must be smaller than the bound, the bound must not exceed a
readable cgroup limit, and the process resident-set baseline must be readable
and leave positive payload room. Startup rejects invalid or unverifiable
configurations. The derived payload limit is
`min(--max-data-bytes, bound - headroom - baseline)` and is enforced by the
existing logical payload-admission path before a mutation can exceed it.

The process RSS probe reads `/proc/self/status` on Linux and cgroup v2 or v1
memory files when available. RSS includes allocator metadata, stacks, socket
buffers and shared pages; these readings, and cgroup current/limit values, are
observations for INFO and MEMORY STATS, not allocator statistics or eviction
inputs. On platforms without the required observations, a configured bound
fails closed rather than pretending to be enforceable. The bound's headroom is
the operator's allowance for non-payload resident memory and fragmentation; it
does not guarantee that RSS will remain below the declared number.

```mermaid
flowchart TD
    Config["bound, headroom and payload limit"] --> Observe["startup RSS and cgroup observations"]
    Observe --> Validate{"all observations and bounds valid"}
    Validate -- "no" --> Reject["startup rejects configuration"]
    Validate -- "yes" --> Derive["derive payload limit"]
    Derive --> Admit["mutation payload admission"]
    Admit -- "over limit" --> Refuse["mutation refused"]
    Admit -- "within limit" --> Store["mutation proceeds"]
```

This flow distinguishes startup validation and payload admission from later
observational RSS reporting.

## Healthcheck and readiness

```sh
rillcache --healthcheck 127.0.0.1:6379
```

The probe allocates one overall deadline (one second for the normal CLI path)
across TCP connect, optional TLS handshake, authentication, PING write and reply
read. It sends canonical RESP2 PING and requires the exact `+PONG\r\n`; refusal,
timeout, truncation, wrong reply or any failed status check exits non-zero and
reports an error, while an ordinary successful probe is quiet. The shared deadline
is applied to socket I/O, including TLS handshake loops, in
[`src/healthcheck.rs`](../../src/healthcheck.rs#L75-L119), and the request/status
sequence is in [`src/healthcheck.rs`](../../src/healthcheck.rs#L181-L249).

Optional `INFO` responses are accepted only as bounded RESP2 bulk strings of at most 16 KiB; malformed framing or unrecognised status is a failure rather than a permissive success ([`src/healthcheck.rs`](../../src/healthcheck.rs#L362-L489)).

```mermaid
flowchart TD
    Start["start one second deadline"] --> Connect{"TCP and optional TLS connect"}
    Connect -- "failure or timeout" --> Fail["exit non-zero"]
    Connect -- "connected" --> Auth{"credentials supplied"}
    Auth -- "yes: AUTH succeeds" --> Ping["send RESP2 PING"]
    Auth -- "no or AUTH fails" --> Fail
    Ping --> Pong{"exact +PONG reply"}
    Pong -- "no or timeout" --> Fail
    Pong -- "yes" --> Status{"optional status checks"}
    Status -- "INFO or write probe fails" --> Fail
    Status -- "all requested checks pass" --> Pass["exit zero"]
```

This flow shows the probe's fail-closed branches, including optional status checks.

```mermaid
sequenceDiagram
    participant Probe
    participant Server
    Probe->>Server: connect within shared deadline
    Probe->>Server: optional AUTH
    Probe->>Server: RESP2 PING
    Server-->>Probe: exact +PONG
    alt requested status checks
        Probe->>Server: INFO memory or persistence
        Server-->>Probe: validate required status
    end
    Probe-->>Probe: exit success or failure
```

This sequence shows the probe's fail-closed request and optional status checks.

Optional checks make the probe stricter: `--healthcheck-require-aof` fails when
AOF is not enabled or its reported write/rewrite status is not `ok`; minimum
payload-headroom validation fails when the reported logical headroom is
insufficient; and the AOF write probe checks that a temporary file can be
written, synced and removed. TLS uses the configured CA and server name. A
server at its client limit can reject the probe, so supervisors need admission
headroom. The probe checks request service and selected status, not replication,
capacity, recovery correctness or general production readiness.

Readiness integration tests cover pipelines crossing read and command quanta,
fragmented binary input, large backpressured replies, blocked clients, Pub/Sub
wakeups, descriptor reuse and shutdown with idle/incomplete/blocked clients.
The observability contract also verifies fail-closed overload, absent-journal and
headroom behaviour. The separate SLO contract checks that stated throughput,
p50/p99, error, restart and RSS targets are published and tied to a controlled
host runner; that is evidence of a test plan, not an independently accepted SLO
or a production-readiness declaration.

## Overload, blocking and shutdown limits

Observation is deliberately subordinate to command admission. When the global or
per-user command budget rejects a command, the session returns an overload error
and increments `command_budget_rejections`; the rejected command is not executed,
slow-logged, latency-recorded or added to command statistics. `AUTH`, `HELLO` and
`QUIT` remain admissible so an exhausted budget cannot prevent authentication or
clean disconnect. This ordering is implemented in the session observation
epilogue ([`src/session/mod.rs`](../../src/session/mod.rs#L239-L276)) and exercised
with every optional collector combination ([`src/session/observability_tests.rs`](../../src/session/observability_tests.rs#L28-L141)).

Blocking commands are a boundary between client-visible service and observer
accounting. Command statistics and `LATENCY command` measure the command attempt
without the blocking wait; SLOWLOG retains the eventual entry with the complete
wait once the blocked command is released. Queued `MULTI` constituents are not
recorded individually, whereas `EXEC` is observed as the top-level dispatch. A
blocked client's live presence is visible through `INFO clients`, but a monitor
stream or slowlog is not a complete record of every command during overload or
shutdown.

Readiness and observability also have different shutdown semantics. The health
probe only succeeds while it can obtain admission, authenticate if requested,
complete PING and pass selected status checks; the overload contract test proves
that saturating `max-clients` makes it fail and that releasing a client restores
success ([`tests/observability_contract.rs`](../../tests/observability_contract.rs#L85-L124)).
The server's readiness tests separately cover incomplete input, backpressured
replies, blocked wake-ups and shutdown joining idle, incomplete and blocked
clients ([`tests/readiness.rs`](../../tests/readiness.rs#L90-L208)). These tests
show lifecycle behaviour and fail-closed checks; they are not production
readiness evidence.

### Health, readiness and operator routing are separate decisions

A plain `--healthcheck` is deliberately a read-only service check: it connects,
optionally authenticates, sends PING and requires the exact `+PONG\\r\\n`. It does
not inspect the journal or prove payload capacity. `--healthcheck-require-aof`
adds a bounded `INFO persistence` check and accepts only `loading:0`,
`aof_enabled:1`, and `ok` for both the last-write and last-rewrite statuses.
`--healthcheck-min-payload-headroom` adds a bounded `INFO memory` check, but the
value is logical key/value headroom with the explicit
`key_and_value_bytes_not_RSS` scope; it is not free RSS or a guarantee that a
particular request will fit. The optional AOF write probe separately creates,
syncs and removes a one-byte temporary file, and can only be used with the
journal-status check.

These checks produce server evidence, not routing policy. The supervisor or load
balancer decides whether to admit traffic, remove an instance, restart it, or
page an operator. For a deployment that depends on persistence, route on PING
plus the journal check; for a payload-capacity gate, add the headroom check. Do
not infer readiness from OpenMetrics scrape success, and do not treat a measured
drill result as an SLO or production-readiness decision.

```mermaid
stateDiagram-v2
    [*] --> Starting
    Starting --> Pingable: listener accepts and PING passes
    Starting --> Unhealthy: connect, auth or PING fails
    Pingable --> JournalChecked: require-aof selected and status is healthy
    Pingable --> HeadroomChecked: minimum headroom selected and INFO memory validates
    Pingable --> Ready: no extra checks selected
    JournalChecked --> HeadroomChecked: headroom check selected
    JournalChecked --> Ready: journal check passes
    HeadroomChecked --> Ready: headroom check passes
    Pingable --> Unhealthy: selected status check fails
    JournalChecked --> Unhealthy: journal load or status fails
    HeadroomChecked --> Unhealthy: malformed or insufficient headroom
    Ready --> Unhealthy: later probe or admission fails
```

This state flow distinguishes the probe's evidence gates from the operator's separate traffic-routing decision.

## Shutdown, signals and deadlines

Shutdown is a lifecycle guarantee, not an observability reading. The RESP
`SHUTDOWN` command validates its modifiers before requesting termination;
`ABORT` is only valid while a shutdown is already in progress, and `SHUTDOWN`
is rejected inside a transaction. Accepted shutdown forms close the caller and
stop the server; `SAVE` flushes the enabled append-only journal before the
server finishes. The focused shutdown tests exercise the default, one-worker
and fixed-worker modes, modifier handling, transaction rejection, and journal
flush/replay ([`tests/shutdown.rs`](../../tests/shutdown.rs#L119-L223)).

For a process launched by the CLI, a dedicated signal supervisor listens for
Unix `SIGINT` and `SIGTERM` (and Windows console interrupt), while a cancellation
channel covers normal server termination. On a signal it sets the shared
stopping flag, which stops admission and causes the serving loop to close its
listeners and join transport workers. During a draining stop, worker control
sockets are first shut down for reading; the transport gives pending replies a
one-second `CLIENT_DRAIN_TIMEOUT`, then force-closes workers that have not
finished. `Server::run_until` flushes the journal after the serving loop, so a
successful signal shutdown reports joined workers and an enabled journal flush
([`src/main.rs`](../../src/main.rs#L701-L849), [`src/server.rs`](../../src/server.rs#L1071-L1123), [`src/server.rs`](../../src/server.rs#L1433-L1471)).

```mermaid
sequenceDiagram
    participant Supervisor
    participant Server
    participant Workers
    participant Journal
    Supervisor->>Supervisor: receive SIGINT or SIGTERM
    Supervisor->>Server: set stopping flag
    Server->>Workers: stop admission and request read drain
    Workers-->>Server: finish replies or reach drain limit
    Server->>Workers: force-close unfinished sockets
    Server->>Journal: flush enabled journal
    Server-->>Supervisor: joined or server error
```

This sequence shows signal shutdown ordering; the probe and metrics listener are
not readiness gates for this lifecycle.

The supervisor deadline is separate from the one-second per-worker reply-drain
limit. `--shutdown-deadline-ms` defaults to 25 seconds and accepts 1 ms through
600 seconds. The supervisor waits for worker/server completion while also
watching for a second signal; if the deadline expires, or another signal arrives
while joining, it logs `forced termination: ...` and exits with status 1 rather
than claiming graceful completion. This is a bounded termination guarantee, not
a promise that every in-flight command completes. The deadline tests deliberately
hold a large reply unread and verify forced termination for plain Mio, Tokio and
native TLS, then restart from the unchanged journal to confirm the acknowledged
write was preserved ([`src/main.rs`](../../src/main.rs#L720-L800), [`src/main.rs`](../../src/main.rs#L824-L856),
[`tests/shutdown_deadline.rs`](../../tests/shutdown_deadline.rs#L202-L306)).

```mermaid
stateDiagram-v2
    [*] --> Serving
    Serving --> Stopping: signal or SHUTDOWN
    Stopping --> Draining: stop admission and close listeners
    Draining --> Flushing: workers join or one-second drain expires
    Flushing --> Stopped: journal flush succeeds
    Flushing --> Failed: journal flush or server error
    Draining --> Forced: supervisor deadline or second signal
    Forced --> Exit1: log forced termination
```

This state diagram distinguishes the cooperative drain and journal flush from
the supervisor's forced-exit path. A forced exit is not evidence that the
journal was fully flushed, although the deadline tests verify that their
already-acknowledged write remained recoverable in the exercised scenario.

## SLO, durability and performance evidence

The v1 SLO file defines a controlled single-node profile, not a live telemetry
contract. Its **stated targets** are at least 800 operations per second, p50 no
more than 5 ms, p99 no more than 150 ms, zero protocol errors, clean-restart
readiness within 2 seconds, and RSS no more than 268,435,456 bytes
([`ci/slo-v1.json`](../../ci/slo-v1.json#L1-L13)). They are explicitly
**unvalidated**: the current documented cohort ran on a contended shared host,
reported 530.7 ops/s median and 221.899 ms p99, and is retained as evidence of
that run rather than validation ([`docs/slo-and-capacity.md`](../../docs/slo-and-capacity.md#L1-L48)).

The controlled runner pins the server and generator to separate CPUs, records
host/toolchain/load information, runs repeated workload rounds, checks the
objectives and measures clean-restart readiness and RSS
([`scripts/controlled_run.py`](../../scripts/controlled_run.py#L1-L12),
[`scripts/controlled_run.py`](../../scripts/controlled_run.py#L218-L299)). The
baseline checker requires every objective to be named in the documentation and
to be either measured or explicitly marked `unvalidated`; it does not accept a
contended cohort as validation ([`scripts/check_slo_baseline.py`](../../scripts/check_slo_baseline.py#L1-L17),
[`scripts/check_slo_baseline.py`](../../scripts/check_slo_baseline.py#L77-L103)).
The SLO contract test checks publication, linkage and the unvalidated status
([`tests/slo_contract.rs`](../../tests/slo_contract.rs#L8-L61)); none of this is
an independent acceptance or production-readiness decision.

Durability benchmarks are a separate evidence class. The harness compares fresh,
matched `no`, `everysec` and `always` journal runs against an AOF-off baseline,
recording throughput, batch p99 and `PING` during rewrite. The accepted D10
budgets are workload-specific regression budgets: `always` must lose no
acknowledged write and remain within 6x the `no` batch p99, `everysec` must remain
within 10% of `no`, rewrite `PING` p99 must stay below 250 ms, and the measured
rewrite stall bound is at most 1 second at the documented million-key point.
These are not absolute throughput or latency SLOs.

The machine-checked R6 contention floors in `ci/slo-v1.json` require at least
0.40 of the matched AOF-off throughput for `no` and `everysec`, and 0.03 for
`always`; the benchmark report describes these as regression floors, not capacity
promises. The post-#762 hosted measurement records ratios of 0.624, 0.623 and
0.043 respectively for the documented 20,000 x 64-byte `set` workload. Those
results are evidence for that harness, host and workload only, not a declaration
that the service is production-ready or that other workloads have the same cost.

## Deliberate gaps

There is no durable metrics store, remote exporter, tracing, alerting or
dashboard; the OpenMetrics listener is only a bounded loopback scrape surface.
There are no keyspace hit/miss or network-byte counters, CPU,
replication-traffic or per-policy eviction-latency series, and no claim of
allocator-level memory accounting. Missing fields are omissions, not zeroes. These boundaries should be
considered alongside [configuration and startup](configuration-and-startup.md),
[security and audit](security-and-audit.md), and
[persistence and recovery](../storage/persistence-and-recovery.md).
