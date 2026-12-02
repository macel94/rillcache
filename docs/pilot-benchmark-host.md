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
    --ssh-key rillcache-pilot --commit <sha> --profile matrix \
    --server-type ccx33 --location hel1 --max-lifetime 240 \
    --evidence ./pilot-evidence
```

The command prints the created server, then waits for `/var/lib/pilot/DONE`, then
`rsync`s `/var/lib/pilot/evidence` into `--evidence`. It deletes the server
afterwards — on success, on failure and on Ctrl-C. `--keep-on-failure` is the only
way to keep a failed host, and it prints the `hcloud server delete` command.

`--dry-run` renders the cloud-init and prints the exact `hcloud`, `ssh` and
`rsync` steps without contacting Hetzner (it also does not read the token).

`--profile` selects the work: `smoke` (client parity plus a shortened benchmark,
the cheap end-to-end check of the host and the recipe), `matrix` (the .NET adapter
benchmark and client parity from issue #872), `gate` (the repo's three-server
comparison) or `both`.

## Run it from a pipeline

The whole workflow step is one line:

```sh
python3 scripts/pilot_host.py run --token-file "$TOKEN_FILE" --ssh-key rillcache-pilot \
    --commit "$GITHUB_SHA" --profile matrix --evidence target/pilot-evidence
```

Keep the token in the CI secret store and materialise it as a file, or export
`HCLOUD_TOKEN`. The script never passes the token on a command line: `hcloud`
receives it through the child environment.

## SSH key

The driver logs in as `root` with the key registered in the Hetzner project.
Register the public half once, named `rillcache-pilot` (the script's default), so
no key flag is needed:

```sh
cat ~/.ssh/hetzner-pilot_ed25519.pub
```

The driver signs in with `/root/.ssh/hetzner-pilot_ed25519` by default (pass
`--ssh-identity PATH` for a different key) and adds `IdentitiesOnly=yes`, so it
never depends on an ssh agent. Rotate by registering a new key under a new name
and passing `--ssh-key <name> --ssh-identity <path>`; the private key never leaves
the machine that drives the run.

## Billing and safety

- Hetzner Cloud bills hourly with a monthly cap, so a two-hour run costs two
  hourly rates (roughly EUR 0.10 for `ccx33`, EUR 0.05 for `ccx23`) and deleting
  the server stops the meter.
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
4. Starts the three TLS instances through `scripts/pilot_servers.py`, runs the
   selected profile, and records `binary.sha256`, the server ports, the exit code
   and the finished timestamp.
5. Writes `/var/lib/pilot/DONE` and powers the host off.

The evidence directory is the only thing that leaves the host, so a failed run
still leaves the logs, exit code and partial results for diagnosis.

## Limits

- This measures a *single-tenant VM with dedicated vCPUs*, not bare metal: the
  governor and core pinning are recorded, but physical topology and SMT siblings
  are the provider's choice. Do not compare these numbers with a bare-metal run
  without saying so.
- The client runs on the same instance as the server for `matrix`, so absolute
  latency includes client/server contention on the same vCPUs. The three servers
  are graded identically, so the comparison is fair; absolute numbers are not
  portable.
- No secrets are baked into the image or the repository: the token stays in the
  client's environment and the recipe contains no credentials.
