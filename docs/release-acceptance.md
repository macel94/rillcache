# Production acceptance sign-offs

This is the V3 artifact: a machine-checked registry of who accepted which
production claim, for which candidate, on what evidence. A merged pull request is
not a sign-off; a comment on an issue is not a sign-off. A row in
`docs/acceptance/signoffs.tsv` whose evidence link resolves and whose candidate
matches is a sign-off.

## Required scopes

Every release candidate needs a signed acceptance row for each scope below before
`scripts/cut-release.sh` may publish a stable tag:

| Scope | What is being accepted | Who may sign |
| --- | --- | --- |
| `profile` | the published compatibility profile and its exclusions | maintainer or independent reviewer |
| `security` | the threat model, review scope, findings closure and retest evidence | maintainer or independent reviewer |
| `performance` | benchmark evidence, its scope and the stated SLOs | maintainer or independent reviewer |
| `recovery` | backup, restore, restart and failure-drill evidence | maintainer or independent reviewer |
| `release` | the release notes, migration/rollback position and support window | release owner |

The sole maintainer may review the security evidence and accept the residual risk
as `maintainer`. Maintainer acceptance is not independent review. Record the
candidate, controls and results reviewed, any limits, and the findings and
retest evidence. Independent review is welcome, not a publication prerequisite;
only someone independent of the project may use `independent`. State in the
release notes which route was used and whether any independent review occurred.
Automated output, CI and PR approvals are supporting evidence, not human sign-off.

## Registry format

`docs/acceptance/signoffs.tsv` is tab-separated with a header row:

```
candidate	scope	reviewer	reviewer_kind	evidence	review_scope	findings	signed_at	state
```

- `candidate` — full 40-character commit SHA the acceptance applies to.
- `scope` — one of the scopes above.
- `reviewer` — the named person who accepted it.
- `reviewer_kind` — `maintainer` or `independent`.
- `evidence` — repository path or URL that contains the evidence accepted.
- `signed_at` — ISO-8601 date (`YYYY-MM-DD`).
- `review_scope` — the reviewer's own statement of what was reviewed at this
  candidate (required for a `signed` row; `-` is not accepted).
- `findings` — comma-separated finding ids from the findings log, or `-`. A
  signed row may not reference a still-open finding.
- `state` — `signed`, `unassigned` or `withheld`.

## Findings log

`docs/acceptance/findings.tsv` records each review finding with the scope, a
summary, severity (`low`/`medium`/`high`/`critical`), disposition, retest
evidence and status (`open`/`closed`). A `closed` finding must name both a
disposition and retest evidence that resolves in the repository. Signed rows
reference closed findings by id. Open security findings block security
acceptance even if the signer omits their IDs from the acceptance row.

The findings log is the place where the human reviewer records what the
review found and how each item was retested; it is the machine-checked link
between "the review happened" and "the accepted evidence is the retested
evidence".

An `unassigned` or `withheld` row is a legitimate registry entry: it records that
the scope is not accepted yet and keeps the gap visible. It never counts as
acceptance.

## Rules the checker enforces

`scripts/check_acceptance.py` fails when:

1. the header or a row is malformed, or a scope is missing entirely;
2. a `signed` row names no reviewer, no evidence, or a non-ISO date;
3. a `signed` row uses a candidate that is not a full 40-character SHA;
4. a signed row uses a reviewer kind that is not allowed for the scope;
5. a `signed` row's evidence path does not exist in the repository;
6. a scope required by the release is `unassigned`/`withheld` and
   `--require-all` is passed (this is what a release gate uses);
7. a `signed` row has no `review_scope` statement;
8. a `signed` row references a finding that is not in the findings log or is
   still `open`, or the security scope is signed with any open security finding;
9. the findings log is malformed, has a duplicate id, or closes a finding
   without a disposition and resolvable retest evidence.

`scripts/check_acceptance.py --outstanding` prints one line per scope whose
acceptance is still missing - the scope, its state and the exact reviewer kind
that may sign it - and exits 0. That report lists missing decisions; it does
not claim acceptance.

`scripts/check_acceptance.py --request` turns that report into a sign-off packet:
for each unsigned scope it prints the candidate (with a note to replace a
historical SHA with the exact release candidate), the required reviewer kind, the
evidence path the scope points at, the referenced findings and their status, and a
ready-to-edit TSV row whose placeholders are exactly the fields only a human can
supply (reviewer, kind, review-scope statement, date). It is read-only and still
rejects a signed row that skips evidence, a review scope or closed findings.

Run it directly, or through `make acceptance-check` when a release is prepared.
For stable publication, the release cutter checks the supplied sign-off sidecar
with `--candidate <full SHA>` and the committed findings log. That mode requires
one accepted row per scope for the exact SHA and rejects duplicate rows; older
records are history, not acceptance for a new candidate.

## Current state

The registry records the acceptance that exists today and the acceptance that does
not. `security` is `unassigned` until a named maintainer or independent reviewer
records their own scoped decision with evidence. No policy change, CI result,
merge approval or general maintainer authorization signs for a candidate.

## Evidence

- `docs/acceptance/signoffs.tsv` — the registry.
- `scripts/check_acceptance.py` + `scripts/test_check_acceptance.py` — the checker
  and its negative controls.
- `tests/documentation.rs` — runs the checker and verifies the policy discloses
  both human review routes.

## Current outstanding signatures

At candidate `b27da344`, the artifact set above is complete and the registry
records the honest state:

```
security	unassigned	needs maintainer or independent reviewer signature
performance	unassigned	needs maintainer or independent reviewer signature
recovery	unassigned	needs maintainer or independent reviewer signature
```

The stored profile and release rows only apply to the historical candidate. A
stable release still needs all five scoped decisions for the frozen candidate.
