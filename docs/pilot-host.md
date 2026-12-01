# Disposable dedicated-CPU pilot host

`scripts/pilot_host.py` rents one Hetzner Cloud dedicated-vCPU server, boots it
with a repository cloud-init recipe, waits for the benchmark run, copies the
evidence back and destroys the server. Benchmark logic stays in the recipe and
repository scripts; the client only provisions and cleans up.

```sh
export HCLOUD_TOKEN=...
scripts/pilot_host.py run \
  --commit "$(git rev-parse HEAD)" \
  --profile standard \
  --ssh-key pilot \
  --ssh-identity ~/.ssh/pilot \
  --max-lifetime 90m
```

The token is read from `HCLOUD_TOKEN` or `--token-file` and passed only in the
child process environment. It is never written into the recipe, evidence,
commands, labels or log output.

## What runs

`ci/pilot-host.cloud-init.yaml` is rendered with the exact commit, profile and
lifetime. On the host it records `lscpu`, kernel, steal time and the CPU governor,
sets the `performance` governor, builds the candidate from the pinned toolchain
and builds both pinned Redis and Valkey reference servers with `BUILD_TLS=yes`.
It installs the pinned .NET SDK, then runs:

1. `scripts/pr-performance-gate.py` with the candidate, pinned Valkey and pinned
   load generator;
2. `scripts/controlled_run.py` for the stated-SLO controlled cohort;
3. `scripts/upstream/daily_prepare.py` followed by
   `scripts/upstream/daily.py --smoke`, the .NET-inclusive five-server matrix.

Evidence, logs, build metadata, tool versions and a `run.txt` status file are
written under `/var/lib/pilot/evidence`. `/var/lib/pilot/DONE` is the sentinel
the client waits for; it is written on success and failure. The client copies the
directory with `scp`.

The recipe schedules `systemctl poweroff` with `systemd-run --on-active` at boot
and again from the runner, so the host powers off even if the client is gone or
provisioning fails. The client also stops waiting at `--max-lifetime`.

Profiles change the requested lifetime/workload budget recorded in the recipe;
they do not relax the benchmark harness or add an alternate measurement path.
`smoke` is a short connectivity check, `standard` is the default pilot run and
`extended` is for a longer retained cohort.

## Lifecycle and cleanup

The script creates exactly one server named and labelled:

```text
rillcache-pilot=1
run=<label>
```

`run` always destroys the server on success, failure, SIGINT/SIGTERM or an
unexpected exception. `--keep-on-failure` retains a failed host and prints the
label; remove it later with:

```sh
scripts/pilot_host.py cleanup --label <label>
```

Omitting `--label` on cleanup destroys every host carrying
`rillcache-pilot=1`. A pre-existing evidence path is refused rather than
overwritten.

## Dry run

`--dry-run` performs no network or cloud action and needs no token. It renders
the recipe beside the requested evidence path and prints the exact `hcloud`,
`ssh` and `scp` commands that would run:

```sh
scripts/pilot_host.py run --commit HEAD --dry-run --output /tmp/pilot-evidence
```

## Prerequisites and limits

- A Hetzner Cloud account, an API token with server create/delete access, and the
  `hcloud` CLI and OpenSSH client installed locally.
- An existing SSH key registered with Hetzner. Pass its name with `--ssh-key`
  and its private key with `--ssh-identity`; root SSH access is used only for
  this disposable host.
- The host type defaults to `ccx33` (dedicated vCPU, 8 vCPU/32 GiB). Cloud
  pricing, quota and image availability are operator responsibilities.
- The recipe downloads the pinned Rust toolchain, source archives and NuGet
  packages at boot. It verifies Redis/Valkey source SHA-256 and the .NET SDK
  SHA-512; the Rust installer itself is the standard rustup bootstrap and is
  recorded by version in the evidence.
- Only Linux x86_64 is supported. The host is not an HA, production or
  long-lived benchmark machine, and no result is a production SLO claim.
- `--max-lifetime` is bounded to 1 minute through 24 hours. The client enforces a
  local deadline and the host enforces an independent poweroff timer.

Evidence from `tests/test_pilot_host.py` covers dry-run rendering without cloud
calls, token-file/environment precedence, label validation, single-create
arguments, cleanup selectors, failure/interrupt cleanup and both lifetime
enforcement paths.
