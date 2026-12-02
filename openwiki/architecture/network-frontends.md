---
type: Concept
title: Network frontends
description: Describes Rillcache's plaintext RESP, native TLS RESP, and loopback OpenMetrics listeners. Covers admission, transport loops, framing and deadline bounds, TLS policy, metrics isolation, and frontend-specific failures.
tags: [networking, resp, tls, metrics, timeouts]
verified:
  - by: openwiki/0.9.0
    at: 2026-12-02T07:42:51.447Z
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
  - id: openwiki-source-8b1cf066d6cb019122f073f8
    resource: repo://tests/network_modes.rs
  - id: openwiki-source-3db94691943bea6f6ca8fe88
    resource: repo://tests/tls_write_stall.rs
  - id: openwiki-source-5ba236a56b1d53c865b1b6c1
    resource: repo://tests/transport_topology.rs
generated: { by: "openwiki/0.9.0", at: "2026-12-02T07:42:51.447Z" }
---


# Network frontends

Rillcache has three separate TCP surfaces. They share configuration and
observability, but not a wire protocol or request loop:

- `--bind` accepts plaintext RESP sessions.
- `--tls-bind`, when configured, accepts RESP only after a native TLS 1.3
  handshake.
- `--metrics-bind`, when configured, accepts one bounded plain HTTP/1.1 scrape
  request and is restricted to a loopback address ([listener setup and validation](../../src/server.rs#L510-L535), [HTTP adapter](../../src/server/metrics.rs#L1-L78)).

Plaintext and TLS sessions enter the common session runtime after admission.
The metrics listener never becomes a RESP session and does not count as a
client connection.

## Acceptance, bounded request processing, and deadlines

The common transport contract is: admit a socket, read bounded bytes, parse one
complete request, execute it exactly once, buffer a bounded reply, and write
until progress or a deadline failure. Pipelined complete requests may remain in
the input buffer; a partial frame is not dispatched.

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
        Admission->>Transport: register socket and session
        loop until close or shutdown
            Transport->>Transport: bounded read
            Transport->>Parser: inspect buffered RESP bytes
            alt incomplete frame
                Parser-->>Transport: keep bytes and arm assembly deadline
            else complete frame
                Parser->>Session: dispatch once
                Session->>Store: execute or hand off data work
                Store-->>Session: reply and session action
                Session-->>Transport: append bounded output
                Transport->>Transport: write under writable readiness
            end
            alt idle, assembly, or write-stall deadline
                Transport-->>Peer: protocol error only when specified
                Transport->>Transport: close and release admission
            end
        end
    end
```

*Figure: socket acceptance through bounded read, parse, write, and timeout handling.*

Default RESP limits are `max_frame_bytes = 2 MiB`, `max_bulk_bytes = 1 MiB`,
`idle_timeout = 30 s`, `frame_assembly_timeout = 60 s`, and
`write_stall_timeout = 30 s` ([defaults](../../src/server.rs#L431-L465), [parser defaults and argument cap](../../src/protocol.rs#L8-L35)). Configuration can disable or tune the timeout
options where allowed; `max_frame_bytes` cannot exceed 512 MiB and
`max_bulk_bytes` cannot exceed the frame limit ([validation](../../src/server.rs#L510-L535)). The parser also bounds the
argument count to the frame-derived cap, with a ceiling of 1,048,576
arguments. Advertised lengths are checked before payload allocation, and the
parser borrows ordinary RESP arguments from the input buffer. Redis inline
commands are supported by the same dispatch API and own only their decoded
arguments while the callback runs; no other undocumented protocol is implied.

A frame that is incomplete when the frame limit is reached returns
`-ERR Protocol error: request frame limit exceeded` and closes. Malformed RESP
gets the corresponding `-ERR Protocol error: ...` reply and closes that
connection; a valid complete frame is dispatched once, including when later
pipelined data is present. An incomplete frame uses the assembly deadline,
whereas an otherwise idle connection uses `idle_timeout`. Complete buffered
requests are processed before inactivity checks, and completing a frame clears
its assembly deadline. A pending reply uses the effective write-stall deadline,
which is the smaller of `write_stall_timeout` and `idle_timeout` when both are
present.

Read progress does not excuse a frame that never completes. Conversely, a
client that is slowly reading but continues to make write progress is retained;
only a no-progress write through the effective deadline closes it. Unsent output
is discarded on close, and admission state is released with the connection
([per-frame deadline state](../../src/frame_deadline.rs#L1-L46), [shared client loop](../../src/server.rs#L1527-L1798)).

## Plaintext listener and execution modes

On the supported Unix default, `Server::bind` selects the Mio readiness reactor.
It uses edge-triggered readiness, accepts at most 64 sockets per accept pass and
services at most 256 runnable turns per pass. A runnable connection remains
queued until `WouldBlock`, so correctness does not depend on receiving another
edge. Slot indices can be reused, but selector tokens are monotonic and checked
against the live slot; a stale event cannot operate on a replacement socket.

Admission happens immediately after accept. The listener records the connection
and, when the live client count is already at `max_clients`, sends
`-ERR max number of clients reached\r\n`, then closes. The socket is registered
only for an admitted client. The permit, registry entry, Pub/Sub registration,
and control handle are released on normal close, protocol failure, EOF, worker
failure, or shutdown.

A configured `socket_workers` value partitions connection I/O ownership; it does
not partition the keyspace. A worker reactor may execute only connection-local
commands such as `PING`, `ECHO`, and `QUIT`. Before transactions,
subscriptions, MONITOR, blocked or paused sessions, or data commands, it
migrates the socket, input/output buffers, session, and Pub/Sub receiver to the
data owner. The receiving reactor registers a fresh selector token. Handoff
changes the connection executor, not the data-owner boundary.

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

*Figure: connection-local work can stay on a worker; stateful work crosses to the owner.*

The fixed-worker fallback uses managed worker lanes rather than an unbounded
queue. Blocking client workers have a bounded 100 ms lease for a socket loan;
fixed workers use nonblocking polling with a 50-microsecond active window after
progress. These are scheduling mechanisms, not latency or fairness guarantees.
On Linux, the managed accept path may install a 10 ms receive timeout before
switching the listener to blocking accept. If timeout setup fails, it keeps
nonblocking accept; other platforms do not use that optimization.

Explicit Tokio is eligible only when the bind-time policy permits it (notably,
fixed workers, append-only persistence, ACL files, audit logging, and audit
syslog disable that path). It uses current-thread network runtimes and bounded
routing lanes. Ordinary local commands stay on the accepting runtime; disk or
compatibility work uses one separately bounded cold-I/O service. A saturated
lane does not drop an already accepted socket. Runtime zero preserves the
launcher affinity; remote workers only attempt affinity inside the inherited
CPU set, and failure to pin is non-fatal. Transport-task panics stop the server;
connection-local I/O errors close only the affected session.

## Native TLS RESP frontend

The TLS listener is separate from plaintext. Each accepted socket is handed to a
`rillcache-tls-client` worker and the handshake completes before the socket
enters the shared RESP loop. The server configures TLS 1.3 only, with no ALPN
because this surface is RESP rather than HTTP/2 or HTTP/3. A PEM certificate
and private key provide the default identity.

The handshake timeout defaults to 5 seconds and is an absolute phase deadline ([configuration default](../../src/server.rs#L458-L465), [handshake and post-handshake deadlines](../../src/server/tls.rs#L579-L635)).
It covers socket I/O and rustls work that can finish from already-buffered bytes.
After success, the handshake deadline is removed; the socket receives the
configured `idle_timeout` and the effective write-stall timeout. A timeout,
certificate validation error, client-certificate policy failure, mapping
failure, or handshake I/O error closes the TLS socket without a plaintext RESP
error. TLS admission therefore differs intentionally from plaintext admission:
an over-limit TLS peer is closed rather than sent the plaintext max-client
reply.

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

*Figure: native TLS validation is complete before encrypted RESP processing starts.*

SNI identities are loaded from their own PEM certificate/key pairs and names are
matched case-insensitively. Without configured SNI identities, any SNI name uses
the default identity. With identities configured, an unknown name is rejected
rather than silently falling back; at most 128 identities are accepted. Optional
CA and CRL files enable mutual TLS and revocation checks. If a fingerprint-to-
user mapping is configured, a missing certificate or unmapped fingerprint is
rejected, and the mapping must name an enabled ACL user.

Certificate, key, CA, CRL, and client-mapping files are bounded to 1 MiB. A
reload trigger causes a complete certificate/SNI/OCSP/CA/CRL/mapping generation
to be built before atomic publication. Failed builds retain the previous valid
generation; established connections retain the generation they captured, while
new handshakes use the newly published one.

### OCSP behavior

OCSP is fail-closed when configured. A staple is bounded to 1 MiB and must be a
successful `id-pkix-ocsp-basic` response. Validation examines at most 256
`SingleResponse` entries; the relevant response must be `good`, have acceptable
`producedAt` and `thisUpdate`, and have an unexpired `nextUpdate`. Its signature,
issuer binding, and SHA-256 `CertID` must identify exactly the served leaf and
issuer. Malformed, revoked, unknown, stale, or freshness-indeterminate data is
rejected. `tls-require-ocsp` requires a usable staple for the default and every
SNI identity.

Optional `tls-ocsp-fetch` refreshes only the default identity. Its endpoint must
be an operator-specified `http://` URL: HTTPS, redirects, userinfo, fragments,
queries, and unsupported host syntax are rejected. Fetches use bounded request
and response sizes, connect/read/write deadlines, configured attempts, and
bounded backoff. Only a response accepted by the same validator is atomically
published. If fetching is configured but startup cannot publish a usable staple,
startup fails. A later refresh failure leaves the prior generation in place; the
refresher is joined during teardown. SNI identities retain their
operator-provisioned staples.

## Loopback OpenMetrics listener

`--metrics-bind` is optional, and configuration rejects non-loopback addresses
([validation](../../src/server.rs#L510-L535)). When enabled, a separate
`rillcache-metrics` thread accepts one connection at a time. It reads one
request of at most 8 KiB with two-second read and write timeouts, returns at
most 64 KiB, and closes the connection ([bounds and handler](../../src/server/metrics.rs#L16-L78)).

Only a plain `GET` request line with an `HTTP/1.x` version is accepted.
`GET /metrics` returns content type
`application/openmetrics-text; version=1.0.0; charset=utf-8`; another path is
404, while a non-GET or malformed request line is 400. An over-8 KiB request is
rejected and the connection closes. This is a tiny HTTP/1.1 scrape adapter, not
a general HTTP server, public API, authenticated client surface, or RESP
endpoint.

The response is rendered from one internal `INFO all` snapshot plus a bounded
latency histogram, ends with `# EOF`, and uses fixed metric names with no labels
for keys, users, or command names. It includes connection/admission,
command/error, expiry/eviction, client, payload, Pub/Sub, persistence, OCSP,
and latency metrics. Rendering does not increment the counters it reports, and a
scrape is not counted as a client connection.

## Shutdown and focused tests

Shutdown stops acceptance, closes registered controls, drains or force-closes
clients after the bounded drain interval, and joins client, network, TLS, and
metrics threads. The cold-I/O service and remote tasks are joined; worker exits
and panics are reported rather than silently detached.

The focused contracts are covered by:

- [`tests/network_modes.rs`](../../tests/network_modes.rs): fragmented and pipelined RESP, wire-error isolation,
  live admission limits, blocked/Pub/Sub sessions, and all plaintext modes.
- [`tests/frame_assembly_deadline.rs`](../../tests/frame_assembly_deadline.rs): a trickled partial frame expires at the
  assembly deadline while a healthy client remains usable; a complete buffered
  request can outlive that deadline.
- [`tests/native_tls.rs`](../../tests/native_tls.rs): TLS 1.3, SNI, mTLS, CRL policy, OCSP capture, handshake
  deadlines, and reload retention.
- [`tests/tls_write_stall.rs`](../../tests/tls_write_stall.rs): a non-reading TLS client is shed after the
  configured write-stall deadline, while a progressing reader is retained.
- [`tests/transport_topology.rs`](../../tests/transport_topology.rs): runtime-zero affinity, remote worker affinity,
  mixed TLS compatibility topology, and joined shutdown.
- [`tests/metrics.rs`](../../tests/metrics.rs) and [`src/server/metrics.rs`](../../src/server/metrics.rs): loopback-only binding,
  bounded HTTP parsing, fixed-cardinality output, and operation beside worker
  and TLS modes.

For session sequencing after admission, see [request lifecycle](request-lifecycle.md).
