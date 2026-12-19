# Retro — Cross-service architecture discovery (#67)

Issue: https://github.com/dpkimball/codeintel/issues/67  
Spec: `codev/specs/cross-service-architecture-discovery.md`  
Plan: `codev/plans/cross-service-architecture-discovery.md`  
Review: `codev/reviews/cross-service-architecture-discovery-review.md`  
Branch: `feature/cross-service-architecture-discovery`  
PR: https://github.com/dpkimball/codeintel/pull/68  
Issue state: **open**

## Traceability

| Artifact | Link |
|----------|------|
| Issue | #67 |
| Spec | S round 2 PASS |
| Plan | P round 1 PASS |
| Implementation | I-1 through I-6 PASS; I-6 round 3 at `869e0ac` |
| Deploy | D PASS: `make b` on `869e0ac`, artifact `target/release/codeintel` |
| Evaluate | E PASS: pinned-corpus matrix in the plan |
| PR | not opened |

## Lessons

- Crate federation cannot see Python/Helm runtime hops. Runtime discovery needs HTTP, config, Helm, and storage facts in the same bindb store.
- Unknown is not absent. Original-corpus Foreman `KEEPSAKE_*` URLs stay unbound; `selected: demo` is the static fallback when those settings are unknown. It is not observed cluster state.
- Conditional provider selection is not a verified deployment. Direct wins only when the caller chart binds the higher-priority URL.
- Storage findings repeat the same producer site across contexts and confidence levels. Count distinct producer path/line/SHA tuples, not raw row totals.
- CI must compile against the pinned sibling bindb (`40730ea1`, 0.1.2). A dirty local bindb 0.1.4 is not the CI contract.
- Default `cargo test --locked` must run with only codeintel and bindb. The four-repo corpus is opt-in via `CODEINTEL_GOLDEN_CORPUS=1`.

## Operator prerequisites

- Build and query with a sibling bindb that matches `Cargo.lock` (0.1.2 on this branch / CI pin `40730ea18571f2e1ba8cc9e9c7be635a33351a37`).
- After upgrading the binary, reindex each participating repo into the same store so runtime schema `runtime-v7` facts exist. Same-SHA backfill rewrites missing or outdated runtime facts.
- Query `architecture runtime` from bindb. Do not treat a pre-feature store as empty architecture.
- This retro did not overwrite the operator store `codeintel/store`.

## Outstanding

- Issue #67 remains open.
- PR remains pending until Darin authorizes it.
- No merge and no production release.
- SQL/gRPC confirmed edges stay deferred.
- Local `make b` resolved a dirty sibling bindb 0.1.4; CI remains on bindb 0.1.2.
