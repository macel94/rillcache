---
type: Concept
title: Network frontends
description: Describes plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners, including admission, socket ownership, bounded framing, deadlines, backpressure, and shutdown behaviour.
tags: [networking, resp, tls, metrics, connection-workers]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T21:01:29.744Z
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
  - id: openwiki-source-c8abb5e89a8b91e13c75a5f8
    resource: repo://tests/server_tls_signal_shutdown.rs
  - id: openwiki-source-3db94691943bea6f6ca8fe88
    resource: repo://tests/tls_write_stall.rs
  - id: openwiki-source-5ba236a56b1d53c865b1b6c1
    resource: repo://tests/transport_topology.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T21:01:29.744Z" }
---

# Network frontends

Rillcache deliberately separates its TCP surfaces:

- `--bind` accepts plaintext RESP sessions.
- `--tls-bind`, when configured, accepts RESP only after a native TLS 1.3 handshake.
- `--metrics-bind`, when configured, accepts one bounded plain HTTP/1.1 scrape request and is restricted to a loopback address ([listener setup](../../src/server.rs#L941-L1015), [HTTP adapter](../../src/server/metrics.rs#L1-L78)).

Plaintext and TLS sessions eventually use the common RESP session machinery. The metrics listener never becomes a RESP session and is not included in the client-connection count.

## Accept to close

The transport contract is: accept a socket, read into bounded storage, parse one complete request, execute it once, accumulate reply bytes, and write while progress is possible. Complete pipelined requests may remain in the input buffer; a partial frame is never dispatched. Readiness clients perform at most one bounded socket read per pass and write in chunks of at most 64 KiB; Tokio uses a 16 KiB read buffer and 64 KiB output quantum. These are per-turn I/O bounds, not connection-capacity or memory guarantees ([client I/O](../../src/server/pool.rs#L80-L145), [Tokio bounds](../../src/server/tokio_io.rs#L12-L25)).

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
                Transport->>Transport: close and release admission
            end
        end
    end
```

*Figure: acceptance, admission, framing, execution, reply delivery, and connection cleanup.*

Default RESP limits are `max_frame_bytes = 2 MiB`, `max_bulk_bytes = 1 MiB`, `idle_timeout = 30 s`, `frame_assembly_timeout = 60 s`, and `write_stall_timeout = 30 s` ([defaults and validation](../../src/server.rs#L414-L535), [parser limits](../../src/protocol.rs#L8-L35)). `max_frame_bytes` is capped at 512 MiB and `max_bulk_bytes` cannot exceed it. Argument count is derived from frame size and capped at 1,048,576. Advertised lengths are checked before allocation; ordinary RESP arguments are borrowed from the input buffer. Inline commands use the same dispatch API but own decoded arguments only for the callback.

If a partial frame fills the frame limit, the session queues `-ERR Protocol error: request frame limit exceeded` and closes. Malformed RESP queues the corresponding `-ERR Protocol error: ...` and closes that connection. A complete frame is dispatched exactly once, including when later pipelined bytes are buffered. The first observation of an incomplete frame starts a monotonic assembly deadline; fragments do not extend it, and completing the frame clears it ([deadline state](../../src/frame_deadline.rs#L1-L46), [client polling](../../src/server/pool.rs#L145-L185)). An idle connection uses `idle_timeout`. Pending output uses the smaller of `write_stall_timeout` and `idle_timeout` when both are configured. Successful writes clear the stall; a peer that makes no write progress is shed, and unsent output is discarded on close ([I/O state](../../src/server/pool.rs#L45-L125)).

## Plaintext admission and connection ownership

The readiness reactor accepts at most 64 sockets per pass and services at most 256 runnable turns per pass. It retains runnable connections until `WouldBlock`, so correctness does not depend on another readiness edge. Selector tokens are monotonic and checked against the live slot, preventing a stale event from operating on a replacement socket ([reactor](../../src/server/reactor.rs#L1-L180)).

Admission records the connection before comparing the live count with `max_clients`. At the limit it records a rejection, writes `-ERR max number of clients reached\r\n` on plaintext, shuts down the socket, and does not register a client. Accepted clients receive configured deadlines before the session loop. EOF, protocol failure, worker failure, and shutdown all release the registry, Pub/Sub state, and admission permit ([readiness accept path](../../src/server/reactor.rs#L150-L215), [client cleanup](../../src/server/reactor.rs#L40-L75)). The Tokio frontend applies the same live limit to admission and task start; an already admitted client is not evicted when the limit is lowered ([Tokio admission](../../src/server/tokio_io.rs#L106-L136), [test](../../tests/network_modes.rs#L78-L120)).

A configured `socket_workers` value partitions connection-I/O ownership, not the keyspace. A worker reactor may execute only connection-local commands such as `PING`, `ECHO`, and `QUIT`. Before transactions, subscriptions, MONITOR, blocked or paused sessions, or data commands, it hands the socket, buffers, session, and Pub/Sub receiver to the data owner; the receiving reactor registers a fresh selector token. Handoff changes the connection executor, not the data-owner boundary ([handoff](../../src/server/handoff.rs#L1-L180), [worker coverage](../../tests/socket_workers.rs#L125-L232)).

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

*Figure: local commands can remain on a worker while stateful and data work crosses to the owner.*

The managed fixed-worker path uses bounded per-client loans rather than an unbounded queue. A blocking-client loan has a bounded 100 ms lease; fixed workers use nonblocking polling with a 50-microsecond active window after progress. These are scheduling mechanisms, not latency or fairness guarantees. On Linux, accept may install a 10 ms receive timeout before switching the listener to blocking accept. If timeout setup or the mode change fails, the listener remains nonblocking; other platforms do not use that optimization ([accept setup](../../src/server/accept.rs#L1-L38), [failure tests](../../src/server/accept.rs#L42-L105)).

Explicit Tokio is selected only when bind-time policy permits it. The policy disables it for combinations requiring the compatibility owner, including append-only persistence, ACL files, audit logging, and TLS; Tokio uses bounded routing and a cold-I/O executor when enabled. Saturating a lane does not drop an already accepted socket. A transport-task panic stops the server, while connection-local I/O errors close only the affected session ([policy](../../src/server.rs#L995-L1047), [Tokio transport](../../src/server/tokio_io.rs#L1-L180)).

## Native TLS RESP frontend

The TLS listener is separate from plaintext. Each accepted socket is handled by the TLS accept worker; the handshake completes before the socket enters the shared RESP loop. TLS is TLS 1.3 only, with no ALPN because this is RESP rather than HTTP/2 or HTTP/3 ([TLS configuration](../../src/server/tls.rs#L1-L12), [listener setup](../../src/server.rs#L955-L996)).

The handshake deadline defaults to 5 seconds and is absolute across socket I/O and rustls work that can finish from already-buffered bytes. On success it is removed and the socket receives the configured idle and effective write-stall deadlines. Timeout, certificate or client-certificate policy error, identity-mapping failure, and handshake I/O error close the TLS socket without a plaintext RESP error. An over-limit TLS peer is likewise closed rather than sent the plaintext max-client reply ([handshake transition](../../src/server/tls.rs#L582-L638)).

SNI names are matched case-insensitively. With no configured SNI identities, any name uses the default identity; with identities configured, an unknown name is rejected. Optional CA and CRL files enable mutual TLS and revocation checks. Fingerprint-to-user mapping rejects a missing certificate or unmapped fingerprint and must reference an enabled ACL user ([SNI and certificate mapping](../../src/server/tls.rs#L40-L75), [mapping validation](../../src/server/tls.rs#L524-L573)).

Certificate, key, CA, CRL, and client-mapping files are bounded to 1 MiB. A reload builds a complete certificate/SNI/OCSP/CA/CRL/mapping generation before atomic publication. Failed builds retain the previous generation; established connections retain their captured generation and new handshakes use the published one ([reload](../../src/server/tls.rs#L524-L573)).

### OCSP

Configured OCSP is fail-closed. A staple is bounded to 1 MiB and must validate as a successful `id-pkix-ocsp-basic` response for the served leaf and issuer. Malformed, revoked, unknown, stale, or freshness-indeterminate data is rejected; `tls-require-ocsp` requires a usable staple for the default and every SNI identity ([OCSP validation](../../src/server/ocsp.rs#L1-L220)). Optional `tls-ocsp-fetch` refreshes only the default identity, with bounded endpoint and response data, configured attempts, deadlines, and backoff. Only a response accepted by the same validator is published. Startup fails if configured fetching cannot publish a usable staple; later failures leave the prior generation in place, and the refresher is joined during teardown ([refresh lifecycle](../../src/server/tls.rs#L81-L223)).

## TLS and metrics boundaries

The TLS and metrics surfaces are deliberately separate from RESP: TLS terminates before shared RESP dispatch, while metrics reads a single bounded HTTP request and renders counters directly from the store without entering a client session.

```mermaid
flowchart TD
    Bind["configured listeners"] --> Plain["plaintext RESP"]
    Bind --> Secure["TLS RESP"]
    Bind --> Metrics["loopback OpenMetrics"]
    Secure --> Handshake["TLS 1.3 handshake"]
    Handshake --> RESP["shared RESP transport"]
    Plain --> RESP
    RESP --> Session["session and store"]
    Metrics --> HTTP["one bounded HTTP GET"]
    HTTP --> Snapshot["store INFO snapshot"]
    Snapshot --> Body["fixed-cardinality metrics"]
```

*Figure: TLS joins the RESP path only after authentication and handshake policy; metrics remains a local HTTP adapter.*

## Loopback OpenMetrics listener

`--metrics-bind` is optional, and configuration rejects non-loopback addresses. When enabled, a separate `rillcache-metrics` thread accepts one connection, handles it synchronously, and closes it. It reads at most 8 KiB with two-second read and write timeouts and emits at most 64 KiB ([metrics implementation](../../src/server/metrics.rs#L16-L110)).

Only a plain `GET` request line with an `HTTP/1.x` version is accepted. `GET /metrics` returns `application/openmetrics-text; version=1.0.0; charset=utf-8`; another path is 404, while non-GET or malformed request lines are 400. An over-8 KiB request is rejected and the connection closes. Query text is stripped from path matching. The body is a fixed metric set rendered from one internal `INFO all` snapshot, with no labels for keys, users, or command names, and is bounded to 64 KiB. This is a tiny HTTP/1.1 scrape adapter, not a general HTTP server, authenticated client surface, or RESP endpoint ([metrics bounds and rendering](../../src/server/metrics.rs#L16-L110)).

## Shutdown and boundary tests

Shutdown stops acceptance, signals metrics and TLS workers, joins them, and reports worker exits or panics rather than silently detaching them. The client loop closes registered controls and releases client state. Tokio shutdown first stops reads and drains admitted output only within `CLIENT_DRAIN_TIMEOUT`; it then closes controls. A first SIGTERM therefore permits a bounded graceful drain, while a second SIGTERM forces non-zero termination. The TLS signal tests also show that pending handshake clients are cancelled without replaying their mutations, and that an unread large reply is only partially drained before successful exit ([Tokio shutdown](../../src/server/tokio_io.rs#L136-L181), [drain control](../../src/server/tokio_io.rs#L390-L430), [TLS signal test](../../tests/server_tls_signal_shutdown.rs#L230-L418)).

Focused contracts are:

- [`tests/network_modes.rs`](../../tests/network_modes.rs): fragmented and pipelined RESP, malformed-wire isolation, live client limits, blocked/Pub/Sub sessions, and plaintext, worker, and Tokio modes.
- [`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs): a trickled partial frame expires while a healthy client remains usable; a complete buffered request can outlive that deadline.
- [`tests/socket_workers.rs`](../../tests/socket_workers.rs): owner-local readiness, migration preserving session state and pipeline order, blocked/Pub/Sub ownership, and large local replies under backpressure.
- [`tests/native_tls.rs`](../../tests/native_tls.rs): TLS 1.3, SNI, mTLS, CRL policy, OCSP, handshake deadlines, and reload retention.
- [`tests/tls_write_stall.rs`](../../tests/tls_write_stall.rs): a non-reading TLS client is shed after the configured write-stall deadline, while a progressing reader is retained ([test](../../tests/tls_write_stall.rs#L112-L209)).
- [`tests/server_tls_signal_shutdown.rs`](../../tests/server_tls_signal_shutdown.rs): signal cancellation, joined TLS shutdown, and no replay of pending mutations.
- [`tests/metrics.rs`](../../tests/metrics.rs): loopback-only binding, bounded HTTP parsing, fixed-cardinality output, and operation beside worker and TLS modes.

For sequencing after admission, see [request lifecycle](request-lifecycle.md).
