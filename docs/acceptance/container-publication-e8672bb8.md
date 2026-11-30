# First protected container publication — e8672bb8

**Result: pass for the distribution path. No production acceptance is claimed.**

This is the L3 evidence for the first protected post-merge run that published the
tested multi-platform image, anonymously verified both platform SBOM
attestations and index provenance, and promoted an alias only after that
verification.

## Candidate and run

| Field | Value |
| --- | --- |
| Candidate | `e8672bb8e14fcd4abc0cbab9b0edd0c58dc48fd3` (`main`, merge of #722) |
| Workflow | [Container image / run 46203092150](https://github.com/macel94/rillcache/actions/runs/46203092150) |
| Result | `verify`, both native builds, `publish`, both `public-pull` jobs and `promote` succeeded |
| Registry | `ghcr.io/macel94/rillcache` |
| Index digest | `sha256:500b4a65f986661417294c061eefa0e9297e1e36bdf0fb600b94d2bc0e35d7f0` |
| linux/amd64 child | `sha256:60ebbcb0594290a70e31b499be8ff417b5e4c9540ca372bf4b278b8ddcbcb6c4` |
| linux/arm64 child | `sha256:f22d0d0d63ddc211833058e09dfbea3af012b7d71db8a6a3bf5840610153b8e8` |

`e8672bb8` is the first `main` commit containing the publisher repair from #722
(the read-only verifier now receives `GH_TOKEN` for trusted-root/API access while
its `DOCKER_CONFIG` stays empty). The earlier `v0.1.0` tag predates that repair;
the next tagged release uses the same now-verified publication path.

## What the protected run verified

The [publish job](https://github.com/macel94/rillcache/actions/runs/46203092150/job/141162388185)
created the two-platform index from the exact tested child digests and signed:

- SLSA build provenance for the index;
- SPDX 2.3 SBOM attestations for the amd64 and arm64 children.

The read-only consumers then independently verified the registry bundles:

- [public-pull amd64](https://github.com/macel94/rillcache/actions/runs/46203092150/job/141162557367)
  and [public-pull arm64](https://github.com/macel94/rillcache/actions/runs/46203092150/job/141162557379)
  both pulled the exact index with an empty Docker credential configuration,
  verified index provenance with `--source-digest e8672bb8…`, verified both SPDX
  SBOM predicate types, and ran the image smoke test without publishing
  credentials.
- The [promote job](https://github.com/macel94/rillcache/actions/runs/46203092150/job/141163148966)
  created `latest` only after both consumers succeeded and asserted that the alias
  resolved to `sha256:500b4a65…`, not a mutable or rebuilt image.

Reproduce the consumer checks from a clean environment:

```sh
config=$(mktemp -d); trap 'rm -rf "$config"' EXIT
export DOCKER_CONFIG="$config" GH_TOKEN=<token with repo metadata read>
signer=macel94/rillcache/.github/workflows/container.yml
image=ghcr.io/macel94/rillcache
index=sha256:500b4a65f986661417294c061eefa0e9297e1e36bdf0fb600b94d2bc0e35d7f0
amd64=sha256:60ebbcb0594290a70e31b499be8ff417b5e4c9540ca372bf4b278b8ddcbcb6c4
arm64=sha256:f22d0d0d63ddc211833058e09dfbea3af012b7d71db8a6a3bf5840610153b8e8

gh attestation verify "oci://$image@$index" --bundle-from-oci \
  --repo macel94/rillcache --signer-workflow "$signer" \
  --source-digest e8672bb8e14fcd4abc0cbab9b0edd0c58dc48fd3 \
  --deny-self-hosted-runners
for digest in "$amd64" "$arm64"; do
  gh attestation verify "oci://$image@$digest" --bundle-from-oci \
    --repo macel94/rillcache --signer-workflow "$signer" \
    --predicate-type https://spdx.dev/Document/v2.3 \
    --deny-self-hosted-runners
done
```

## Vulnerability response and remaining disposition

- [`SECURITY.md`](../../SECURITY.md) documents private reporting, triage,
  coordinated disclosure and the best-effort response targets; GitHub private
  vulnerability reporting is enabled.
- The SPDX attestations are artifact inventory, **not** a vulnerability scan,
  license approval or independent security review.
- No independent security sign-off is claimed here; that remains open under
  `S1`/`V3`. The scan/license disposition is therefore recorded as
  inventory-only, with license and security review tracked by their own
  checklist items.

This closes the distribution-path evidence, not a production-readiness claim. A
future tagged release still needs its own exact-candidate run and the release
owner's decisions.
