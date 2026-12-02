# TLS scaling validation for #897

Diagnostic evidence only: this measures an existing binary and never provisions or bills a host. It is not a PR gate and does not by itself close #897.

Use an already-authorized dedicated Linux x86-64 host with matching `ccx33`/8-vCPU hardware. This diagnostic does not provision or bill a host, and must not run on the agent workstation. Use the same host and CPU placement for all rows, with no other workload. Record the host type, location and affinity before building. This is separate from the full 12-cell pilot matrix and is not a PR gate.

The hypothesis is that, after the merged idle-deadline fix, the default 30-second budget no longer causes the 32-multiplexer throughput collapse or stuck shutdown. Expect the 8/16/32 TLS sweep to scale without that cliff. Compare TLS with both the plaintext listener of the same mixed configuration and a plaintext-only process; the latter also exposes the shared-owner cost. Retain all repetitions and report the overhead relative to each control. If throughput still collapses, tails remain outside the operator's agreed overhead, or shutdown fails, retain the evidence and keep #897 open. Agree the acceptable overhead before measuring, not after seeing results.

From the tested `main` on that host, with the checksum-verified .NET SDK 10.0.404 (`ci/pilot-dotnet-pins.json`) and the pinned Rust toolchain installed. Record the exact source SHA before measuring; it is frozen into the evidence manifest:

```bash
set -euo pipefail
git fetch origin main
source_sha=$(git rev-parse origin/main)
printf '%s\n' "$source_sha"
build=$(mktemp -d)
git archive "$source_sha" | tar -x -C "$build"
(
  cd "$build"
  cargo build --locked --offline --release --bin rillcache
  "$DOTNET_ROOT/dotnet" restore benchmarks/dotnet-pilot --locked-mode
  "$DOTNET_ROOT/dotnet" build benchmarks/dotnet-pilot -c Release --no-restore
)
binary="$build/target/release/rillcache"
assembly="$build/benchmarks/dotnet-pilot/bin/Release/net10.0/PilotChecks.dll"
python3 scripts/tls-897-probe.py "$DOTNET_ROOT/dotnet" \
  --candidate "$binary" --binary-sha256 "$(sha256sum "$binary" | cut -d' ' -f1)" \
  --assembly "$assembly" --assembly-sha256 "$(sha256sum "$assembly" | cut -d' ' -f1)" \
  --source "$source_sha" --output "$PWD/tls-897-evidence"
```

The evidence directory must not already exist. The driver starts and joins one loopback server per row, pins the fixture certificate, and preserves each command, client result, server log, shutdown status and accepted/rejected connection counters. It rotates the order of three repetitions of each mode and connection count (27 measured rows, approximately 29 minutes, not counting build time and failures). Each row uses 10,000 keys, 1 KiB values, 80/20 reads/writes, 300s TTL, one in-flight operation per multiplexer, 15s warmup and 45s measured. A multiplexer can open two sockets; do not treat the number of accepted sockets as the configured workload count.

Read `manifest.json`: `complete` requires all clean rows and clean exit of each server. The medians and TLS-to-plaintext ratios describe the measured data, not a qualification verdict. Preserve partial runs and separate hosted evidence. The pilot itself still needs the operator `matrix` profile and independent security/release sign-off.
