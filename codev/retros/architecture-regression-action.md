# Retro — Architecture regression GitHub Action (#71)

Issue: https://github.com/dpkimball/codeintel/issues/71  
Spec: `codev/specs/architecture-regression-action.md`  
Plan: `codev/plans/architecture-regression-action.md`  
Review: `codev/reviews/architecture-regression-action-review.md`  
Branch: `feature/architecture-regression-action`  
dpk-ci branch: `feature/architecture-regression-action`  
PR: pending  
Issue state: **open**

Independent Evaluate verdict: E PASS with one open item at CodeIntel `8767b71` / dpk-ci `2dfa381`, recorded by Claude (Sonnet 4.6) at `b0764c9`. This Retro is the developer write-up. It is submitted for independent review. It is not a self-approval.

## Traceability

| Artifact | Link |
|----------|------|
| Issue | #71 |
| Spec | S round 2 PASS at `83bb49d` |
| Plan | P round 1 PASS at `1957c53` |
| Implementation | I-1 through I-4 PASS; I-4 round 2 at `ca70f55` / review `fa89648` |
| Pin advance | CodeIntel `993cf52`; dpk-ci `2dfa381` → analyzer `ca70f55` |
| Deploy | D PASS: `make b` at `993cf52` — lint/test/build success; image skipped (`environment`); deploy skipped (`project_default`) |
| Evaluate | E PASS with open hosted-run item at `8767b71`; review `b0764c9` |
| Retro | this file; awaiting independent review |
| PR | not opened |

## Lessons

- Stable finding identities must keep confidence, logical operation, route, and producer/consumer ids. Line and SHA stay out of the key so a line-only move stays existing and a second distinct handoff stays new.
- `Architecture::cycles` and runtime queries read the live graph with no revision parameter. Capture the first snapshot before indexing the second SHA, in one store, with pinned peers.
- Incremental crate indexing must tombstone removed `DEPENDS_ON` edges. Otherwise a resolved cycle stays classified as existing.
- Live coverage and baseline warnings are separate axes. `missing_baseline` must not block the first complete default-branch run from creating the first baseline.
- Promotion needs the event SHA **and** a fresh `git ls-remote` default-branch tip. A local ref, `--fresh-tip`, a PR run, or an explicit SHA override cannot authorize promotion.
- Enforce and promotion must not use PR-controlled analyzer code. Provenance is an explicit Action input, recorded in JSON. Untrusted enforce fails after the report is uploaded.
- PR comparison follows the checked-out HEAD: PR head when that is what the job checked out, merge SHA when HEAD is `GITHUB_SHA`.
- Fork PRs must skip before `product-ci`. Callers must not choose `analyzer_ref`. Baseline caches restore by the fresh default-branch tip and save only successful promotions.
- The dpk-ci analyzer pin is a hard-coded SHA. After I-4 PASS it had to advance from `3892f16` to `ca70f55` before Deploy.
- CI bindb stays pinned at `40730ea18571f2e1ba8cc9e9c7be635a33351a37` (0.1.2). Local workspace bindb 0.1.4 is not the CI contract. Restore `Cargo.lock` if cargo rewrites it.
- Hosted artifact download cannot be demonstrated until GitHub registers the workflow, which requires a PR or a merge to master. That remains a pre-merge item, not an implementation defect.

## What to improve next time

- Keep one checked-in analyzer pin file in dpk-ci so the workflow and the CodeIntel test assertion cannot drift.
- Require a hosted pilot or sample `workflow_dispatch` URL in Evaluate once a PR is authorized, rather than carrying artifact download as a pre-merge note.
- Fail CI if `make b` rewrites `Cargo.lock` against the committed bindb pin.

## Operator prerequisites

- Build the analyzer against sibling bindb matching `Cargo.lock` (0.1.2 / pin `40730ea1`).
- Report-only is the default. Enforce requires a trusted analyzer provenance.
- Trusted baseline promotion happens only after successful default-branch analysis of the fresh tip.
- Public CodeIntel pilot stays on `ubuntu-latest`. dpk-ci reusable jobs stay on `product-ci` and skip fork pull requests.

## Outstanding

- Issue #71 remains open. Acceptance checkboxes stay unchecked until the filed AC are met with evidence.
- Hosted sample/pilot run and downloadable `architecture-regression-report` artifact are still undemonstrated.
- PR remains pending until Darin authorizes it.
- No merge and no production release.
- Independent Retro review is still required. Silence is not PASS.
