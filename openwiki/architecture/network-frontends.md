---
type: Concept
title: Network frontends
description: Describes Rillcache's separate plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners. Covers admission, bounded framing, deadlines, execution hand-offs, TLS policy, and frontend-specific failures.
tags: [networking, resp, tls, metrics, timeouts]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T08:38:52.484Z
sources:
  - id: openwiki-source-0f462242e3ff3eed32ba938e
    resource: repo://src/frame_deadline.rs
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
  - id: openwiki-source-8b1cf066d6cb019122f073f8
    resource: repo://tests/network_modes.rs
  - id: openwiki-source-3db94691943bea6f6ca8fe88
    resource: repo://tests/tls_write_stall.rs
  - id: openwiki-source-5ba236a56b1d53c865b1b6c1
    resource: repo://tests/transport_topology.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T08:38:52.484Z" }
---

# Network frontends

Rillcache exposes three deliberately separate TCP surfaces:

- `--bind` accepts plaintext RESP sessions.
- `--tls-bind`, when configured, accepts RESP only after a native TLS 1.3 handshake.
- `--metrics-bind`, when configured, accepts one bounded plain HTTP/1.1 scrape request and is restricted to a loopback address ([listener setup and validation](../../src/server.rs#L941-L1015), [HTTP adapter](../../src/server/metrics.rs#L1-L78)).

Plaintext and TLS sessions eventually use the common RESP session loop. The metrics listener never becomes a RESP session and is not included in the client-connection count.

## Acceptance, framing, and deadlines

The RESP transport contract is: accept a socket, read into a bounded buffer, parse one complete request, execute it once, buffer a bounded reply, and write while progress is possible. Complete pipelined requests may remain in the input buffer; a partial frame is never dispatched.

```mermaid
sequenceDiagram
    participant Peer
    participant Listener
    participant Admission
    participant Transport
    participant Parser
    participant Session
    participant Store
    Peer->>Listener: TCP connect
    Listener->>Admission: accept and count
    alt limit reached
        Admission-->>Peer: plaintext error or TLS close
        Admission->>Listener: close socket
    else admitted
        Admission->>Transport: register session
        loop until close or shutdown
            Transport->>Transport: bounded read
            Transport->>Parser: inspect buffered RESP bytes
            alt incomplete frame
                Parser-->>Transport: retain bytes and arm assembly deadline
            else complete frame
                Parser->>Session: dispatch once
                Session->>Store: execute or hand off
                Store-->>Session: reply and session action
                Session-->>Transport: append bounded output
                Transport->>Transport: write under deadline
            end
            alt idle, assembly, or write-stall deadline
                Transport-->>Peer: protocol error only when specified
                Transport->>Transport: close and release admission
            end
        end
    end
```

*Figure: socket acceptance through bounded read, parse, execution, reply, and timeout handling.*

Default RESP limits are `max_frame_bytes = 2 MiB`, `max_bulk_bytes = 1 MiB`, `idle_timeout = 30 s`, `frame_assembly_timeout = 60 s`, and `write_stall_timeout = 30 s` ([defaults](../../src/server.rs#L414-L468), [parser defaults](../../src/protocol.rs#L8-L35)). Startup validation permits timeout tuning within its configured bounds; `max_frame_bytes` cannot exceed 512 MiB and `max_bulk_bytes` cannot exceed the frame limit ([validation](../../src/server.rs#L496-L535)). The argument count is derived from the frame size and capped at 1,048,576. Advertised lengths are checked before payload allocation, and ordinary RESP arguments are borrowed from the input buffer. Redis inline commands use the same dispatch API but own decoded arguments only for the callback; this page does not imply support for another wire protocol ([parser and dispatch](../../src/protocol.rs#L68-L132)).

If a partial frame fills the frame limit, the session receives `-ERR Protocol error: request frame limit exceeded` and closes. Malformed RESP receives the corresponding `-ERR Protocol error: ...` and closes that connection. A complete frame is dispatched exactly once, including when later pipelined bytes are already buffered. The first observation of an incomplete frame starts a monotonic assembly deadline; further fragments do not extend it, and completing the frame clears it ([frame deadline state](../../src/frame_deadline.rs#L1-L46)). An otherwise idle connection uses `idle_timeout`. A pending reply uses the smaller of `write_stall_timeout` and `idle_timeout` when both are configured. A reader that continues to make write progress is retained; a no-progress write is shed. Unsent output is discarded on close, and session registration, Pub/Sub state, and admission are released by the client-loop cleanup ([shared client loop](../../src/server.rs#L1527-L1830)).

## Plaintext admission and execution modes

Admission occurs immediately after plaintext accept. The server records the connection and, if the live count is already at `max_clients`, writes `-ERR max number of clients reached\r\n`, shuts down the socket, and does not register it as a client. Accepted clients receive configured idle and write-stall socket deadlines before entering the session loop ([plaintext accept path](../../src/server.rs#L1220-L1300)). EOF, protocol failure, worker failure, and shutdown all release the client registry and related handles.

On the Unix readiness path, the reactor is edge-triggered: it accepts at most 64 sockets per pass and services at most 256 runnable turns per pass. Runnable connections remain queued until `WouldBlock`, so correctness does not depend on another readiness edge. Selector tokens are monotonic and checked against the live slot, preventing a stale event from operating on a replacement socket ([reactor](../../src/server/reactor.rs#L1-L180)).

A configured `socket_workers` value partitions connection-I/O ownership, not the keyspace. A worker reactor may execute only connection-local commands such as `PING`, `ECHO`, and `QUIT`. Before transactions, subscriptions, MONITOR, blocked or paused sessions, or data commands, it hands the socket, buffers, session, and Pub/Sub receiver to the data owner; the receiving reactor registers a fresh selector token. Handoff changes the connection executor, not the data-owner boundary ([handoff](../../src/server/handoff.rs#L1-L180), [shared reactor selection](../../src/server.rs#L1218-L1229)).

```mermaid
sequenceDiagram
    participant Worker as worker reactor
    participant Owner as owner reactor
    participant Data as data owner
    Worker->>Worker: execute local command when safe
    Worker->>Owner: transfer socket buffers and session state
    Owner->>Owner: register fresh token
    Owner->>Data: execute stateful or data command
    Data-->>Owner: reply and updated session state
    Owner-->>Worker: continue transport ownership when applicable
```

*Figure: connection-local work can stay on a worker; stateful and data work crosses to the owner.*

The fixed-worker fallback uses managed worker lanes rather than an unbounded queue. Blocking-client socket loans have a bounded 100 ms lease, and fixed workers use nonblocking polling with a 50-microsecond active window after progress; these are scheduling mechanisms, not latency or fairness guarantees. On Linux, the managed accept path may install a 10 ms receive timeout before switching the listener to blocking accept. If setup fails, accept remains nonblocking; other platforms do not use that optimization ([accept setup](../../src/server/accept.rs#L1-L38)).

Explicit Tokio is selected only when bind-time policy permits it. The policy disables that path for combinations requiring the compatibility owner, including append-only persistence, ACL files, audit logging, and TLS; Tokio uses bounded routing and cold-I/O services when enabled. A saturated lane does not drop an already accepted socket. Transport-task panics stop the server, while connection-local I/O errors close only the affected session ([policy selection](../../src/server.rs#L995-L1047), [Tokio transport](../../src/server/tokio_io.rs#L1-L180)).

## Native TLS RESP frontend

The TLS listener is separate from plaintext. Each accepted socket is handled by the TLS accept worker; the handshake completes before the socket enters the shared RESP loop. TLS is configured for TLS 1.3 only, with ALPN left empty because this is RESP rather than HTTP/2 or HTTP/3 ([TLS configuration](../../src/server/tls.rs#L1-L12), [TLS listener setup](../../src/server.rs#L955-L996)).

The handshake timeout defaults to 5 seconds and is an absolute phase deadline. It covers socket I/O and rustls work that can finish from already-buffered bytes. On success, the handshake deadline is removed and the socket receives the configured idle and effective write-stall deadlines. A timeout, certificate or client-certificate policy error, identity-mapping failure, or handshake I/O error closes the TLS socket without a plaintext RESP error. Thus TLS admission differs from plaintext admission: an over-limit TLS peer is closed rather than sent the plaintext max-client reply ([handshake transition](../../src/server/tls.rs#L579-L635)).

```mermaid
sequenceDiagram
    participant Listener as TLS listener
    participant Worker as TLS worker
    participant Rustls
    participant RESP as shared RESP loop
    Listener->>Worker: accept socket and apply admission
    Worker->>Rustls: select generation and handshake
    alt deadline or TLS policy failure
        Rustls-->>Worker: error
        Worker->>Worker: unregister and close
    else success
        Rustls-->>Worker: encrypted stream
        Worker->>RESP: bounded RESP reads and replies
    end
```

*Figure: native TLS validation finishes before encrypted RESP processing starts.*

SNI names are matched case-insensitively. With no configured SNI identities, any SNI name uses the default identity; with identities configured, an unknown name is rejected rather than silently falling back. SNI identities have separate certificate/key pairs and are bounded by configuration. Optional CA and CRL files enable mutual TLS and revocation checks. If fingerprint-to-user mapping is configured, a missing certificate or unmapped fingerprint is rejected, and the mapping must reference an enabled ACL user ([SNI resolver and certificate mapping](../../src/server/tls.rs#L40-L75), [mapping validation](../../src/server/tls.rs#L521-L570)).

Certificate, key, CA, CRL, and client-mapping files are bounded to 1 MiB. A reload trigger builds a complete certificate/SNI/OCSP/CA/CRL/mapping generation before atomic publication. Failed builds retain the previous generation; established connections retain the generation they captured, while new handshakes use the published generation ([reload](../../src/server/tls.rs#L521-L570)).

### OCSP behavior

Configured OCSP is fail-closed. A staple is bounded to 1 MiB and must validate as a successful `id-pkix-ocsp-basic` response for the served leaf and issuer. The validator rejects malformed, revoked, unknown, stale, or freshness-indeterminate data; `tls-require-ocsp` requires a usable staple for the default and every SNI identity ([OCSP validation](../../src/server/ocsp.rs#L1-L220), [configuration check](../../src/server.rs#L496-L512)).

Optional `tls-ocsp-fetch` refreshes only the default identity. Its endpoint and fetch response are bounded and subject to configured attempts, deadlines, and backoff. Only a response accepted by the same validator is atomically published. If fetching is configured but startup cannot publish a usable staple, startup fails; a later refresh failure leaves the prior generation in place. SNI identities retain their operator-provisioned staples, and the refresher is joined during teardown ([refresh lifecycle](../../src/server/tls.rs#L78-L220)).

## Loopback OpenMetrics listener

`--metrics-bind` is optional, and configuration rejects non-loopback addresses. When enabled, a separate `rillcache-metrics` thread accepts one connection, handles it synchronously, and closes it. It reads at most 8 KiB with two-second read and write timeouts and emits at most 64 KiB ([metrics implementation](../../src/server/metrics.rs#L16-L110)).

Only a plain `GET` request line with an `HTTP/1.x` version is accepted. `GET /metrics` returns `application/openmetrics-text; version=1.0.0; charset=utf-8`; another path is 404, while a non-GET or malformed request line is 400. An over-8 KiB request is rejected and the connection closes. Query text is stripped from path matching. This is a tiny HTTP/1.1 scrape adapter, not a general HTTP server, authenticated client surface, or RESP endpoint ([request parser](../../src/server/metrics.rs#L78-L110)).

The body is rendered from one internal `INFO all` snapshot plus a bounded latency histogram, ends with `# EOF`, and uses fixed metric names with no labels for keys, users, or command names. Rendering does not increment the counters it reports, and a scrape is not counted as a client connection. The integration tests check agreement with `INFO`, fixed cardinality, no key/value leakage, operation beside worker modes and TLS, and rejection of non-GET or unknown paths ([metrics rendering](../../src/server/metrics.rs#L112-L220), [focused tests](../../tests/metrics.rs#L122-L238)).

## Shutdown and focused tests

Shutdown stops acceptance, signals metrics and TLS workers, joins them, and reports worker exits or panics rather than silently detaching them. The client loop closes registered controls and releases client state; append-only mode flushes the journal on server-handle shutdown ([server shutdown](../../src/server.rs#L1470-L1530)).

Focused contracts include:

- [`tests/network_modes.rs`](../../tests/network_modes.rs): fragmented and pipelined RESP, wire-error isolation, admission limits, blocked/Pub/Sub sessions, and plaintext modes.
- [`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs): a trickled partial frame expires while a healthy client remains usable; a complete buffered request can outlive that deadline.
- [`tests/native_tls.rs`](../../tests/native_tls.rs): TLS 1.3, SNI, mTLS, CRL policy, OCSP, handshake deadlines, and reload retention.
- [`tests/tls_write_stall.rs`](../../tests/tls_write_stall.rs): a non-reading TLS client is shed after the configured write-stall deadline, while a progressing reader is retained ([test](../../tests/tls_write_stall.rs#L112-L209)).
- [`tests/transport_topology.rs`](../../tests/transport_topology.rs): runtime affinity, mixed TLS topology, and joined shutdown.
- [`tests/metrics.rs`](../../tests/metrics.rs): loopback-only binding, bounded HTTP parsing, fixed-cardinality output, and operation beside worker and TLS modes.

For sequencing after admission, see [request lifecycle](request-lifecycle.md).
