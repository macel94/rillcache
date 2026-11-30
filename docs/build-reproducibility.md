# Build reproducibility

**Status: verified for the release binary from `main`. Container image digests are
not claimed reproducible.**

A release binary is reproducible when two independent trees of the same commit,
materialised at different filesystem paths, build to a byte-identical file. The
capability is checked by `scripts/reproducible_build.py`, not asserted.

## Why paths matter, and what is pinned

Rust embeds the build directory in debug metadata and panic locations, so a naive
rebuild at a second path differs. The script builds both trees with the prefixes
remapped to fixed roots:

```
RUSTFLAGS=--remap-path-prefix=<tree>=/build --remap-path-prefix=<cargo-home>=/cargo
CARGO_INCREMENTAL=0
```

It also drops operator-supplied `RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`,
`RUSTC_WRAPPER`, `CARGO_INCREMENTAL`, `CARGO_TARGET_DIR` and `SOURCE_DATE_EPOCH`
from the environment, because any of them can inject a difference between the two
builds that has nothing to do with the source. Each build gets its own
`CARGO_TARGET_DIR`.

The rest of the input set is already pinned in the repository:

| Input | Pin |
| --- | --- |
| Toolchain | `rust-toolchain.toml`, channel `1.100.0` |
| Crates | vendored under `vendor/`, `--locked --offline` |
| Source | `git archive <ref>`, so no untracked file can leak into a tree |

## Measured evidence

Two trees materialised from commit `3980dac1` with `git archive`, built in
`/root/worktrees/repro-a` and `/root/worktrees/repro-b`:

| Configuration | amd64 `rillcache` sha256 |
| --- | --- |
| no remapping | `cad1b1ec13e16b6abe46…` and `fb6d113fb14e91cf2a79…` (differ) |
| with the remap above | `c235d51c3761c92af9d6e052107b5a6ab6517db7d54459ecb5118dc254b0190d` in both |

So the only observed difference is path-derived metadata, and it is fully
removed by the documented flags.

## Commands

```bash
# Prove that two clean builds of the current commit are identical (~8 minutes).
python3 scripts/reproducible_build.py --self-check

# Record the digest produced by a clean rebuild.
python3 scripts/reproducible_build.py --record reproducible-build.json

# Rebuild and require it to match a recorded digest (fails closed on drift).
python3 scripts/reproducible_build.py --verify-record reproducible-build.json

# Require a specific published digest.
python3 scripts/reproducible_build.py --expect c235d51c…
```

`--json` prints a machine-readable summary. The script exits non-zero on any
mismatch, on a build failure, and when a record names a different commit than the
tree being built.

## Release integration

`scripts/cut-release.sh --publish` runs `--self-check` as a gate before the tag is
created, so a release cannot be published from a tree whose binary does not
reproduce. The gate is deliberately inside the publish branch: validating a
release candidate stays fast, publishing pays the eight minutes.

## Limits — what this does **not** claim

- **Container image digests are not reproducible.** The image build has its own
  timestamps, layer ordering and base-image drift; the published multi-arch
  digests in `docs/acceptance/package-visibility.md` verify identity and
  provenance (SLSA/SPDX attestations), not rebuildability.
- **Cross-host identity is not claimed.** Both builds in the evidence above ran
  with the same toolchain, target triple and vendored crates on one host. A
  different `rustc`, target or vendor set is a different input set, by design.
- **The digest is not content-addressed against a signature.** Signing and
  attestation are separate gates (`V5`, `V7`).
- **Nothing here shortens the durability or performance contracts.** A
  reproducible binary is a supply-chain property, not evidence of correctness.

## Regression coverage

`scripts/test_reproducible_build.py` pins the remap policy, the environment
scrubbing, the record schema, digest validation, mismatch failures and the
documentation/release wiring. `tests/documentation.rs` runs those tests, so a
change that silently weakens the comparison fails CI rather than a release.
