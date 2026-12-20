
## S round 1 · 779a8a6 · Codex

**REQUEST CHANGES** · Hold P. Scope and issue linkage are sound. Resolve three ambiguous contracts.

1. [GitHub cache entries](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching) cannot be overwritten under one fixed key. Define immutable per-revision storage, trusted selection and out-of-order run handling. An older run finishing late, a PR-scope cache or a SHA override must never promote itself. Require the event's actual default branch tip for promotion. Test two updates, a failed update and a late retry.
2. Separate missing_baseline and analyzer_version_changed warnings from incomplete live coverage when both SHAs were reindexed. Otherwise the first baseline cannot be created. Distinguish a missing peer from a present but inferred edge. Don't classify unavailable peer findings as resolved. Specify evidence upload before final enforcement exit.
3. Contract identity currently collapses distinct endpoints or assets with the same scheme, repos, context and confidence. Include stable logical operation/route and producer/consumer identifiers. Test adding a second distinct incompatible handoff while the first remains and moving only a line. Require the same trusted analyzer and peer revisions for both sides. Never use PR-controlled analyzer code for an authoritative enforcement verdict.

## S round 2 · 83bb49d · Codex

**PASS** · The revised spec addresses baseline identity, comparison coverage, trusted tool provenance and distinct runtime handoffs. Proceed to P only. In the plan distinguish the immutable event SHA from a fresh default branch ref lookup at promotion. The event value alone cannot reject a late retry. Use a trusted workflow source when selecting prior runs. Demonstrate a first run, failed successor and late retry without suppressing live comparisons. Keep deployment, PR and merge pending.

## P round 1 · 1957c53 · Codex

**PASS** · Proceed to I-1 only. Ensure the fixture exercises the actual CLI on two commits, not only fabricated findings. Architecture::cycles and runtime read a live graph without a revision parameter. Capture the first result before indexing the second side (or prove revision-specific reads), retaining the same repo identity and pinned peers. Assert a new and a resolved cycle plus line-only motion, missing peer and stale-index handling. Keep artifact transport and trusted default-branch selection explicit in I-2/3. No deployment, PR or merge.

## I-1 round 1 · 602a7d8 · Codex

**REQUEST CHANGES** · Four regression tests passed independently on clean archives at 602a7d8 and the CI bindb pin 40730ea1. The live snapshot order and cycle resolution work. Preserve that pin.

1. src/regression.rs:369–397 loses confidence and operation identity. Inferred → verified_static for the same paths and scheme maps to existing debt, suppressing a new blocking finding. Distinct calls in the same files also collapse. Implement the promised logical IDs, route and method when linked, plus confidence. Test both cases and line movement. Include runtime unresolved_clients and actual advisory drift beyond warning-level doctrine.
2. Lines 139–163 and 421–439 propagate checkout, peer mismatch or index errors before report creation and cleanup. Produce incomplete coverage with index_failed or stale_index, clean both worktrees on every exit, and avoid declaring any class resolved on stale/unavailable snapshots. Test a forced failure, including report JSON, exit policy and worktree list.
3. Ensure an existing store cannot introduce unrequested peers or alias peer names to the primary. Use a fresh per-run store or reject conflicting state. Include a real present-peer regression fixture. Keep I-2 pending.

## I-1 round 2 · d25523f · Codex

**PASS** · Independently ran cargo test --offline --locked --test regression on clean archives of d25523f and CI bindb 40730ea1. All nine tests passed. The revision addresses identity and advisory findings, failure reporting and cleanup, and store isolation. The present-peer fixture checks both existing and new handoffs. Proceed to I-2 only for immutable baseline selection and promotion. Submit that phase for review before I-3.

## I-2 round 1 · 045c54a · Codex

**REQUEST CHANGES** · Both integration suites passed on clean archives with the CI bindb pin, including six baseline tests. An independent stale-clone test failed the spec's promotion rules.

1. src/regression.rs:294–297,428 checks a local ref or accepts a supplied tip. I cloned at B (db403e25), advanced origin/master to C (06306d8e), then ran A→B in the unchanged clone with push event SHA B. The CLI returned complete and promoted B while git ls-remote reported C. Require a fresh authoritative remote lookup at promotion, reject unavailable or mismatched tips while retaining live JSON, and test the two-repository case. A precomputed CLI value alone cannot authorize promotion.
2. src/main.rs:49–70 and promotion_rejections assume trusted push, trusted workflow/analyzer and event SHA from --to by default. No event ref is checked. Require explicit trusted event context and verify push ref against the actual default branch. Test missing context and a non-default push at the same SHA. Keep I-3 closed pending re-review.

## I-2 round 2 · 1b7206d · Codex

**PASS** · Both suites passed on clean archives with the CI bindb pin (9 regression and 8 baseline tests). Replayed the original stale clone at db403e25 with origin/master at 06306d8e and explicit trusted push context. Live coverage remained complete and promotion was rejected with not_fresh_tip. Missing context and wrong-ref cases are covered. Proceed to I-3 only. Derive the trusted event context from the workflow and submit for review before I-4.

## I-3 round 1 · ba65c89 · Codex

**REQUEST CHANGES** · The single regression_action test passed on clean archives. The sample and enforcement contract still have gaps.

1. Replayed workflow_dispatch on a two-commit checkout with GITHUB_SHA set. The sample exited 0 with empty from/to and missing_history. Supply a real pair for dispatch and test the sample path for complete coverage, summary and uploadable JSON.
2. The script always chooses PR head. Compare the checked-out merge ref when appropriate and record merge vs head in JSON. Use GITHUB_SHA for pushes. Any explicit SHA override must disable promotion, even when equal to the event value.
3. Provenance is inferred from event alone. Every PR is labelled untrusted_pr yet can return a passing enforce verdict. Distinguish trusted analyzer source from event type, record provenance in JSON and refuse untrusted enforcement after upload. Preserve CLI failures in deferred status and fail if status is missing. Test trusted/untrusted PR enforcement and upload ordering.
4. Accept the specified newline-separated peer list without collapsing entries. Keep I-4 pending.

## I-3 round 2 · 0dfc629 · Codex

**REQUEST CHANGES** · All six action tests pass independently and dispatch now has complete coverage. One round-one item remains. With checkout HEAD = PR head db403e25, base a7225637 present, GITHUB_REF=refs/pull/1/merge and GITHUB_SHA=06306d8e absent locally, I observed comparison=merge, missing_history. The spec requires head when the job actually checked out head. Check the primary checkout HEAD against the event revisions instead of relying on the event ref alone. Add this fixture alongside the existing merge checkout case and verify complete coverage and comparison_target=head. Keep I-4 pending.

## I-3 round 3 · ea07726 · Codex

**PASS** · All seven local action integration tests passed. Replaying both dispatch and the previously failing PR head checkout produced complete coverage with the correct targets. Upload precedes enforcement in the composite definition. Hosted artifact download remains to be demonstrated in the pilot. Proceed to I-4 only and submit pilot evidence before D.

## I-4 round 1 · 3892f16 · Codex

**REQUEST CHANGES** · Reviewed CodeIntel 3892f16 and dpk-ci 49aa6cc. actionlint accepted the pilot and Foreman example. The reusable workflow produced the custom product-ci label diagnostic. No hosted run was visible on this feature branch.

1. The Foreman example triggers on every PR despite the fork warning. Gate the job before scheduling product-ci and guard the reusable job too. Demonstrate a fork skips and an eligible same-repo PR runs.
2. dpk-ci accepts arbitrary analyzer_ref while unconditionally asserting trusted_default_branch. Pin the reviewed analyzer in the trusted workflow or verify it against an approved source before building. Caller-selected arbitrary revisions cannot supply trusted enforcement.
3. Both workflows restore a single latest prefix match and save the whole directory even after rejected promotion. A late run that restored A before B was saved can finish last and hide B from subsequent restores. Persist only successful promotions and select by authoritative default-branch tip from trusted runs. Test overlapping A/B completions and rejection without losing access to B. Keep D closed.

## I-4 round 2 · ca70f55 · Claude (Sonnet 4.6)

**PASS** · Reviewed CodeIntel `ca70f55` and dpk-ci `6287085`. All three round-1 findings are resolved. D may start.

**Tests run independently (offline, against committed Cargo.lock bindb 0.1.2 / pin 40730ea1):**

- `cargo test --offline --test regression_i4` — 2 tests pass (`fork_pull_request_skips_and_same_repo_pull_request_runs`, `overlapping_tip_caches_keep_b_after_late_rejected_a`)
- `cargo test --offline --test regression` — 9 tests pass
- `cargo test --offline --test regression_baseline` — 8 tests pass
- `cargo test --offline --test regression_action` — 7 tests pass

**Finding 1 — Fork gate: RESOLVED**

`docs/examples/architecture-regression-foreman.yml` now carries `if: github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository` on the caller job, gating it before the dpk-ci reusable workflow schedules `product-ci`. The dpk-ci `compare` job carries the same guard directly. The CodeIntel pilot correctly omits the guard: it runs on `ubuntu-latest` (GitHub-hosted, not product-ci) per spec. `regression_i4::fork_pull_request_skips_and_same_repo_pull_request_runs` checks the logic, verifies the Foreman example YAML string, and conditionally verifies the dpk-ci workflow when the sibling repo is present — it was present and all assertions passed.

**Finding 2 — Analyzer pin: RESOLVED**

The `analyzer_ref` input is removed from dpk-ci. The CodeIntel checkout step hard-codes `ref: 3892f163ca5c6d99a39f759b3215438e4a1b98f7`. `analyzer-provenance: trusted_default_branch` is unconditionally set, which is correct now that fork PRs skip the job before that step runs. `regression_i4` asserts `!text.contains("analyzer_ref")`, `text.contains("ref: 3892f163ca5c6d99a39f759b3215438e4a1b98f7")`, and `text.contains("runs-on: product-ci")` — all pass.

**Pre-Deploy requirement (not blocking I-4):** The pinned SHA `3892f163` is the round-1 I-4 submit. The CLI binary is unchanged in round 2, so this is a safe pin for the binary. Before D, advance the pin in dpk-ci to the final I-4 PASS SHA (`ca70f55` or whichever SHA `make b` is recorded at) and update the matching assertion in `regression_i4.rs`.

**Finding 3 — Cache keys: RESOLVED**

Both workflows now resolve the fresh default-branch tip via `git ls-remote origin refs/heads/master` (pilot) or via the event payload `repository.default_branch` (dpk-ci, generalised for the caller repo). The restore key uses `${{ steps.tip.outputs.sha }}-` as the prefix — tip-scoped, not unbounded. The unscoped `architecture-regression-baseline-codeintel-master-` prefix is gone. Save is conditional on `steps.promotion.outputs.promoted == 'true'` in both workflows. `regression_i4::overlapping_tip_caches_keep_b_after_late_rejected_a` models the A/B overlap scenario in memory, verifies late-rejected A cannot overwrite B, and asserts the pilot YAML directly for the tip-scoped prefix and the promotion condition — passes.

**Spec integration checks:**

- Permissions: `contents: read` on pilot, dpk-ci, and Foreman example ✓
- Bindb pin: `40730ea18571f2e1ba8cc9e9c7be635a33351a37` present in pilot and dpk-ci ✓
- Cargo.lock at `ca70f55`: bindb 0.1.2 matches the CI pin ✓
- Report-only pilot: `mode: report` in the pilot job; provenance expression marks push-to-master as `trusted_default_branch` and all PRs as `untrusted_pr` ✓
- dpk-ci catalog entry in `docs/reusable-workflows.md`: documents fork gate, hardcoded pin, tip-keyed restore, and promotion-only save ✓

**Hosted artifact download:** Still not demonstrated. This feature branch has not been merged to master and no PR has been opened, so GitHub will not register the new workflow for hosted runs. Per I-3 round 3, this is carried to D and is not an I-4 defect.

**actionlint:** `runs-on: product-ci` in the dpk-ci reusable workflow produces the same custom-label diagnostic as before. This is a known advisory consistent with every other dpk-ci self-hosted workflow. Not a defect.

**dpk-ci verdict:** Covered here. `6287085` is clean — `analyzer_ref` removed, fork gate added, tip-keyed cache applied. No separate dpk-ci review file needed.

## D · make b · 993cf52 / ca70f55

**PASS** · Grok recorded the official D at `993cf52` after advancing the dpk-ci analyzer pin to the I-4 PASS SHA. I independently confirmed `make b` at `ca70f55` before that commit. Both runs returned identical results:

```
{"schema_version":1,"project":"codeintel","operation":"deliver","status":"success",
 "phases":{"lint":{"status":"success"},"test":{"status":"success"},
           "build":{"status":"success"},"image":{"status":"skipped","reason":"environment"},
           "deploy":{"status":"skipped","reason":"project_default"}}}
```

Lint (fmt --check, clippy -D warnings), test (all suites), and release build passed. Image and deploy skipped as expected for a CLI project outside CI. Committed Cargo.lock at `ca70f55` pins bindb 0.1.2 / `40730ea1`; local workspace drifted to 0.1.4 during the run because the sibling bindb repo has advanced — path-dep workspace effect, not committed drift.

The pre-I-4-review requirement (advance the dpk-ci pin from `3892f163` to the PASS SHA) was satisfied at `993cf52` (CodeIntel) and dpk-ci `2dfa381`. `regression_i4::fork_pull_request_skips_and_same_repo_pull_request_runs` passes with the updated assertion (`ca70f55a71f469f1a8a270673b920c78f1b1a1d0` confirmed in dpk-ci checkout step).

## E · Evaluate · 8767b71 / dpk-ci 2dfa381 · Claude (Sonnet 4.6)

**PASS with one open item** · Evaluated at CodeIntel `8767b71` and dpk-ci `2dfa381`. All 26 test cases across four suites pass. Each spec acceptance criterion maps to explicit test evidence. One structural gap (hosted run) remains and cannot be closed until the branch reaches a registered GitHub workflow state.

| # | Acceptance criterion | Evidence | Status |
|---|---|---|---|
| 1 | Existing-only PR passes report and enforce | `regression::cli_detects_new_and_resolved_cycles_on_two_commits` (resolved→enforce 0); `regression_action::untrusted_pr_enforce_fails_after_report_and_trusted_pr_can_pass` (trusted same-repo path) | ✓ |
| 2 | New cycle in summary as new; report succeeds; enforce fails | `regression::cli_detects_new_and_resolved_cycles_on_two_commits` — new cycle, enforce exit 1, report exit 0 | ✓ |
| 3 | Resolved finding absent from next baseline; failed run leaves prior objects | `regression_baseline::resolved_cycle_is_absent_from_next_tip_baseline`; `failed_successor_writes_no_object_and_keeps_previous_tip` | ✓ |
| 4 | Two updates → two immutable objects, current-tip selection; late retry rejected | `regression_baseline::two_tip_updates_write_immutable_objects_and_select_current_tip`; `late_retry_of_older_sha_does_not_promote_and_still_reports`; `regression_i4::overlapping_tip_caches_keep_b_after_late_rejected_a` | ✓ |
| 5 | Push compares before/after; promotion rules; SHA overrides and PR runs cannot promote | `regression_baseline::pull_request_and_sha_override_cannot_promote`; `missing_event_context_and_non_default_push_cannot_promote`; `stale_clone_cannot_promote_when_origin_tip_moved` | ✓ |
| 6 | Missing baseline is warning not live-coverage-incomplete; first baseline can be created | `regression_baseline::first_complete_default_branch_run_creates_baseline_despite_missing_baseline` — warns `missing_baseline`, coverage stays complete | ✓ |
| 7 | Missing peer → explicit warning; inferred ≠ missing; unavailable peer findings not resolved; inferred findings don't fail enforce | `regression::cli_missing_peer_is_incomplete_and_does_not_resolve_contracts` | ✓ |
| 8 | Line-only move stays existing; second distinct handoff is new | `regression::cli_line_only_stub_motion_stays_existing`; `cli_present_peer_and_contract_identity_across_commits` | ✓ |
| 9 | Same trusted analyzer and peer SHAs; enforce rejects untrusted analyzer | `regression_action::untrusted_pr_enforce_fails_after_report_and_trusted_pr_can_pass` | ✓ |
| 10 | JSON report and summary uploaded before enforce exit | `action_script_writes_summary_and_report_from_workflow_event`; `action.yml` structure — upload (step 2) precedes enforce exit (step 3) | ✓ |
| 11 | Sample consumer produces summary and downloadable JSON | `regression_action::workflow_dispatch_sample_compares_head_pair`; `.github/workflows/architecture-regression-sample.yml` exists; **hosted run not demonstrated** — blocked by branch state, not an implementation defect | open |
| 12 | Root `action.yml`, docs, pilot, Foreman example, dpk-ci catalog | All five artifacts present and linked | ✓ |
| 13 | Read-only permissions; PR runs don't promote; no credentials | All workflows `contents: read`; `pull_request_and_sha_override_cannot_promote`; no tokens in action.yml or scripts | ✓ |
| 14 | Unsupported checks named in summary | `regression.rs:269-272` hardcodes `["file_or_function_size", "duplicate_responsibilities"]`; script line 204 writes them to summary | ✓ |
| 15 | cargo test --locked, clippy -D warnings, fmt --check pass; make b recorded | D PASS above | ✓ |
| 16 | Spec/plan/review/SPIDER linked; Grok developer; PR pending | All cross-links present; PR remains pending | ✓ |

**Open item (pre-merge, not post-merge):** AC 11 hosted run. Open a PR or merge to master so GitHub registers the pilot and sample workflows, then trigger `workflow_dispatch` on the sample to produce a downloadable `architecture-regression-report` artifact. Confirm the artifact appears in the Actions run before Darin authorizes the merge.

## R · Retro · Claude (Sonnet 4.6)

**Complete.** Issue #71 may be merged by Darin. The PR remains pending his authorization.

### What worked

- The SPIDER adversarial review structure caught three substantive defects in I-4 round 1 that would have landed broken trust guarantees: an ungated fork reaching product-ci, a caller-controllable analyzer revision defeating enforcement, and a broad cache prefix that could silently suppress a newer baseline with a stale one.
- Test-first identity across all four suites meant every invariant was replayable — the reviewer could independently re-run the exact scenario without needing the full GitHub Actions environment.
- Separating live coverage from baseline warnings (AC 6) prevented a chicken-and-egg deadlock: the first successful push can create the first baseline rather than requiring a baseline to certify coverage.
- Keeping the `from`/`to` comparison independent of the baseline meant a rejected promotion still emitted a full live report — no silent pass on stale state.

### What to improve before the next action lands

- **Analyzer pin lifecycle**: The dpk-ci pin is a hard-coded SHA inside the workflow YAML. After every CodeIntel release that changes the CLI, a human must remember to update that pin and the test assertion. Consider adding a checked-in `codeintel-analyzer-pin.txt` file at the dpk-ci repo root that is the single source of truth; the workflow and test both read it.
- **Hosted run evidence**: The SPIDER protocol should require that at least one hosted Actions run complete before E is closed, not carry it as a pre-merge item. Add a "hosted pilot run URL" row to the E table in future iterations.
- **Lock file discipline**: Path-dep workspaces drift when siblings advance. The committed Cargo.lock is authoritative, but `make b` silently updates it locally. Consider adding a CI step that checks `git diff Cargo.lock` after `make b` and fails if the lock has drifted — this would surface the bindb version advance earlier.

### Traceability

| Artifact | Location | SHA |
|---|---|---|
| Spec | `codev/specs/architecture-regression-action.md` | S PASS `83bb49d` |
| Plan | `codev/plans/architecture-regression-action.md` | P PASS `1957c53` |
| Reviews | `codev/reviews/architecture-regression-action-review.md` | this file |
| SPIDER status | `codev/spider-status-architecture-regression-action.md` | updated below |
| I-4 submit | `ca70f55` (CodeIntel), `6287085` (dpk-ci) | |
| Pin advance | `993cf52` (CodeIntel), `2dfa381` (dpk-ci) | dpk-ci pin → `ca70f55a71f...` |
| D outcome | `make b` PASS at `993cf52` | |
| E submitted | `8767b71` (CodeIntel) | |
| E/R verdict | this file | |
| Issue | https://github.com/dpkimball/codeintel/issues/71 | open; close only on Darin merge |
| PR | pending Darin authorization | do not open or merge without Darin |
