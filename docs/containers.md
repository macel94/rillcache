# Thin Docker and Kubernetes delivery

Rillcache's image is ready for local evaluation, with optional passwords/ACLs,
native TLS 1.3, an append-only journal and standard `SAVE`/`BGSAVE` RDB export.
Full production compatibility is still in progress: there is no automatic/general
RDB import (only the explicit offline `rillcache-migrate import-rdb` for the
writer's own v9 subset), background/forked rewrite, automatic failover or full
client-draining shutdown.
A manual `REPLICAOF` link between two Rillcache processes is supported (see
[replication](replication.md)) but is not part of these example manifests. Keep
the plaintext listener private even when
TLS is enabled. [Production readiness](production-readiness.md) tracks the
remaining work; the [canonical gap checklist](production-readiness-gaps.md) is the
authoritative list.
Publishing an image does not deploy a service.

## Run it

Once the GHCR package is public, no login or configuration file is needed. The
30-second stop timeout accommodates the standalone shutdown deadline:

```sh
docker run --rm --init --stop-timeout 30 -p 127.0.0.1:6379:6379 ghcr.io/macel94/rillcache:latest
```

The image already runs `/rillcache --bind 0.0.0.0:6379`; the binary's standalone
and library defaults remain loopback-only. The host port above is loopback-only.
`EXPOSE` alone does not publish a host port. Do not use an unrestricted host
`-p 6379:6379` on an untrusted network. Authentication is disabled unless you
supply a password; prefer a read-only secret file over a process argument:

Options append naturally without losing the container bind default:

```sh
docker run --rm --init -p 127.0.0.1:6379:6379 ghcr.io/macel94/rillcache:latest --threads 4
docker run --rm ghcr.io/macel94/rillcache:latest --help
docker run --rm --init -p 127.0.0.1:6379:6379 \
  -v /secure/rillcache-password:/run/secrets/rillcache:ro \
  ghcr.io/macel94/rillcache:latest --requirepass-file /run/secrets/rillcache
# Or provide a multi-user ACL file (mutually exclusive with requirepass):
docker run --rm --init -p 127.0.0.1:6379:6379 \
  -v /secure/users.acl:/run/secrets/users.acl:ro \
  ghcr.io/macel94/rillcache:latest --aclfile /run/secrets/users.acl
docker compose up -d
```

`--requirepass` also works but is visible in process listings and shell history.
The file must be nonempty and at most 1024 bytes; one trailing newline is stripped.
ACL files require an enabled `default` user and use Redis-style `user ...` lines.
`ACL SAVE` needs a writable directory, so a read-only ACL mount supports loading
and runtime `ACL SETUSER` but not persisting changes; use a dedicated writable
volume if runtime ACL edits must survive a restart.

Append-only persistence is off by default. To enable it, give the container a
writable data directory and a sync policy:

```sh
docker run --rm --init -p 127.0.0.1:6379:6379 \
  -v rillcache-data:/data \
  ghcr.io/macel94/rillcache:latest --appendonly yes --dir /data
```

`--appendfsync always` acknowledges only after fsync; `everysec` (default) can
lose roughly a second; `no` only writes without an explicit sync. The root
filesystem can stay read-only because only `/data` needs to be writable. There is no
background/incremental rewrite; `BGREWRITEAOF` performs a synchronous full-state
compaction that briefly pauses command service. Configurable maintenance thresholds
can trigger the same synchronous compaction. Restart recovery ignores only an incomplete tail and fails visibly on
mid-file corruption. Stream consumer pending state is not restored. See
[persistence](persistence.md).
Rotate through authenticated `CONFIG SET requirepass` or by restarting with a new
secret. Native TLS 1.3 is available with `--tls-bind`, `--tls-cert-file` and
`--tls-key-file`; mount certificates read-only and keep the plaintext listener on
loopback/private space. See [native TLS](tls.md) and [security](security.md).

### Unix-domain socket in a container

The image runs as a non-root user, so mount a host directory that this uid may
write and bind the socket inside it; the process creates the socket file with
`--unixsocketperm` (default `0700`) and removes it on shutdown:

```sh
mkdir -p /run/rillcache-sock && sudo chown 10001:10001 /run/rillcache-sock
docker run --rm --init -v /run/rillcache-sock:/run/rillcache   ghcr.io/macel94/rillcache:latest   --unixsocket /run/rillcache/rillcache.sock --unixsocketperm 0660
redis-cli -s /run/rillcache-sock/rillcache.sock -2 PING
docker exec rillcache /rillcache --healthcheck-unixsocket /run/rillcache/rillcache.sock
```

Choose the uid the image actually runs as (the published image uses uid `10001`)
and a group mode that matches the local clients. The socket directory is
independent of `--dir`: the journal/RDB volume never needs to hold the socket.
An existing path inside the mounted directory is refused rather than unlinked, so
a stale socket from a killed container must be removed by the operator. The
socket is plaintext: TLS, abstract sockets and systemd socket activation are not
supported. The Kubernetes example's `readOnlyRootFilesystem` is compatible when
the socket directory is a writable volume mount.

[`compose.yaml`](../compose.yaml) adds a read-only root filesystem, dropped Linux
capabilities, no-new-privileges, a 256-PID limit, 1 CPU and 256 MiB memory limit.
These are example isolation/resource bounds, not a guaranteed capacity/SLO.
The server defaults remain 128 clients, 64 MiB **key/value payload** and a
30-second socket inactivity timeout. Payload is not RSS: keys, maps, allocator,
threads, expiry indexes and sockets can make actual memory much larger. Adjust
both application limits and runtime memory for the workload; the kernel can OOM-kill.
Default Unix plain TCP uses up to four Mio socket reactors within the captured
CPU budget; data connections migrate once to the local data owner. You do not
need a worker override to get started. Advanced modes and their actual resource
accounting are documented in [the runtime guide](hot-paths.md).

## What ships

The final stage is `scratch`: one stripped, statically linked musl-target binary
plus runtime license notices. No Linux distribution, shell, package manager,
compiler, redis-cli, benchmark executable, Copilot, credentials or build tree.
It runs as numeric UID/GID `65532:65532`, needs no writable directory or volume,
and includes a shell-free Docker health check. CI rejects images at or above
8 MiB uncompressed and rejects an ELF interpreter/shared-library requirement.
Actual per-architecture sizes and ELF checks are retained as workflow artifacts.
Small is not a vulnerability-free/security-reviewed claim.

The builder uses the repository-pinned Rust version in a digest-pinned multi-arch
Rust/Alpine image. Musl and standard-runtime internals are within the existing
safe-standard-library/runtime boundary, not project FFI or an added Cargo dependency.
Image-only thin LTO, one codegen unit and symbol stripping do not change ordinary
benchmark compilation settings. No panic/overflow-check weakening is applied.

`/rillcache --healthcheck 127.0.0.1:6379` sends only RESP2 PING, accepts PONG, is
quiet on success (exit 0), and returns nonzero for rejection, bad/truncated replies
or timeout. Socket waits share one one-second deadline; this is not a hard
real-time scheduling guarantee. It checks request service, not persistence or
replication, and does not probe the journal. An overloaded/full client limit can make it fail; leave probe headroom.
Changing the bind/port requires updating probe addresses and port mappings too.

For a password-protected server, override the probe command to use a read-only
mounted secret rather than putting the password in process arguments. Without
an explicit user name, AUTH uses the default user:

```sh
/rillcache --healthcheck 127.0.0.1:6379 --healthcheck-password-file /run/secrets/probe-password
```

For least privilege, provision an enabled named ACL user with a password and
only `-@all +ping` command permissions, then select it explicitly:

```sh
/rillcache --healthcheck 127.0.0.1:6379 --healthcheck-user probe --healthcheck-password-file /run/secrets/probe-password
```

Both options must follow the probe address, in either order, without duplicates.
`--healthcheck-user` requires the password-file option and accepts the server's
bounded ACL-name syntax (1..=128 printable ASCII bytes, excluding `|`). A disabled,
unknown or incorrectly authenticated user fails; a user denied PING also fails
after AUTH, so successful authentication alone is not treated as health. The probe reads at most
1027 file bytes and accepts 1..=1024 password bytes after stripping one trailing
LF or CRLF. It validates an exact AUTH `+OK` before sending PING; both exchanges
share the same one-second socket deadline. Success remains silent. A rejected
AUTH, denied PING, missing/empty/oversized file or malformed response fails
without printing the password or server error payload. File/argument errors exit
2; connection, authentication and response failures exit 1. Local file I/O and OS
scheduling are not subject to a hard real-time deadline. Restrict the mounted
file's permissions and keep it outside the image/build context. Without explicit
TLS options this probe uses plaintext TCP: use loopback inside the container, not
an untrusted network. The default image health check stays unauthenticated and
plaintext; deployments enabling AUTH or TLS must explicitly override it.

### Verified TLS probes

Use an explicit read-only PEM CA bundle to probe the TLS listener:

```sh
/rillcache --healthcheck 127.0.0.1:6380 --healthcheck-tls-ca-file /run/secrets/probe-ca.crt --healthcheck-server-name localhost --healthcheck-user probe --healthcheck-password-file /run/secrets/probe-password
```

All probe options follow the numeric IP:port address, in any order, without
duplicates. `--healthcheck-tls-ca-file` enables TLS 1.3 with the existing rustls
implementation; it does not use system roots, skip verification or fall back to
plaintext. The certificate chain must validate against the supplied roots and
match the probe IP, or the explicit DNS/IP identity in `--healthcheck-server-name`.
The name option requires TLS and changes only certificate verification/SNI, not
the numeric connection address; it performs no DNS lookup. The CA file is bounded
to 1 MiB and 128 certificates; missing, empty, invalid or oversized bundles fail
before connecting. TLS handshake and every underlying socket read/write share
the same one-second deadline with AUTH, PING and optional INFO. Authentication is
sent only after a successful handshake. Success is silent, while trust/name,
handshake and authentication failures exit nonzero. CA-file/argument errors exit
2. Local certificate parsing/file I/O and OS scheduling have no hard real-time
guarantee. For an mTLS listener (`--tls-client-ca-file`), pass a paired PEM
client certificate chain and private key alongside `--healthcheck-tls-ca-file`:

```sh
/rillcache --healthcheck 127.0.0.1:6380 \
  --healthcheck-tls-ca-file /run/secrets/probe-ca.crt \
  --healthcheck-server-name localhost \
  --healthcheck-tls-cert-file /run/secrets/probe-client.crt \
  --healthcheck-tls-key-file /run/secrets/probe-client.key
```

`--healthcheck-tls-cert-file` (at most 1 MiB and 16 PEM certificates) and
`--healthcheck-tls-key-file` (at most 64 KiB and exactly one PEM private key)
must be given together, require `--healthcheck-tls-ca-file`, and are rejected on
plaintext TCP and Unix-socket probes. Partial pairs, mismatched keys and
missing/invalid/oversized files fail before connecting with fixed, redacted
errors (exit 2). Server CA and name verification, the shared one-second
deadline and optional `--healthcheck-user`/`--healthcheck-password-file` AUTH
remain active; when the listener maps the client certificate fingerprint to an
enabled ACL user with `+ping`, separate AUTH is optional. See
[probing an mTLS listener](tls.md#probing-an-mtls-listener).
TLS adds transport verification, not evidence of journal durability or recovery.

### Require logical payload headroom

Append `--healthcheck-min-payload-headroom BYTES` to query `INFO memory` after
PING and require at least that many bytes of reported logical payload headroom.
Grant the probe user `+ping` and either `+info|memory` or `+info`. This shares the one-second
socket deadline and the 16 KiB RESP2 bulk limit used by the journal probe.
Missing, duplicate or invalid fields fail the check without echoing the reply.
This is a point-in-time key/value budget check, not a reservation or a measure
of RSS, cgroup capacity or future admission. Leave it off for liveness probes.

### Require reported journal health

Append `--healthcheck-require-aof` after the address to additionally query
`INFO persistence` and require exactly one of each of these fields:

- `loading:0`
- `aof_enabled:1`
- `aof_last_write_status:ok`
- `aof_last_bgrewrite_status:ok`

```sh
/rillcache --healthcheck 127.0.0.1:6379 --healthcheck-require-aof --healthcheck-user probe --healthcheck-password-file /run/secrets/probe-password
```

Grant the probe user `+ping` and either `+info|persistence` or `+info`. A probe
using both checks can use `+ping +info|persistence +info|memory` without granting
all INFO sections. Ordinary PING-only probes need no new permission. AUTH, PING
and INFO share the same socket deadline. The INFO reply
must be a RESP2 bulk no larger than 16 KiB with a header no larger than 32 bytes.
Disabled persistence, reported errors, missing/duplicate required fields, denied
INFO, malformed/truncated/oversized replies and timeouts fail the probe without
reflecting server payloads. The probe distinguishes recognized loading, disabled
AOF, last-write failure and last-rewrite failure with fixed messages. If both
write and rewrite failed, it reports the write failure first. Other INFO fields
are permitted. A rewrite in
progress is not itself a failure, but a reported failed last rewrite makes this
conservative probe unhealthy even if the live journal can still accept writes. This is a conservative
**reported-status** check only: by itself it performs no write or fsync, cannot discover an
unreported disk fault, and does not prove recovery, backup validity or an RPO/RTO.

To opt in to a separate one-byte write test in the configured journal directory,
append `--healthcheck-aof-write-probe DIR` as well as `--healthcheck-require-aof`:

```sh
/rillcache --healthcheck 127.0.0.1:6379 --healthcheck-require-aof --healthcheck-aof-write-probe /data
```

After authenticated PING and healthy INFO, the probe exclusively creates a
process-unique temporary file in `DIR`, writes one byte, calls `sync_all`, and
removes the file. The command fails if creation, write, sync or removal fails;
its cleanup guard retries removal on an error path. This tests a small temporary
write at that moment, not appending to the live journal, free capacity, future
writability, directory-entry durability or replay/recovery. It may affect storage
accounting/monitoring. Local filesystem operations are outside the one-second
socket deadline and can block on a stalled filesystem. The option requires
`--healthcheck-require-aof`; it is not enabled by the default container probe.
Opt in only where this small filesystem side effect is acceptable.

The default container probe does not require a journal; opt in explicitly only
for deployments that expect persistence.

### Require a connected read-only replica

Append `--healthcheck-require-replica` to query `INFO replication` after PING and
require exactly one `role:slave`, `master_sync_in_progress:0` and
`master_link_status:up`; malformed, duplicate or ACL-denied status fails closed
with a fixed diagnostic that does not echo peer text or credentials.

```sh
/rillcache --healthcheck 127.0.0.1:6379 --healthcheck-require-replica \
  --healthcheck-user probe --healthcheck-password-file /run/secrets/probe-password
```

Grant the probe user `+ping +info|replication` (or `+info`); if
`--healthcheck-require-aof` is also set, it needs `+info|persistence` (or
`+info`). A standalone or disconnected replica still passes the default PING
probe, so only a replica-only read pool should enable this check. `up` does not
guarantee zero lag or read-your-writes, and the probe is not a restart trigger;
see [replica readiness](replication.md#replica-readiness-probe).

## Kubernetes

```sh
kubectl apply -f deploy/kubernetes.yaml
kubectl rollout status deployment/rillcache
kubectl port-forward service/rillcache 6379:6379
```

[`deploy/kubernetes.yaml`](../deploy/kubernetes.yaml) supplies one restricted
non-root/read-only Pod, startup and PING readiness probes, resource bounds, no
service-account token, a private ClusterIP Service and an ingress NetworkPolicy.
Client Pods **in the same namespace** must have `rillcache-client: "true"` to be
allowed through that policy. NetworkPolicy enforcement requires a capable CNI;
without it, other cluster workloads may reach a service that is unauthenticated
unless you configure a password.
There is intentionally no PING liveness restart that could erase the cache merely
because its client slots are full. Kubernetes still restarts an exited process.

For a password-protected standalone instance, use the opt-in Kustomize overlay
instead of applying the plain manifest. In the target namespace, create the
Secret from an existing protected file containing the password:

```sh
kubectl create secret generic rillcache-auth --from-file=requirepass=/secure/path/to/password
kubectl kustomize deploy
kubectl apply -k deploy
kubectl rollout status deployment/rillcache
```

The overlay mounts the Secret read-only and configures both startup and readiness
probes to authenticate using the same file as the server. The Secret volume uses
mode `0440` and Pod `fsGroup: 65532` so the non-root process can read it. Do not
combine this mount with `--secure-secret-files`, which requires
owner-only permissions. No password value is stored in the manifests or passed
as a server or probe argument. The single-file `subPath` mount does not receive
live Secret updates, so the running server and its probes keep using the same
credential. After replacing the Secret, run `kubectl rollout restart
deployment/rillcache` and wait for the rollout before switching clients to the
new password. This is a restart, not online rotation. For a custom multi-user
ACL deployment, configure the server ACL file and authenticate both probes with
an allowed probe user; the password overlay is not an ACL deployment.

This does not add
cross-process/distributed rate limiting, collector sender authentication/TLS/
federation or durable backup guarantees. The optional process-local auth-failure
budget is not shared across replicas. TLS requires explicit certificate
configuration.

Use one instance and `Recreate`: independent processes do not share data unless
they are explicitly linked with `REPLICAOF`, and a Service over several unlinked
instances would randomly route keys to unrelated caches. With
`--appendonly yes --dir /data`, an operator-supplied PersistentVolume can preserve
the journal across container restarts, but the example manifest intentionally has
no PVC, backup job, replication link or automatic failover. Prefer a
digest-pinned image for repeatable deployments:
use the `ghcr.io/macel94/rillcache@sha256:...` reference printed by the workflow
in place of `:latest`. `latest` is a convenience main-build tag, not a stable release.

**Termination:** the standalone binary handles SIGINT/SIGTERM on Unix and
Ctrl-C on Windows. It stops admission, joins the server/client workers, then
forces a journal flush. The shutdown deadline is 25 seconds; a second termination
signal or an exceeded deadline is logged as forced termination and exits with
status 1. Set the supervisor grace period to at least 30 seconds; the Kubernetes
example does so. Docker's `--init` / Compose `init: true` forwards SIGTERM to the
application as a normal child. Use Docker `--stop-timeout 30` or Compose
`stop_grace_period: 30s` so the supervisor does not kill it before its 25-second
deadline. This is not a full client drain: replies for commands already dispatched are
written before their read-side-closed connections finish, but idle/incomplete
clients, subscriptions, blocked commands and replies that exceed a bounded
transport write timeout or the shutdown deadline may be abandoned. Server lanes
allow one second total for reply draining, then close remaining sockets; Tokio
individual writes are also capped at the smaller of one second and the configured
idle timeout. With `--appendfsync always`, acknowledged records are already
synced; with `everysec` or `no`, a successful signal shutdown flushes the journal
before exit, but forced termination may lose the unsynced tail. The
signal/shutdown path is still partial and does not close the full durability or
graceful-drain production gates.

## Publication and verification

[Container image](../.github/workflows/container.yml) runs on main pushes, version
tags, PRs and manual dispatch. It first runs `make ci`, then builds and tests native
`linux/amd64` and `linux/arm64` images. Both architectures must pass all per-client,
one-worker and four-worker TCP/conformance checks before a separate job can push
those **exact tested archives**, without rebuilding. PRs cannot publish. Only the
trusted publisher has `packages: write`, using the short-lived `GITHUB_TOKEN`;
no repository secret or personal token is required. Actions and the builder image
are pinned. Registry permissions do not grant source-repository write access.

The first protected publication that exercised this path end-to-end, including
both anonymous attestation checks and alias promotion, is recorded in
[the container publication evidence](acceptance/container-publication-e8672bb8.md).

Tags: `sha-<full source SHA>` plus architecture-specific source tags; `latest`
only for the current main head; `v<version>` only when the tag matches Cargo's
real package version. Reruns cannot promote an old source to `latest`. Mutable
aliases are promoted only after a fresh read-only job verifies the signed
attestations and anonymously pulls/runs the image; each alias must resolve to the
tested index digest. The final manifest
must contain exactly amd64 and arm64. A digest—not a mutable tag—is the
content-immutable deployment identity. OCI labels link the real source revision.
The trusted publisher creates SLSA build provenance for the exact multi-platform
index and SPDX 2.3 SBOM attestations for each exact tested platform manifest.
A fresh read-only job anonymously pulls the image and verifies the provenance,
SBOM predicate types, repository and signer workflow from OCI registry bundles.
The SBOM is an inventory of the tested image; it is not a vulnerability scan,
license approval or independent security review. See the
[security reporting policy](../SECURITY.md).

### Check the published index against release evidence

Save the exact registry response body for the digest-pinned index as
`index.json`. Do not pretty-print or reserialize it. Obtain the expected index
and per-platform manifest digests independently from trusted release evidence,
not from the downloaded index itself. Then run this read-only check:

```sh
python3 scripts/verify_container_index.py index.json \
  --digest "$index_digest" --amd64 "$amd64_digest" --arm64 "$arm64_digest"
```

The checker hashes the raw bytes and requires exactly one `linux/amd64` and
one `linux/arm64` image manifest descriptor with the expected digests. It
accepts OCI indexes and Docker v2 manifest lists up to 256 KiB. A match does
not authenticate the expected digests, fetch or validate the child manifests
or layers, or establish native platform support. Verify the release's signed
provenance and platform SBOM attestations separately using the exact digest and
child digests printed in the container workflow summary:

```sh
image='ghcr.io/macel94/rillcache'
index_digest='sha256:...'
amd64_digest='sha256:...'
arm64_digest='sha256:...'
signer='macel94/rillcache/.github/workflows/container.yml'

gh attestation verify "oci://$image@$index_digest" \
  --bundle-from-oci --repo macel94/rillcache --signer-workflow "$signer"
for digest in "$amd64_digest" "$arm64_digest"; do
  gh attestation verify "oci://$image@$digest" \
    --bundle-from-oci --repo macel94/rillcache --signer-workflow "$signer" \
    --predicate-type https://spdx.dev/Document/v2.3
done
```

Use an empty Docker credential configuration when verifying a public image to
avoid silently relying on publisher credentials. The workflow's read-only
consumer job does this after its anonymous pull and sets `GH_TOKEN` from the
workflow token only so `gh` can load the trusted root and repository metadata;
that token is not used as a registry credential. Retain the exact index bytes,
result and attestations alongside the separate native-platform evidence.

### One-time GitHub public visibility

GitHub creates new GHCR packages **private**, even for public source repositories.
Linking a repository inherits access permissions, **not package visibility**.
After the first publish, the package owner must open
[package settings](https://github.com/users/macel94/packages/container/rillcache/settings),
choose **Change visibility → Public**, and confirm. GitHub documents this as a
package-settings action; its documented REST/GraphQL APIs do not expose a
visibility-changing mutation. No broad PAT workaround or stored credential is used.

Separate fresh-runner jobs attempt an anonymous pull of the exact published digest
and re-run its live checks on both native architectures. They fail visibly if the
package is private and explain the action above. Re-run failed jobs after changing
visibility. A successful authenticated push alone is **not** proof anyone can pull.

## Build and test locally

Docker (or compatible optional tooling) and network access for the builder are
needed only for this explicit path, not `make ci` or Cargo's dependency graph:

```sh
make container
make container-smoke
# With an existing Podman build:
make container-smoke CONTAINER_ENGINE=podman CONTAINER_IMAGE=rillcache:local
```

`docker build -t rillcache:local .` also works. The build-context allowlist excludes
`.git`, `.env`, host targets and benchmark evidence. Dirty local builds are labelled
by the Make target with a `-dirty` source suffix. Smoke tests use the real image
entrypoint, published loopback host ports, read-only/capability/resource restrictions,
all three worker modes, exact replies and the supported command corpus. Container
measurements are correctness smoke, not the native performance dashboard.

References: [scratch](https://docs.docker.com/build/building/base-images/),
[GHCR](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry),
[GitHub artifact attestations](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations/using-artifact-attestations-to-establish-provenance-for-builds),
[`gh attestation verify`](https://cli.github.com/manual/gh_attestation_verify),
[package visibility](https://docs.github.com/en/packages/learn-github-packages/configuring-a-packages-access-control-and-visibility),
[Kubernetes probes](https://kubernetes.io/docs/concepts/configuration/liveness-readiness-startup-probes/).

## Single-node deployment path and runbook

The declared profile is a **single process on a single host**. These are the
reviewed artifacts for that path; none of them implies high availability:

| Artifact | Purpose |
| --- | --- |
| [`deploy/systemd/rillcache.service`](../deploy/systemd/rillcache.service) | hardened systemd unit (single `ExecStart`, `Restart=on-failure`, `TimeoutStopSec` above the configured shutdown deadline, `ProtectSystem=strict` with only the data directory writable) |
| [`compose.yaml`](../compose.yaml) | restricted container example, loopback-published, read-only root, dropped capabilities |
| [`deploy/kubernetes.yaml`](../deploy/kubernetes.yaml) | single-replica example; it is not a production HA topology |

There is **no standby, no automatic promotion and no HA topology** in these
examples (the A2/A3 decisions); a second instance must never share `--dir`, and the
journal's ownership lock is the only single-writer guard. A manual, single-primary
replication link between two Rillcache processes is supported and documented in
[replication](replication.md); it is not configured by the example manifests and
is not a standby. **No persistence guarantee is
implied by these examples**: the private journal is best-effort and the recovery
path is a verified restore, not a live failover.

Operator runbook (the same sequence the drills exercise):

1. **Deploy** — install the unit and an owner-only
   `/etc/rillcache/users.acl` (mode `0600`, owner `rillcache`) containing an
   enabled least-privilege probe user, and write the same secret to the
   owner-only `/etc/rillcache/probe-password` (mode `0400`, owner `rillcache`);
   create `/var/lib/rillcache` owned by `rillcache` with mode `0700`, and
   create an isolated restore/staging directory owned by `rillcache` with mode
   `0700`. If the deployment uses an optional `--config` startup file, install
   it owner-only (mode `0600`) as well; the shipped unit uses explicit flags.
   Before starting, run the read-only provisioning preflight (it rejects group/
   other permissions and a staging directory aliased to live data):

   ```sh
   python3 scripts/check_owner_only_paths.py \
     --config /etc/rillcache/rillcache.conf \
     --data-dir /var/lib/rillcache \
     --staging /var/lib/rillcache-restore
   ```

   Then `systemctl enable --now rillcache`.

   Minimal ACL line for the probe (replace the placeholder; keep the ACL file
   and password file owner-only):

   ```text
   user probe on >PROBE_PASSWORD -@all +ping +info|persistence
   ```

   Do not use a `nopass` or all-command user for the probe. The ACL file contains
   the secret, so it is as sensitive as the password file.
2. **Verify** — run the authenticated probe, then confirm
   `aof_last_write_status:ok` in `INFO persistence`:

   ```sh
   rillcache --healthcheck 127.0.0.1:6379 --healthcheck-require-aof \
     --healthcheck-aof-write-probe /var/lib/rillcache \
     --healthcheck-user probe \
     --healthcheck-password-file /etc/rillcache/probe-password
   ```

   `--healthcheck-require-aof` needs `+info|persistence` (or `+info`); the
   `--healthcheck-aof-write-probe` temp-file test needs local filesystem
   read/write/execute permission on `/var/lib/rillcache`, not another ACL
   command. Run the probe as `rillcache` or grant that directory permission
   explicitly. A successful probe is silent (exit 0) and must not be confused
   with an unauthenticated PING test, which fails on an ACL-enabled instance.
3. **Restart** — `systemctl restart rillcache`; SIGTERM lets workers join and the
   journal flush, and the unit's `TimeoutStopSec` exceeds
   `--shutdown-deadline-ms`. Confirm the same key count after restart.
4. **Back up** — stop the service, run the offline archive procedure
   (`rillcache-backup create`/`verify`) and keep the archive and its rollback
   anchor outside the host's failure domain.
5. **Recover** — restore the newest verified archive into an isolated directory,
   validate data, absolute TTLs and accounting with
   [`scripts/restore_drill.py`](../scripts/restore_drill.py) before pointing the
   unit's `--dir` at it, then start and verify.
6. **Roll back** — install the previous binary and the prepared journal (or the
   preserved archive); never point an older binary at the only copy of a newer
   journal. `scripts/upgrade_drill.py` records this pair's compatibility.

