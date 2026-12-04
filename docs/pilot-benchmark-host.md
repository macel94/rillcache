# Disposable pilot benchmark host

One command rents a dedicated-CPU host, runs the pilot measurements, pulls the
evidence back and destroys the host. The benchmark recipe lives in
[`ci/pilot-host-cloud-init.yaml`](../ci/pilot-host-cloud-init.yaml); the driver in
[`scripts/pilot_host.py`](../scripts/pilot_host.py) only creates, waits, collects
and destroys. Nothing in a pipeline needs to know how the benchmark works.

## Run it from a laptop

```sh
# token: either a file you control, or HCLOUD_TOKEN in the environment
python3 scripts/pilot_host.py run \
    --token-file ~/hetzner.token \
    --ssh-key pilot --commit <sha> --profile matrix \
    --server-type ccx33 --location hel1 --max-lifetime 630 \
    --evidence ./pilot-evidence
```

The command prints the created server, then waits for `/var/lib/pilot/DONE`, then
`rsync`s `/var/lib/pilot/evidence` into `--evidence`. It deletes the server
afterwards — on success, on failure and on Ctrl-C. `--keep-on-failure` is the only
way to keep a failed host, and it prints the `hcloud server delete` command.

`--dry-run` renders the cloud-init and prints the exact `hcloud`, `ssh` and
`rsync` steps without contacting Hetzner (it also does not read the token).

`--profile` selects the work: `matrix` (the full TLS .NET cache-adapter cohort
on Rillcache, Redis and Valkey), `gate` (the original Valkey comparison plus
the controlled SLO cohort), `both` or `hour`. The adapter matrix needs 600
minutes of timed workload on one host. The CLI refuses lifetimes shorter than
630 minutes for `matrix` or 670 minutes for `both`, before renting anything.
Plan for eleven to twelve billed hours plus any applicable IP charge.

## Run it from a pipeline

GitHub-hosted jobs are limited to [six hours](https://docs.github.com/en/actions/reference/limits),
so the manual workflow offers `hour` and `gate` only. Run `matrix` or `both`
from a long-lived operator machine with an explicit lifetime and budget.
Hosted `hour` and `gate` rentals are capped at 330 minutes so the job can
collect evidence and delete the host before the runner deadline.

```sh
python3 scripts/pilot_host.py run --token-file "$TOKEN_FILE" --ssh-key "$KEY" \
    --commit "$GITHUB_SHA" --profile hour --evidence target/pilot-evidence
```

Keep the token in the CI secret store and materialise it as a file, or export
`HCLOUD_TOKEN`. The script never passes the token on a command line: `hcloud`
receives it through the child environment.

## Billing: every started hour is charged in full

Hetzner Cloud bills **each started hour in full**. Their billing FAQ states it
directly: *"We always round up the hourly usage of a server. If you create a
server just for a few minutes, we will still bill you for one whole hour."* The
same FAQ notes that a powered-off server still bills, because full resources stay
allocated, so only **deleting** the server stops the meter.

No usage or invoice endpoint exists for Cloud: the published OpenAPI spec
(`docs.hetzner.cloud/cloud.spec.json`, 152 paths) contains exactly one
billing-related path, `GET /pricing`, and `GET /v1/{usage,billing,costs,invoices}`
answers 404. Hetzner's Robot API (`robot-ws.your-server.de/invoice`) covers
*dedicated* servers, not Cloud. The Cloud console invoice is therefore the only
source of truth for actual spend. A `ccx33` in `hel1` is **EUR 0.2297260/h
gross** (VAT 22% included, verified through `GET /v1/pricing`), which means:

- a two-minute smoke test costs the same as a full hour: **about EUR 0.23**;
- a run that overruns 60 minutes bills a **second** hour;
- `ccx23` is EUR 0.1427400/h and a primary IPv4 adds EUR 0.0009760/h.

### The paid-hour rule

A rented host must be used for **roughly 50 of the 55 paid minutes**. The driver
enforces this instead of trusting the operator:

- every profile declares its expected busy minutes (`hour` 55, `gate` 30,
  `matrix` 600, `both` 640, `smoke` 15, `diagnose` 12);
- `run` **refuses to rent** when that is below `--minimum-busy-minutes`
  (default 50) and prints why, naming the wasted minutes and the `hour` profile;
- `--allow-short-run` is the only way to override, and it is meant for diagnosing
  the recipe, not for measuring;
- after a run the driver prints `used N min of M paid hour(s) (X% utilisation)`
  and warns when the profile finished below its declared floor.

### What the `hour` profile does

`hour` fills one paid hour with useful work rather than idling: it runs the
protected 120-record gate cohort **twice** (an independent consistency check) and
then a 15-minute soak, on top of the roughly fifteen minutes of toolchain and
reference builds. The workflow dispatches `hour` by default.

## Billing and safety

- Two independent lifetime limits: the host runs `shutdown -h +<max_lifetime>` in
  cloud-init (so a lost client cannot keep billing), and the client stops waiting
  one minute before the same deadline.
- `cleanup` deletes leftovers by label if a client died without cleaning up:

```sh
python3 scripts/pilot_host.py cleanup --label pilot-run=pilot-20261201T221500Z-1a2b
hcloud server list -l pilot-run          # or list them by label prefix
```

## What the recipe does

1. Records the environment first: `lscpu`, CPU model, kernel, `/proc/cmdline`,
   `nproc`, memory, and the `cpupower` state after switching the governor to
   `performance`.
2. Installs the toolchains with the pins from the checked-out commit: the Rust
   toolchain from `rust-toolchain.toml` and the .NET SDK from
   `ci/pilot-dotnet-pins.json`, hash-verified.
3. Builds the release binaries, the pinned reference servers, and rebuilds Redis
   and Valkey from the same pinned archives with `BUILD_TLS=yes` (the repository's
   default build has no TLS support, so a plaintext reference would otherwise be
   compared against a TLS candidate).
4. Builds the candidate and both TLS-capable references, records
   `binary.sha256`, then runs the selected profile:
   - `gate`: `scripts/pr-performance-gate.py` and
     `scripts/controlled_run.py`;
   - `matrix`: `scripts/dotnet_benchmark.py --managed` runs all 12 TLS cells
     sequentially, starting a clean, owned, reply-validated and joined server
     for each cell. The managed matrix records candidate binary SHA-256, checked-
     out source commit and worktree-dirty flag in `matrix.json` and `status.json`;
     it repeats the binary hash on each Rillcache cell and checks the candidate
     has not changed before every launch. Per-server `server.json` also retains
     the launched executable hash. The matrix records the .NET client identity,
     per-run server RSS and Linux cgroup v2 memory (when available; may include
     other processes), and the complete/partial outcome.
     Rillcache uses a 256 MiB logical payload budget to fit the 16 KiB data set;
     this is not an RSS cap. The 32 configured StackExchange.Redis multiplexers
     may each open an interactive and a subscription socket. Non-managed endpoints do not provide server memory
     readings. `--smoke` explicitly shrinks the run for harness verification and
     never counts as qualification evidence.
5. Writes `/var/lib/pilot/DONE` and powers the host off.

The evidence directory is the only thing that leaves the host, so a failed run
still leaves the logs, `env/exit.txt` and any partial results for diagnosis. The
driver reads `env/exit.txt` after collection and exits non-zero when it is
missing or non-zero, so the workflow cannot report a failed measurement as a
successful run.

## Limits

- This measures a *single-tenant VM with dedicated vCPUs*, not bare metal: the
  governor and core pinning are recorded, but physical topology and SMT siblings
  are the provider's choice. Do not compare these numbers with a bare-metal run
  without saying so.
- The gate comparison runs client and server on the same host; its own affinity
  placement separates the measured server CPU from the generator CPU, but this
  is still a single VM, not two physical machines. Absolute numbers are not
  portable.
- No secrets are baked into the image or the repository: the token stays in the
  client's environment and the recipe contains no credentials.
