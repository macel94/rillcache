# TLS reply-record coalescing A/B (2026-12-10)

Advisory measurement for issue #943. This is not a protected gate, a universal
performance claim or a production qualification. It compares two native release
binaries on one existing cluster host with the repository-pinned .NET client.

## Candidate and controls

| Field | Value |
| --- | --- |
| Baseline source | `fd241d0b`; `src/`, `tests/`, `Cargo.toml` and `Cargo.lock` are identical to `0b623f99` |
| Candidate source | branch head with this change (binary hash below) |
| Baseline binary SHA-256 | `6ef6b8aa1c71ecfb0a2ea8896976ef7de180644b8469a127fe6cd6013587e14b` |
| Candidate binary SHA-256 | `b0e4e28a6cc47f907f3547821d317da8261fa1f473b31cf299a98bc1bf7698ea` |
| Host | `belacca-k3s-03` (`169.58.143.42`), 6 logical CPUs, shared with other work |
| Client | .NET SDK 10.0.404, `benchmarks/dotnet-pilot/PilotChecks.dll`, TLS 1.3 with the fixture chain pinned by SHA-256 |
| Workload | 32 connections, 10,000 keys, 300 s TTL, 8 s warm-up, 20 s measured, 1 run per process |
| Repetitions | Three alternating baseline/candidate processes per cohort; 1 KiB/P1 also five |
| Evidence | Raw JSON/logs retained at `/root/tls-ab/out` on the host and in the local `/tmp/tls-ab-*` logs; this page keeps the medians and rejected variants |

The change accepts up to 64 KiB of plaintext per `AsyncTlsStream` write instead
of 8 KiB. rustls fragments a 16 KiB reply into two maximum-size records, and one
`write_tls` call / socket write drains them; the previous path produced three
8 KiB/32-byte records and two scheduler yields per reply. The read path is
unchanged.

## Result

| Cohort | Baseline ops/s | Candidate ops/s | Ratio | Baseline p99 | Candidate p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 16 KiB, P1 | 4,207 | 6,892 | **1.638×** | 65,536 µs | 32,768 µs |
| 16 KiB, P16 | 8,935 | 14,139 | **1.583×** | 262,144 µs | 262,144 µs |
| 1 KiB, P16 | 42,225 | 48,468 | **1.148×** | 65,536 µs | 65,536 µs |
| 1 KiB, P1 | 11,611 | 11,209 | 0.965× | 16,384 µs | 16,384 µs |

The 1 KiB/P1 reply is below 8 KiB, so both binaries take the identical
single-fragment path; the 3.5% median difference is run-to-run noise (individual
runs 6.9k–12.8k) and p99 is unchanged. The candidate is not expected to move
that cohort.

`strace -f -e trace=sendto` on a 16 KiB GET changed from three `sendto` calls
(8,214 + 8,214 + 32 bytes) to one 16,438-byte `sendto`.

## Rejected read-path variants

The issue also proposed a 32 KiB ciphertext read buffer and copying rustls
plaintext directly with `BufRead::fill_buf`. Both were built and measured in
screening runs (one to two repetitions per cell); the 1 KiB/P16 regression
rejects them:

| Variant | 1 KiB/P16 | 16 KiB/P1 |
| --- | ---: | ---: |
| 32 KiB read buffer only | 0.827× | 0.843× |
| `fill_buf` only (16 KiB wire) | 0.637× | 1.572× |
| Both read changes | 0.652× | 1.000× |
| 64 KiB write only (accepted) | 1.148× | 1.638× |

The read-path experiments are retained as failed evidence. Any retry must explain
the 1 KiB/P16 burst/fairness loss before it can be proposed.

## Limits

- Shared cluster host, not dedicated or isolated hardware; absolute numbers are
  not comparable to the pilot matrix or the protected gates.
- The .NET client and server competed for the same six logical CPUs.
- Three to five alternating processes per cohort; this is a screening result, not
  a release acceptance run.
- No paid host was provisioned.
