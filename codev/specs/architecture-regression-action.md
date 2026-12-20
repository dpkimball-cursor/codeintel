---
title: Architecture regression GitHub Action
description: >-
  Reusable CodeIntel GitHub Action that compares architecture findings across
  pull-request and default-branch revisions, reports new vs existing debt, and
  advances a trusted baseline only after a successful default-branch analysis.
status: approved
github_issue: https://github.com/dpkimball/codeintel/issues/71
category: specs
spec_id: architecture-regression-action
---

# Architecture regression GitHub Action

**Product owner:** Darin  
**Developer:** Grok  
**Independent adversarial reviewer:** ChatGPT (Codex)  
**Issue:** [#71](https://github.com/dpkimball/codeintel/issues/71)  
**Related:** [#64](https://github.com/dpkimball/codeintel/issues/64) (downstream crate comments), [#68](https://github.com/dpkimball/codeintel/pull/68) / [#67](https://github.com/dpkimball/codeintel/issues/67) (runtime discovery)  
**PR:** pending  

Git remains the source of truth. bindb is the derived semantic graph. This action indexes Git revisions; it does not treat a stored nightly bindb as the comparison source of truth.

## SPIDER status

| Phase | Status | Evidence |
|-------|--------|----------|
| **S — Specify** | PASS | S round 2 PASS at `83bb49d` / review `0cc524d` |
| **P — Plan** | PASS | P round 1 PASS at `1957c53` / review `e14a649` |
| **I — Implement** | PASS | I-4 round 2 PASS at `ca70f55` / review `fa89648` |
| **D — Deploy** | PASS | `make b` success at `993cf52` |
| **E — Evaluate** | PASS (open item) | Independent E PASS at `8767b71` / review `b0764c9`; hosted run still undemonstrated |
| **R — Retro** | submitted | `codev/retros/architecture-regression-action.md`; awaiting independent review |
| **PR** | pending | do not open or merge without Darin authorization |

Reviewer findings are expected under `codev/reviews/`. Silence is not PASS. Do not self-approve. Do not advance on silence.

Git is the exchange: each phase is committed on `feature/architecture-regression-action` and reviewed from that revision.

## Problem

Reviewers currently see CodeIntel architecture findings only by running the CLI against a local store. Pull requests and merges to `master` do not run that comparison. Existing debt is mixed with new regressions, so a repository that already has a cycle cannot adopt a check without blocking unrelated work.

As-built on `origin/master` `6930a15`:

| Surface | What exists | Gap |
|---------|-------------|-----|
| `codeintel doctrine` / `query --question cycles` | Live-graph crate cycles and doctrine findings | No revision pair, no CI summary |
| `codeintel drift --from A --to B` | Per-repo crate/file/dep/doctrine/symbol diff after both SHAs are indexed | Not packaged as an Action; doctrine `finding_key` is `rule_id\|from\|to\|detail` and does not cover runtime findings |
| Runtime discovery (`architecture runtime`) | HTTP/config/storage findings with path, line, SHA, confidence | No CI regression policy; line numbers would churn identity if used as the key |
| `.github/workflows/ci.yml` | fmt, clippy, test on PR and `master` | No architecture comparison |
| Root `action.yml` | absent | Consumers cannot `uses:` a versioned CodeIntel action |
| dpk-ci `federation-impact-pr.yml` | Comments when another repo depends on a changed crate | Different job: crate-level dependents, not finding regression |
| dpk-ci `refresh-bindb-store.yml` | Queues a store refresh | Does not compare revisions |

Issue #64 remains the downstream crate-comment path. This issue is the reusable regression check and baseline policy.

## Goals

1. Ship a root `action.yml` in CodeIntel, versioned with the product.
2. Document direct `uses:` of that action and a shared dpk-ci reusable workflow that calls it.
3. Pilot the check in CodeIntel. Provide a Foreman caller example. Do not require wiring every product repo in this slice.
4. On pull requests and on pushes to the default branch (including merges to `master`), compare two Git revisions indexed into the **same** ephemeral bindb store.
5. Classify findings as **new**, **existing**, or **resolved** using stable identities so a line-only move is not a regression.
6. Default to **report-only**. Offer opt-in **enforce** for newly introduced cycles, configured boundary violations, and confirmed incompatible service contracts.
7. Keep inferred or unresolved dependencies, production stubs, and architectural drift advisory.
8. Publish a concise Actions summary and a machine-readable report for SPIDER reviews.
9. Advance the trusted baseline only after a successful default-branch analysis of the current default-branch tip. Pull-request runs never write that baseline.
10. Use read-only permissions by default. Surface missing history, stale indexes, and unavailable peer repositories as incomplete live coverage.

## Non-goals

- Replacing #64 federation-impact comments or the nightly store refresh.
- Live Kubernetes reads, LLM calls, or storing source text / secret values.
- bindb WAL, query-IR, or storage-engine changes.
- Blocking merges on inferred runtime links, unresolved calls, production stubs, or generic drift (crate/file/symbol churn).
- File-size, function-size, or duplicate-responsibility gates. Those checks are unsupported in this action (see below).
- Changing portable doctrine defaults. Binder layering stays opt-in (`--profile binder` / `CODEINTEL_DOCTRINE_PROFILE=binder`).
- Opening a PR or merging without Darin.
- Treating the shared nightly bindb as writable from a pull-request job.
- Using pull-request-controlled analyzer source as the authoritative enforcement verdict.

## Current behavior (as-built)

- Doctrine findings carry `rule_id`, evidence `from`/`to`/`detail`, objects, remediation. They do not carry source line numbers.
- Drift compares two indexed SHAs of **one** repository. Runtime storage findings are outside that doctrine diff.
- Storage findings (`StorageFindingRecord`) include `kind`, producer/consumer repos, `asset`, overlay `context`, confidence, paths, lines, and SHAs. Runtime edges include HTTP `method` and `path_template`. Identity for this action must not use line fields, and must not collapse two distinct assets or routes into one key.
- Runtime confidence is `verified_static`, `inferred_candidate`, or unresolved. Only confirmed contracts may become enforcement candidates.
- Public CodeIntel `ci.yml` currently runs on `ubuntu-latest`. Image builds use `product-ci` and do not run on `pull_request`, because a fork must not reach the self-hosted runner.
- dpk-ci reusable workflows default to self-hosted runners and must not use GitHub-hosted images.
- GitHub Actions cache entries are immutable: a given key cannot be overwritten. Baseline storage must not assume a mutable fixed key.

## Desired behavior

### Action contract

Root `action.yml` is a composite (or equivalent) action. Callers pin a CodeIntel tag or commit SHA.

Required inputs (names may be adjusted in the plan if the meaning is unchanged):

| Input | Meaning |
|-------|---------|
| `mode` | `report` (default) or `enforce` |
| `doctrine-profile` | `auto` (default, portable) or `binder` |
| `peer-repos` | optional newline-separated `name=path` checkouts already present on the runner; empty means single-repo analysis |
| `from-sha` / `to-sha` | optional overrides for the live comparison only; overrides never authorize baseline promotion |

Outputs / artifacts:

- Actions job summary (human)
- Machine-readable report JSON uploaded as a workflow artifact (`architecture-regression-report`) **before** any enforcement exit
- Exit code: `0` in report mode unless the analyzer itself failed to produce a report; enforce mode fails on new blocking findings or incomplete **live** coverage (see policy)

The action records:

- repository name
- `from_sha`, `to_sha`, and for PRs also `head_sha`
- analyzer version (`codeintel --version`, including git SHA) and analyzer provenance (`trusted_default_branch` or `untrusted_pr`)
- doctrine profile
- peer repository names and the exact peer SHAs used on **both** sides
- live coverage status and reasons
- baseline selection status (separate from live coverage)

### Trusted analyzer

The trees under comparison may come from a pull request. The analyzer that produces an **authoritative enforcement verdict** must not.

- **Enforce:** build or download the analyzer from the default-branch revision (or a pinned CodeIntel release SHA recorded in the workflow). Check out PR / merge trees only as index inputs. Record `analyzer_provenance: trusted_default_branch`.
- **Report:** may use the workflow's checked-out analyzer for a pilot summary. If that analyzer is PR-controlled, record `analyzer_provenance: untrusted_pr`. An untrusted analyzer cannot promote a baseline and cannot be the enforcement verdict.
- Both sides of one comparison use the **same** analyzer binary and the **same** peer SHAs. Do not index `from` with one peer revision and `to` with another.

### Event comparison

| Event | `from_sha` | `to_sha` (proposed result) |
|-------|------------|----------------------------|
| `pull_request` | `pull_request.base.sha` | GitHub merge commit (`GITHUB_SHA`) when the job checked out the merge ref; otherwise `pull_request.head.sha`. The report records which one was used. |
| `push` to default branch | `github.event.before` | `github.sha` |

If `before` is the all-zero SHA, history is missing: live coverage is incomplete.

The job fetches enough Git history to resolve both SHAs (`fetch-depth: 0` or an equivalent fetch of those two commits). Each SHA is checked out detached and indexed into one ephemeral store created for that job. Graph comparison reads bindb only (`source_files_opened: 0` after index).

Peer repositories, when supplied, are indexed into that same store at the revisions the caller checked out. Those peer SHAs are recorded and reused for both `from` and `to`. If a listed peer path is missing or not a Git checkout, live coverage is incomplete for contract checks.

### Finding classes

| Class | Source | Enforcement |
|-------|--------|-------------|
| `cycle` | crate `DEPENDS_ON` cycle | new cycles may block in `enforce` |
| `boundary` | configured doctrine: layering, forbidden deps, ownership **errors** | new violations may block in `enforce` |
| `contract` | runtime storage / service contract findings with confirmed confidence (`verified_static`) | new confirmed incompatibilities may block in `enforce` |
| `inferred` | runtime links or contracts that are inferred or unresolved | advisory only |
| `stub` | production disconnected stubs | advisory only |
| `drift` | crates/files/deps/symbols added or removed; doctrine warnings | advisory only |

Unsupported in this action (must be listed in the summary as unsupported, not silently omitted):

- file or function size limits
- duplicate responsibilities (`query duplicates` is a structural-hash grouping, not a responsibility check)

Portable default doctrine evaluates cycles only. Boundary findings appear when the caller selects a configured profile (`binder`) or an equivalent checked-in doctrine config if the plan adds one. The spec does not invent a new product layer map.

A present peer whose edge is inferred is **not** a missing peer. That finding is class `inferred`, advisory. A missing peer is a coverage failure for contract checks, not an inferred edge.

### Stable identity

A finding's identity **excludes** source line numbers, column numbers, and Git SHAs. Evidence in the report **includes** current path and line when known.

| Class | Identity |
|-------|----------|
| `cycle` | sorted crate names in the cycle, joined |
| `boundary` | `rule_id` + evidence `from` + evidence `to` + evidence `detail` with line numbers stripped if present |
| `contract` | `kind` + producer repo + producer logical id + consumer repo + consumer logical id + asset + HTTP method + route/`path_template` when the finding is tied to a runtime hop + overlay `context` + confidence class |
| `inferred` | same shape as the underlying runtime record, without line or SHA |
| `stub` | repo + file path + function name |
| `drift` | drift kind + object id |

Logical producer/consumer ids are stable names already on the finding or the linked runtime edge (repo-qualified path without line, function, or endpoint identity). Two incompatible handoffs that share scheme, repos, context, and confidence but differ in asset, route, or producer/consumer logical id are **two** findings.

If only line numbers change, the identity is unchanged and the finding stays **existing**. Adding a second distinct incompatible handoff while the first remains yields one **existing** and one **new**.

### Classification

Compare the finding-identity sets of `from_sha` and `to_sha`:

- **new** — in `to`, not in `from`
- **existing** — in both
- **resolved** — in `from`, not in `to`, **and** both sides had complete live coverage for that finding's class

If a peer required for a contract finding is unavailable on either side, that finding is **not** classified as resolved. Live coverage is incomplete for contract checks. Cycle and boundary comparison for the primary repository may still complete.

Existing debt never fails the job.

### Live coverage vs baseline warnings

These are separate axes.

**Live coverage incomplete** (the from/to comparison cannot certify a class):

- `missing_history` — cannot resolve `from_sha` or `to_sha`
- `stale_index` — indexed SHA does not match the requested revision
- `missing_peer` — a requested peer repository is unavailable
- `index_failed` — indexing or analysis did not complete

**Baseline warnings** (do **not** make live coverage incomplete when both SHAs were reindexed with the same analyzer and peers):

- `missing_baseline` — no trusted default-branch baseline selected. The first successful default-branch analysis may still create the first baseline.
- `analyzer_version_changed` — the selected baseline was produced by a different analyzer version. Live re-index of both SHAs still uses the current trusted analyzer.

Unknown live coverage is not reported as "no findings."

### Modes

**`report` (default)**

- New blocking-class findings appear in the summary.
- The job succeeds if a report was produced and uploaded.
- Incomplete live coverage is a visible warning, not a silent pass of contract checks.

**`enforce`**

- Upload the summary and JSON report first.
- Then fail if any **new** finding is in `cycle`, `boundary`, or confirmed `contract`.
- Then fail if **live** coverage is incomplete (the job cannot certify that no blocking regression exists).
- Do not fail solely because `missing_baseline` or `analyzer_version_changed` is set.
- Do not fail on advisory classes or on existing debt.
- The enforcement verdict uses the trusted analyzer only.

### Trusted baseline

The trusted baseline is the machine-readable finding set of the default branch after a **successful, complete** analysis of a specific default-branch SHA.

GitHub cache entries cannot be overwritten under one fixed key. Storage is therefore **immutable and per revision**:

- Each successful promotion writes a new object keyed by repository + default branch + analyzed `to_sha` + analyzer version (cache key or equivalently immutable artifact name). It does not mutate a previous key.
- Selection reads the set of promoted objects and chooses the unique entry whose `to_sha` equals the **current default-branch tip** at selection time, produced by a default-branch `push` run, with complete live coverage, trusted analyzer provenance, and no SHA overrides.
- If several candidates exist for that tip (retry), select the newest successful complete run. Older SHAs remain stored but are not trusted while they are not the tip.

The event SHA (`github.sha` on the push) is immutable for that run. Promotion also performs a **fresh lookup** of the current default-branch ref at promotion time (`git ls-remote` or the GitHub refs API). The event value alone cannot reject a late retry: a delayed job still has the old event SHA, and only the fresh tip lookup shows that the branch has moved.

Prior promoted objects are selected from a **trusted workflow source**: successful default-branch runs of this check, not pull-request caches and not artifacts from untrusted workflow files.

Promotion rules (all must hold):

1. Event is `push` to the repository's actual default branch.
2. Analyzed `to_sha` equals the event SHA **and** equals the freshly looked-up default-branch tip. A SHA override, a non-tip SHA, or a late retry of an older SHA must not promote.
3. Live coverage is complete. Analyzer provenance is trusted.
4. The run is not a `pull_request` run and must not read a PR-scoped cache as a promotion source.

A rejected promotion must not suppress the live from/to comparison or the uploaded report.

Out-of-order and failure:

- An older default-branch run that finishes after a newer tip has been analyzed must not replace the newer tip as trusted.
- A failed or incomplete default-branch run writes no promotion object. Previously promoted objects remain.
- A resolved finding is absent from the next successful tip baseline.
- Pull-request runs never write a promotion object.
- The PR comparison still indexes `from_sha` and `to_sha` with the trusted analyzer. The baseline is not a substitute for indexing the PR base.

### Permissions and secrets

Default workflow permissions: `contents: read`. Artifact download of a prior run may add `actions: read`. The action does not need `contents: write` or `pull-requests: write` (the summary is `GITHUB_STEP_SUMMARY`, not a PR comment).

Do not print tokens, PATs, or kubeconfig. Do not require repository secrets for the single-repo pilot. Peer checkouts, if used, are caller-provided paths, not credentials baked into the action.

Fork pull requests on public CodeIntel must not be scheduled onto the self-hosted runner. The CodeIntel pilot workflow follows the same fork rule as the current image workflow: untrusted fork PRs either skip the self-hosted job or run only on GitHub-hosted runners if that remains the public CI choice. The dpk-ci reusable workflow uses self-hosted labels and documents that private callers must not attach it to untrusted `pull_request` from forks without the existing runner policy.

### Summaries

The Actions summary contains:

- mode, SHAs, analyzer version and provenance, peer SHAs, live coverage, baseline warnings
- counts of new / existing / resolved
- each **new** finding: class, identity, severity, evidence path/line when known, remediation
- advisory vs blocking label
- unsupported checks
- artifact name of the JSON report

The JSON report is the SPIDER artifact: same fields, plus the full existing and resolved lists. Upload happens before the enforce exit code is applied.

### Integration

1. **Direct:** consumer workflow `uses: dpkimball/codeintel@<sha-or-tag>` with `action.yml` at the repo root.
2. **Shared:** dpk-ci reusable workflow (tier-2) that checks out the caller, installs or builds the **trusted** CodeIntel analyzer, and invokes the same comparison. Document inputs in `dpk-ci/docs/reusable-workflows.md`.
3. **Pilot:** CodeIntel workflow on `pull_request` and `push` to `master`, report-only.
4. **Foreman example:** a documented caller snippet in CodeIntel docs. Wiring Foreman's live workflow is follow-up unless the example can land without changing Foreman product behavior.

Analyzer install for the pilot: for report-only, build from the workflow pin; for any enforce path, build or download the default-branch / release analyzer, and pin bindb the same way `ci.yml` does. The report records the analyzer version actually run.

## Acceptance criteria

Mapped from issue #71. Each item needs automated evidence.

- [ ] A PR (fixture) whose findings are all existing debt passes in both `report` and `enforce`.
- [ ] A fixture that introduces a new crate cycle shows that cycle in the summary as **new**. In `report` the job succeeds. In `enforce` the job fails.
- [ ] A resolved finding is absent from the next successful default-branch tip baseline. A failed or incomplete default-branch run leaves previously promoted objects in place.
- [ ] Two successful default-branch updates promote two immutable per-SHA objects; selection returns the current tip. A late retry of the older SHA does not become trusted.
- [ ] A push/merge to the default branch compares `before` and `after` SHAs. Promotion requires `to_sha` equal to the event default-branch tip. SHA overrides and PR runs cannot promote.
- [ ] Missing baseline is a warning, not incomplete live coverage, when both SHAs were reindexed. The first complete default-branch analysis can create the first baseline.
- [ ] Missing peer produces an explicit live-coverage warning. A present inferred edge is advisory, not `missing_peer`. Unavailable peer findings are not classified as resolved. Inferred cross-service findings do not fail `enforce`.
- [ ] Line-only movement of a contract or stub finding keeps the same identity and stays **existing**. Adding a second distinct incompatible handoff while the first remains yields one existing and one new.
- [ ] Both sides of a comparison use the same trusted analyzer and the same peer SHAs. Enforce does not use PR-controlled analyzer code.
- [ ] The JSON report and summary are uploaded before an enforce failure exit.
- [ ] A sample consumer workflow runs the versioned action and produces both the job summary and a downloadable JSON report.
- [ ] Root `action.yml` exists and is documented for direct use. dpk-ci documents the shared workflow. CodeIntel pilots it. A Foreman example caller is documented.
- [ ] Default permissions are read-only. PR runs do not promote a baseline. Reports contain no credentials.
- [ ] Unsupported checks (file/function size, duplicate responsibilities) are named in the summary.
- [ ] `cargo test --locked`, clippy `-D warnings`, and `fmt --check` pass. `make b` from `codeintel/` is recorded at Deploy.
- [ ] Spec, plan, review, and SPIDER table stay linked. Developer is Grok. PR stays pending until Darin authorizes it.

## Test strategy

- Unit tests for identity (including two distinct contract handoffs and a line-only move), classification, mode policy, and promotion guards (PR cannot promote; failed run cannot promote; late older SHA cannot promote; SHA override cannot promote).
- Fixture Git repos: existing cycle; new cycle; line-moved finding; second distinct contract finding; resolved finding.
- Baseline fixtures: first baseline with `missing_baseline`; two sequential tip updates; failed update; late retry of the previous SHA.
- Coverage fixtures: missing `before` SHA; missing peer path; present inferred contract that must not block and must not be labeled `missing_peer`; unavailable peer must not mark prior contract findings resolved.
- Action/workflow tests: report JSON schema, summary fields, artifact upload before enforce exit. A sample consumer workflow in-repo invokes `action.yml`.
- Do not require the four-repo golden corpus for default `cargo test`. Optional corpus coverage stays opt-in.

## Risks

- Using line numbers in identity would flag reformatting as a regression.
- Collapsing distinct assets or routes into one contract key would hide a second incompatible handoff.
- A mutable or PR-writable baseline key would let an untrusted change become the trusted baseline.
- Promoting a late older default-branch run would roll the trusted tip backward.
- Treating `missing_baseline` as incomplete live coverage would prevent the first baseline from ever being created.
- Scheduling public fork PRs onto `product-ci` would violate the current image-workflow rule.
- Comparing against a stale nightly store instead of indexing the two SHAs would mix unrelated revisions.
- Using PR-controlled analyzer code for enforce would let the change under test rewrite the verdict.
- Treating inferred runtime links as confirmed contracts would block merges the issue forbids blocking.

## Traceability

| Artifact | Location |
|----------|----------|
| Issue | https://github.com/dpkimball/codeintel/issues/71 |
| Spec | `codev/specs/architecture-regression-action.md` |
| Plan | `codev/plans/architecture-regression-action.md` (after S PASS) |
| Reviews | `codev/reviews/architecture-regression-action-review.md` |
| Status | `codev/spider-status-architecture-regression-action.md` |
| Branch | `feature/architecture-regression-action` |
| Base | `origin/master` `6930a15` |
| S round 1 | REQUEST CHANGES at `779a8a6` / review `e4116ca` |
