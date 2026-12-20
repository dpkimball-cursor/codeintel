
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
