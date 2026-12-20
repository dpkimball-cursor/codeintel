---
title: Plan — Architecture regression GitHub Action
description: Implementation plan for the CodeIntel architecture regression Action (#71).
spec: ../specs/architecture-regression-action.md
github_issue: https://github.com/dpkimball/codeintel/issues/71
branch: feature/architecture-regression-action
pr: pending
created: 2026-12-20
category: plans
---

# Plan — Architecture regression GitHub Action (#71)

**Developer:** Grok  
**Reviewer:** ChatGPT (Codex)  
**Spec:** `codev/specs/architecture-regression-action.md` (S round 2 PASS at `83bb49d`)  
**PR:** pending  

Implement the comparison engine in `codeintel`. Add the shared caller in `dpk-ci` on its own feature branch after checking open PRs. No bindb engine changes. No live cluster reads. No PR until Darin authorizes. Do not merge.

## SPIDER status

| Phase | Status | Evidence |
|-------|--------|----------|
| S — Specify | PASS | review `0cc524d` |
| P — Plan | PASS | P round 1 PASS at `1957c53` / review `e14a649` |
| I — Implement | PASS | I-4 r2 PASS at `ca70f55` / review `fa89648` |
| D — Deploy | PASS | `make b` success at `993cf52`: lint/test/build; image and deploy skipped |
| E — Evaluate | PASS (open item) | Independent E PASS at `8767b71` / review `b0764c9`; hosted run still undemonstrated |
| R — Retro | submitted | `codev/retros/architecture-regression-action.md`; awaiting independent review |
| PR | pending | |

## Approach

Keep doctrine, drift, runtime discovery, and #64 federation comments unchanged. Add a regression report that:

1. Indexes two detached Git SHAs (and optional peers at recorded SHAs) into one ephemeral store.
2. Collects findings, assigns stable identities, classifies new / existing / resolved.
3. Writes summary + JSON, then applies report vs enforce exit policy.
4. Promotes an immutable per-SHA baseline only from a trusted default-branch workflow after a fresh tip lookup.

Graph comparison after index opens zero source files. Indexing still reads Git blobs.

New CLI (name finalized in I-1, meaning fixed):

```text
codeintel regression --store STORE --repo PATH --name NAME \
  --from SHA --to SHA [--peer name=path] [--profile auto|binder] \
  --mode report|enforce --out report.json
```

The Action and workflows call this CLI. They do not reimplement identity or promotion policy in shell.

## Event SHA vs fresh default-branch tip

These are different values. The plan must not collapse them.

| Value | Source | Role |
|-------|--------|------|
| **Event SHA** | `github.sha` on the `push` that started the run | Immutable identity of the revision this job analyzed (`to_sha` on default-branch runs) |
| **Fresh tip** | `git ls-remote origin refs/heads/<default>` or GitHub refs API **at promotion time** | Current default-branch head after the job may have been delayed |

Promotion requires event SHA == analyzed `to_sha` == fresh tip. A late retry still carries the old event SHA; the fresh lookup is what rejects it. Live comparison and report upload still run when promotion is rejected.

## Trusted workflow source

Baseline selection reads promotion objects produced by the **trusted default-branch workflow** of this check (the workflow file as it exists on the default branch). It does not select:

- pull-request caches or PR-scoped artifacts
- objects written by a workflow file that exists only on the PR
- objects whose analyzer provenance is `untrusted_pr`

Each promotion object is immutable and named by repo + default branch + `to_sha` + analyzer version. Selection picks the object whose `to_sha` equals the fresh tip.

## Trusted analyzer

| Mode | Analyzer source | Provenance |
|------|-----------------|------------|
| `report` pilot | workflow pin / checked-out tree | `untrusted_pr` if the tree is the PR |
| `enforce` and any promotion | default-branch CodeIntel revision or pinned release SHA, built with the same bindb pin as `ci.yml` (`40730ea18571f2e1ba8cc9e9c7be635a33351a37` unless master moves) | `trusted_default_branch` |

Both sides of one comparison use that same binary and the same peer SHAs. PR trees are index inputs only.

## Implementation phases

Each phase lands on the feature branch, gets independent review PASS, then the next phase starts. dpk-ci work starts only after the CodeIntel CLI contract is reviewed.

### Phase I-1 — Regression CLI, identity, classification, coverage

Files:

- `src/regression.rs` (new): collect findings, identities, classify, coverage axes
- `src/lib.rs`, `src/main.rs`: export and `regression` subcommand
- `src/ids.rs` only if new object ids are required; prefer reusing doctrine/runtime records
- `tests/regression.rs`: identity, classification, coverage

Identity rules from the spec, including contract keys with producer/consumer logical ids, asset, method, and route. Line-only moves stay existing. A second distinct handoff is new.

Live coverage vs baseline warnings stay separate. Missing peer ≠ inferred edge. Unavailable peer findings are not resolved.

**Exit:** `cargo test --locked --test regression` green; review PASS.

### Phase I-2 — Baseline promotion and selection

Files:

- `src/regression.rs`: promotion eligibility, immutable object naming, selection
- `tests/regression_baseline.rs`: first run, two tip updates, failed successor, late retry, PR/override refusal

Demonstrate:

1. First complete default-branch analysis creates the first baseline even with `missing_baseline`.
2. A failed successor writes no new object; previous tip object remains.
3. A late retry of the older SHA does not promote, and still emits the live comparison report.

Promotion uses event SHA plus fresh tip lookup. Selection uses the trusted workflow source.

**Exit:** baseline tests green; review PASS.

### Phase I-3 — `action.yml`, summary, artifact, sample consumer

Files:

- `action.yml` at repo root
- composite/script steps that invoke the CLI, write `GITHUB_STEP_SUMMARY`, upload `architecture-regression-report` **before** enforce exit
- `docs/examples/architecture-regression-action.md` for direct `uses:`
- in-repo sample consumer workflow that runs the local action

Default permissions `contents: read` (+ `actions: read` if selecting prior runs). No secrets in the single-repo path.

**Exit:** sample consumer produces summary + downloadable JSON; review PASS.

### Phase I-4 — Pilots, dpk-ci workflow, Foreman example

Files:

- `codeintel/.github/workflows/architecture-regression.yml`: `pull_request` and `push` to `master`, report-only. Fork PRs must not land on `product-ci`. Public CI may stay on `ubuntu-latest` like current `ci.yml`; document the fork rule.
- `dpk-ci/.github/workflows/architecture-regression.yml`: reusable `workflow_call`, self-hosted labels, trusted analyzer checkout
- `dpk-ci/docs/reusable-workflows.md`: catalog entry
- `codeintel/docs/examples/architecture-regression-foreman.yml`: documented Foreman caller; do not change Foreman product workflows in this slice

Before creating a dpk-ci branch: `git branch -a` and `gh pr list`. If an overlapping open PR exists, continue that branch.

**Exit:** docs and workflows match the spec; review PASS.

## Testing

Default `cargo test --locked` must pass with only codeintel + sibling bindb. No golden corpus required.

Also:

```bash
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Workflow/action tests may be script-level against fixtures. Enforcement tests use the trusted-analyzer rule.

## Deploy

- **D during implementation:** `make b` from `codeintel/`. Record outcome. Library/CLI: image/deploy may skip; lint+test must run.
- **dpk-ci:** no cluster deploy; workflow YAML is the artifact.
- **Final endpoint:** QA/Actions after merge. Not this agent's job to merge.
- Keep deployment, PR, and merge pending until Darin authorizes.

## Rollback

Revert the feature-branch commits. The Action is additive: removing `action.yml`, the CLI subcommand, and the new workflows restores as-built CI. No store migration.

## Validation (Evaluate)

Map each spec AC to a test or workflow artifact. Include first-run / failed-successor / late-retry baseline evidence. Independent reviewer verdict required.

## Implementation record

| Field | Value |
|-------|--------|
| Branch | `feature/architecture-regression-action` |
| PR | pending |
| Status | E PASS (open item); R submitted |
| Deploy | `make b` success at `993cf52` |

## Traceability

| Artifact | Location |
|----------|----------|
| Issue | https://github.com/dpkimball/codeintel/issues/71 |
| Spec | `codev/specs/architecture-regression-action.md` |
| Plan | this file |
| Reviews | `codev/reviews/architecture-regression-action-review.md` |
| Status | `codev/spider-status-architecture-regression-action.md` |
