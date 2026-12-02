---
type: architecture
title: Network frontends
description: How Rillcache accepts plaintext RESP, optional native TLS RESP and loopback-only OpenMetrics connections. Describes admission, TLS validation and reload, bounded I/O, OCSP refresh and execution hand-off into the session runtime.
tags: [networking, resp, tls, openmetrics, ocsp, backpressure]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T05:27:02.334Z
sources:
  - id: openwiki-source-b138603b71267515f1605cc6
    resource: repo://src/protocol.rs
  - id: openwiki-source-dfa02c19f5d8e4215d36f9c0
    resource: repo://src/server.rs
  - id: openwiki-source-c3dea3a700b281662bc6753a
    resource: repo://src/server/accept.rs
  - id: openwiki-source-69ecfbcf3f50c54e935ee26e
    resource: repo://src/server/handoff.rs
  - id: openwiki-source-b5d80c32e4037525d0580506
    resource: repo://src/server/metrics.rs
  - id: openwiki-source-cee75ed2a6d71c1c027b379c
    resource: repo://src/server/ocsp.rs
  - id: openwiki-source-6547ad77aa21e207968c77ed
    resource: repo://src/server/ocsp/authentication.rs
  - id: openwiki-source-94bbce60fa0b6823c92fd093
    resource: repo://src/server/ocsp/fetch.rs
  - id: openwiki-source-826a4ccc1ae5223deb619db9
    resource: repo://src/server/pool.rs
  - id: openwiki-source-c2ebcdb8436eca5e8dd3652a
    resource: repo://src/server/reactor.rs
  - id: openwiki-source-0f296229415aa5168299027b
    resource: repo://src/server/tls.rs
  - id: openwiki-source-a0714dfdfeb616719c1a0319
    resource: repo://src/server/tokio_io.rs
  - id: openwiki-source-b677509f3d7eabbfd760e3a9
    resource: repo://src/server/topology.rs
  - id: openwiki-source-b02c1992776a5de81c5a8eb9
    resource: repo://tests/frame_assembly_deadline.rs
  - id: openwiki-source-91329e7682db8d2c87e1aac4
    resource: repo://tests/metrics.rs
  - id: openwiki-source-decd3d2436e24c1119cf9879
    resource: repo://tests/native_tls.rs
  - id: openwiki-source-3db94691943bea6f6ca8fe88
    resource: repo://tests/tls_write_stall.rs
  - id: openwiki-source-5ba236a56b1d53c865b1b6c1
    resource: repo://tests/transport_topology.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T05:27:02.334Z" }
---

# Network frontends

Rillcache exposes three deliberately separate TCP frontends:

- `--bind` accepts plaintext RESP sessions.
- `--tls-bind`, when configured, accepts the same RESP session protocol after a
  native TLS 1.3 handshake.
- `--metrics-bind`, when configured, accepts a small loopback-only OpenMetrics
  endpoint. It is not a public HTTP API, an authenticated client surface or a
  session endpoint.

The first two frontends enter the common session runtime after admission; the
metrics listener reads one bounded HTTP/1.1 request and closes the connection.

## Listener and execution selection

At bind time, Unix plaintext defaults to the Mio readiness reactor. Explicit
`--io-mode tokio` is eligible only when fixed workers, append-only persistence,
an ACL file, an audit log and audit syslog are absent. A configured fixed
`worker_threads` count selects the managed worker frontend; it is also the
portable or unsupported-readiness fallback. Mio can use `socket_workers` to
partition connection I/O ownership without partitioning the keyspace. TLS has a
dedicated accept thread and per-client TLS workers, but still enters the same
session machinery after its handshake.

```mermaid
flowchart TD
    Bind["Bind plaintext and optional TLS listeners"] --> Policy{"Bind-time policy"}
    Policy -->|"Unix default"| Mio["Mio readiness reactor"]
    Policy -->|"Explicit eligible Tokio"| Tokio["Current-thread Tokio runtimes"]
    Policy -->|"Fixed workers or fallback"| Pool["Managed worker lanes"]
    Mio --> Admit["Bounded admission and registration"]
    Tokio --> Admit
    Pool --> Admit
    Bind -->|"TLS configured"| TLSAccept["Dedicated TLS accept thread"]
    TLSAccept --> TLSWorkers["Per-client TLS workers"]
    TLSWorkers --> Admit
    Admit --> RESP["Shared RESP session loop"]
```

*Figure: bind-time selection of plaintext and TLS frontend execution paths.*

The Mio policy and Tokio eligibility predicate are established during
`Server::bind`; TLS or filesystem-backed features deliberately keep plaintext
on the reactor or fallback path (`src/server.rs#L919-L983`). Runtime zero also
accepts Tokio connections and preserves the launcher's affinity; remote
current-thread runtimes only attempt affinity inside the inherited CPU set, and
failure to pin is non-fatal.

Admission is live rather than a startup-only check. Plaintext frontends attempt
`-ERR max number of clients reached\r\n` before closing an over-limit peer;
TLS closes an over-limit peer without a plaintext reply. Registration happens
only after that check. A permit and client-registry entry are released when a
connection is unregistered, including TLS handshake failure, connection failure
and worker shutdown. The admission counter covers active clients and the
managed-worker queue/transfer boundary.

## Plaintext execution and ownership

The default Unix reactor uses edge-triggered readiness (epoll on Linux and
kqueue where supported). It accepts at most 64 sockets per pass and services at
most 256 runnable turns. Work remains queued until `WouldBlock`, so correctness
does not depend on another readiness edge. Slot indices are reusable, while
selector tokens are monotonic and checked against the live slot; a stale event
cannot operate on a replacement connection.

With shared socket workers, the owner reactor is the only reactor that performs
ordinary data-backed work. A worker can execute only connection-local commands
such as `PING`, `ECHO` and `QUIT`; it migrates before transactions,
subscriptions, MONITOR, blocked or paused sessions, or data commands. The
transfer carries the socket, buffers, session and Pub/Sub receiver, and the new
owner registers a fresh selector token. This changes the connection executor,
not the data-owner boundary.

```mermaid
sequenceDiagram
    participant Kernel
    participant Worker as Worker reactor
    participant Owner as Owner reactor
    participant Data as Data owner
    Kernel->>Worker: Readiness for accepted socket
    Worker->>Worker: Run connection-local command
    Worker->>Owner: Transfer socket buffers session and pubsub receiver
    Owner->>Owner: Register fresh selector token
    Owner->>Data: Execute stateful or data command
    Data-->>Owner: Reply and session state
    Owner-->>Kernel: Flush under writable readiness
```

*Figure: a connection-local command may remain on its reactor, while stateful work is handed to the data owner.*

The managed fallback uses blocking client workers with bounded scheduling. On
small CPU-capacity hints, a busy client may briefly lend its socket to an
existing worker; the bounded lease has one outstanding loan and a 100 ms
maximum epoch. Fixed workers instead use nonblocking round-robin polling with a
50-microsecond active window after progress. These are scheduling mechanisms,
not fairness, latency or scaling guarantees.

Eligible plain Tokio uses current-thread runtimes and keeps the data owner on
the accepting runtime for ordinary commands. With TLS or multiple network
runtimes it uses one external compatibility owner and one bounded cold-I/O
service; disk-capable or compatibility work is queued there while ordinary
local commands remain local. Tokio routes sockets through bounded lanes without
dropping a pending socket merely because another lane is full. Shutdown stops
acceptance, joins client and remote tasks, drains the cold service and then
joins it; transport-task panics become server errors, while connection-local
I/O errors close only that session.

## Native TLS admission and handshake

`--tls-bind` creates a separate nonblocking listener. Each accepted socket is
made blocking before a `rillcache-tls-client` worker performs the handshake.
Rustls is configured for TLS 1.3 only. A PEM certificate and private key define
the default identity. Optional SNI identities are loaded from their own PEM
certificate/key pairs; SNI names are matched case-insensitively. Without SNI
identities, any SNI name uses the default identity. With identities configured,
an unknown name is rejected rather than falling back to the default. At most
128 identities are accepted.

An optional PEM CA enables mutual TLS, and an optional CRL applies certificate
revocation checks. A fingerprint-to-user mapping can attach an enabled ACL user;
when mapping is configured, a missing certificate or unmapped fingerprint is
rejected. The mapping is validated against enabled ACL users before publication.
The handshake completes before the socket enters the shared RESP loop.

The handshake timeout defaults to 5 seconds and is an absolute phase deadline.
It covers both socket I/O and rustls work that can finish from already-buffered
handshake bytes. After success, the handshake deadline is removed and the
configured `idle_timeout` plus the effective write-stall timeout apply.

```mermaid
sequenceDiagram
    participant Listener as TLS listener
    participant Client as TLS worker
    participant Rustls
    participant RESP as RESP session
    Listener->>Client: Accept socket and register client
    Client->>Rustls: Load current generation and handshake
    alt Timeout or certificate mapping failure
        Rustls-->>Client: Error
        Client->>Client: Unregister and close
    else Successful handshake and identity
        Rustls-->>Client: Encrypted stream
        Client->>RESP: Enter shared session loop
        RESP-->>Client: Bounded encrypted replies
    end
```

*Figure: native TLS validation completes before the encrypted stream enters the shared RESP loop.*

### OCSP and reload

OCSP is bounded, validated and fail-closed. A configured staple file is at most
1 MiB and must contain a successful `id-pkix-ocsp-basic` response. Parsing
examines at most 256 `SingleResponse` entries; every entry must be `good`, have
acceptable `producedAt` and `thisUpdate`, and provide an unexpired
`nextUpdate`. Cryptographic authentication requires the served leaf followed
by its issuer, a valid issuer signature, and exactly one response whose
SHA-256 `CertID` identifies that leaf and issuer. Malformed, revoked, unknown,
stale or freshness-indeterminate staples reject the generation.
`tls-require-ocsp` requires a staple for the default and every SNI identity; it
does not replace the client's certificate-ID binding check.

Optional `tls-ocsp-fetch` refreshes only the default identity. Its endpoint must
be an operator-specified `http://` URL: HTTPS, userinfo, fragments, queries,
unsupported host syntax and redirects are not accepted. Each bounded POST has
connect, read and write deadlines, a 1 MiB response cap and at most the
configured attempts with bounded backoff. The fetched bytes pass the same
semantic and cryptographic validator before atomic publication. Startup fails
if fetching is configured but no usable staple can be published; later failures
leave the previous generation in place, and the refresh thread is joined on
drop. SNI identities retain their operator-provisioned staples rather than
being guessed from a responder URL.

```mermaid
sequenceDiagram
    participant Startup as TLS startup
    participant Refresher
    participant HTTP as HTTP responder
    participant Validator
    participant Generation
    Startup->>Refresher: Parse http endpoint and warm staple
    Refresher->>Validator: Validate cached staple
    alt Missing or expiring staple
        Refresher->>HTTP: Bounded OCSP POST
        HTTP-->>Refresher: Response bytes
        Refresher->>Validator: Validate status times signature and CertID
        Validator-->>Generation: Atomically publish staple and reload trigger
    else Usable staple
        Validator-->>Generation: Keep current staple
    end
    alt Startup validation fails
        Generation-->>Startup: Refuse to start
    else Refresh later fails
        Generation-->>Startup: Retain last valid generation
    end
```

*Figure: OCSP refresh uses HTTP only and publishes only responses accepted by the same validator used at TLS startup.*

A reload trigger is checked when a handshake starts. Rillcache builds the full
certificate, SNI, OCSP, CA/CRL and client-mapping generation before atomically
publishing it. A failed build retains the previous valid generation, and an
established connection retains the generation it captured. New handshakes see
the newly published generation. Certificate, key, CA, CRL and mapping files are
bounded to 1 MiB; certificate mappings and SNI identities also have configured
cardinality limits.

## Loopback OpenMetrics listener

`metrics-bind` is optional and configuration validation rejects any non-loopback
address. When enabled, the server binds a nonblocking listener and starts a
separate `rillcache-metrics` thread. The listener accepts one connection at a
time, reads one request of at most 8 KiB with two-second read and write
timeouts, and returns at most 64 KiB before closing.

Only a plain `GET` request line with an `HTTP/1.x` version is accepted. `GET
/metrics` returns `application/openmetrics-text; version=1.0.0; charset=utf-8`;
other paths return 404 and non-GET or malformed request lines return 400. A
request that exceeds the 8 KiB bound is rejected by the bounded reader and the
connection is closed. This tiny HTTP/1.1 wire parser is an operational scrape
adapter, not a general HTTP server and does not enter the RESP session runtime.

The body is rendered from one internal `INFO all` snapshot and a bounded latency
histogram, ends with `# EOF`, and uses fixed metric names with no labels for
keys, users or command names. It includes connection/admission, command/error,
expiry/eviction, client, payload, Pub/Sub, persistence and latency metrics.
The scrape itself does not increment the counters it reports. A metrics scrape
also does not count as a client connection. The listener works independently
in Mio, fixed-worker and TLS configurations.

```mermaid
sequenceDiagram
    participant Scraper
    participant Metrics as Metrics listener
    participant Store
    Scraper->>Metrics: GET /metrics
    Metrics->>Store: INFO snapshot and latency histogram
    Store-->>Metrics: Fixed-cardinality values
    Metrics-->>Scraper: OpenMetrics body and EOF
    Metrics->>Metrics: Close connection
```

*Figure: the loopback metrics request is a bounded scrape path beside, not inside, RESP sessions.*

## Bounded I/O and failure behaviour

All RESP frontends bound input, output and inactivity. The default configuration
uses a 2 MiB `max_frame_bytes` limit (with a 1 MiB `max_bulk_bytes` limit), a
30-second `idle_timeout`, a 60-second `frame_assembly_timeout` and a
30-second `write_stall_timeout`; each timeout can be disabled or tuned within
configuration validation bounds where the option permits it. The frame limit is
also capped at 512 MiB, and `max_bulk_bytes` cannot exceed it. If an incomplete
RESP frame exceeds `max_frame_bytes`, the connection receives
`-ERR Protocol error: request frame limit exceeded` and closes. An incomplete
frame uses `frame_assembly_timeout`; idle connections use `idle_timeout`; a
pending reply uses `write_stall_timeout`, capped by `idle_timeout` where both
apply. Complete buffered requests are processed before inactivity checks, and a
completed frame clears its assembly deadline.

Plain readiness and fixed-worker clients track write progress and close a
non-reading peer after the stall deadline. Tokio writes in 64 KiB chunks with a
per-progress timeout. TLS feeds rustls in 8 KiB plaintext chunks and drains
encrypted output after each chunk; `WouldBlock`, timeout or zero progress is a
stall, while successful progress clears it. A progressing reader is retained
even when a large reply takes time; a stalled reader is closed and unsent bytes
are discarded.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Reading: readable
    Reading --> Ready: complete request or WouldBlock
    Reading --> FrameDeadline: incomplete frame
    FrameDeadline --> Closed: assembly deadline expires
    FrameDeadline --> Ready: more bytes arrive
    Ready --> Writing: reply buffered
    Writing --> Ready: write progress
    Writing --> Stalled: no write progress
    Stalled --> Ready: write progress
    Stalled --> Closed: stall deadline expires
    Ready --> Closed: idle timeout or protocol error
    Closed --> [*]
```

*Figure: transport-local frame, idle and write-stall states and their close paths.*

On Linux the managed fallback installs a 10 ms receive timeout before switching
the listener to blocking accept. If setup fails it keeps nonblocking accept;
other platforms do not use this optimisation.

## Shutdown and focused coverage

Shutdown stops admission, closes registered controls, drains or force-closes
clients after the bounded drain interval, and joins client, network, TLS and
metrics threads. An enabled journal is flushed at the outer server boundary.
Panics and worker exits are reported rather than silently detached.

Focused tests cover the contracts rather than benchmark assumptions:

- `tests/network_modes.rs` and `tests/server.rs` exercise fragmented and
  pipelined RESP, live limits and plaintext worker modes.
- `tests/native_tls.rs` covers TLS 1.3, SNI, mTLS and CRL policy, OCSP capture,
  handshake deadlines and generation reload retention. `tests/ocsp_fetch.rs`
  covers HTTP-only endpoint parsing and bounded responder behaviour.
- `tests/metrics.rs` checks loopback binding, OpenMetrics content and fixed
  cardinality, rejection of non-GET/unknown paths, agreement with `INFO`, and
  operation in worker and TLS modes. `tests/cli.rs` checks configuration
  rejection of non-loopback metrics addresses.
- `src/server/tokio_io_tests.rs` exercises saturated local and remote admission
  queues and joined shutdown; `tests/frame_assembly_deadline.rs` and
  `tests/tls_write_stall.rs` cover the bounded RESP and TLS I/O deadlines.

Use Mio for the supported default Unix plaintext deployment. Use Tokio only
when its explicit opt-in and filesystem-backed configuration constraints are
acceptable; use fixed workers when a managed worker count or portable fallback
is required. Tune `max_clients`, `max_frame_bytes`, `idle_timeout`,
`frame_assembly_timeout` and `write_stall_timeout` together. For command and
session sequencing, see [request lifecycle](request-lifecycle.md).
