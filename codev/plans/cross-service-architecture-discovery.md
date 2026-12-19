---
title: Plan — Cross-service architecture discovery
description: Implementation plan for CodeIntel runtime architecture discovery (#67).
spec: ../specs/cross-service-architecture-discovery.md
github_issue: https://github.com/dpkimball/codeintel/issues/67
branch: feature/cross-service-architecture-discovery
pr: pending
created: 2026-12-19
category: plans
---

# Plan — Cross-service architecture discovery (#67)

**Developer:** Grok  
**Reviewer:** ChatGPT (Codex)  
**Spec:** `codev/specs/cross-service-architecture-discovery.md` (S round 2 PASS)  
**PR:** pending Darin authorization  

Implement in `codeintel` only. No bindb engine changes. No live cluster reads. No PR until Darin authorizes.

## SPIDER status

| Phase | Status | Evidence |
|-------|--------|----------|
| S — Specify | PASS | `codev/reviews/cross-service-architecture-discovery-review.md` round 2 |
| P — Plan | PASS | Review P round 1 |
| I — Implement | I-6 in review | I-5 PASS round 4; I-6 golden corpus submitted; D blocked |
| D — Deploy | blocked | `make b` from `codeintel/` |
| E — Evaluate | blocked | Against spec golden corpus |
| R — Retro | blocked | |
| PR | pending | |

## Approach

Keep crate `federation` unchanged. Add a runtime graph beside it.

1. Extract HTTP, config, Helm/K8s, and storage facts at index time from Git blobs.
2. Link facts across repos with confidence classes.
3. Expose `architecture runtime` and attach runtime evidence to `plan` and `impact`.
4. Make indexing incremental: same-SHA backfill, tombstones, peer relink.

Python extraction stays in the Python plugin / indexer path (`LanguageParser` + dedicated extractors). Do not special-case Python inside `rust_parser.rs`. New object ids and edge types go in `ids.rs`.

Graph queries open zero source files. Indexing may read Git blobs, as today.

## Conditional provider selection vs verified deployment

These are different results. The plan must not collapse them.

| Kind | Meaning | Golden corpus expectation |
|------|---------|---------------------------|
| **Conditional provider selection** | Source code chooses a client when a settings field is non-empty (`get_animation_provider`: `KEEPSAKE_SD_URL` → `KEEPSAKE_MEDIA_URL` → demo) | Record the condition and the client/route. Confidence is `inferred_candidate` unless a deployment binding supplies the URL. |
| **Verified deployment** | Helm/values (or equivalent indexed config) bind that env name to a host that matches a Service/workload | `verified_static` only in that overlay context |

Pinned `dpk-infra` Foreman chart (`charts/foreman/templates/deployment.yaml`) injects `STORYBOARD_INFERENCE_URL` and does **not** declare `KEEPSAKE_SD_URL` or `KEEPSAKE_MEDIA_URL`. On the original pinned corpus:

- Foreman → image-sd storyboard may become `verified_static` when `storyboardInferenceUrl` is set in the overlay under test.
- Foreman → keepsake-media and Foreman → image-sd **direct video** stay **conditional / unknown** for deployment. They are still extracted as source-level clients and routes.
- keepsake-media → image-sd **can** be `verified_static` in dev/QA overlays: chart sets `KEEPSAKE_SD_URL` to `http://keepsake-sd-api-service.{dev,qa}.svc.cluster.local:8000`.

**Controlled overlays** (test fixtures in `codeintel`, not edits to the product repos) add explicit Foreman `KEEPSAKE_SD_URL` or `KEEPSAKE_MEDIA_URL` bindings so verified-deployment cases are checkable. Overlay runs are separate stores/contexts from the original corpus. Original-corpus unknowns stay unknown.

Mutually exclusive overlays (`values-dev.yaml` vs `values-qa.yaml`) never share a confirmed link across contexts.

## `file://` tracing

Container-local output is traced to **production** image-sd writers and keepsake-media **forwarding** of backend `media_url`.

- Include: image-sd job/result path that returns a `file://` or container-local media URL; keepsake-media poll that copies backend `media_url` through to `GET /jobs/{job_id}`.
- Exclude: `keepsake-media/tests/test_jobs.py` literal `"file:///tmp/video.mp4"` (test-only). Test fixtures must not create confirmed storage producers.

If the consumer is Foreman in another container and no shared volume/S3 contract is bound, emit an incompatible cross-container finding.

## Corpus indexing

Evaluation and golden tests index **detached Git checkouts** (`git worktree` or `git clone --shared` + `git checkout --detach <sha>`) so the indexed SHA is the pinned object, not a dirty working tree.

| Repo | SHA |
|------|-----|
| foreman | `995121e6c2cb6b3877a5f2265137233fc0841ea9` |
| image-sd | `6a23970931053c534953214823bb8e4284232393` |
| keepsake-media | `c556282ea938065182ca0eed667abf788deb7999` |
| dpk-infra | `b70d88e5ea39d48799a72595a47fa1dd68a000e3` |

Missing SHA fails coverage.

## Object model (bindb)

New `code://` objects (names finalized in implementation, declared in `ids.rs`):

- HTTP endpoint (server route)
- HTTP client call
- Config binding (env/settings/Helm), values scrubbed
- Workload / Service / container / resource
- Storage contract (`file://`, volume, S3 structural names)
- Runtime edge with confidence + evidence `{repo, sha, path, line}`

Edges are runtime relations, not crate `DEPENDS_ON`.

Scrub before persist: userinfo, query strings, signed-URL params, secret-shaped values → `redacted`.

## Implementation phases

Each phase lands on the feature branch, gets independent review PASS, then the next phase starts.

### Phase I-1 — Extract HTTP facts

- Extend Python IR/parser (tree-sitter or equivalent structured parse) to capture FastAPI routes, parameterized paths, `httpx`/`requests` calls, and submit/poll pairs.
- Record test-only clients separately; they cannot confirm production edges.
- Evidence includes line numbers.
- Unit tests on small fixtures, including two services sharing `/jobs`.

**Exit:** fixtures extract routes/clients; tests green; review PASS.

### Phase I-2 — Config, Helm, infrastructure, storage extractors

- Env/settings/Helm propagation, including `SD_MODEL_ID` from `charts/keepsake-sd-api` values → template → image-sd process → image and video loads.
- Workloads, Services, GPU `nvidia.com/gpu`.
- `file://`, volumes, S3 structural keys.
- Missing Helm values → unknown / inferred, never verified.

**Exit:** extractor tests; review PASS.

### Phase I-3 — Cross-repo link, confidence, scrubbing

- Link clients to routes/Services using location keys and overlay context.
- Confidence classes; negative fixtures from the spec.
- Original corpus preserves Foreman `KEEPSAKE_*` deployment unknowns.
- Controlled overlay fixtures for verified Foreman deployment cases.
- Scrubbing tests.

**Exit:** linker tests including overlay vs original corpus; review PASS.

### Phase I-4 — Incremental index

- Same-SHA backfill when runtime schema/facts are missing.
- No-op after successful upgrade.
- Tombstone on edit/delete.
- Relink when only the peer repo changes.
- Index-order independence.
- Report `missing_required_repos` and `freshness_unknown`.

**Exit:** incremental tests; review PASS.

### Phase I-5 — Architecture API

- CLI/API: `architecture runtime` (exact flag spelling chosen here if review agrees: `codeintel architecture --store … runtime`).
- `plan` and `impact` include runtime peers and evidence paths.
- Existing `federation` JSON remains crate-only.
- `source_files_opened: 0`.

**Exit:** API tests; review PASS.

### Phase I-6 — Golden corpus

- Detached checkouts of the four pinned SHAs.
- Assert spec required results 1–11, with original-corpus vs overlay distinction from this plan.
- Narrated-poem stubs remain disconnected.
- Direct video submit/poll extracted from Foreman source even when Foreman chart lacks URL bindings.

**Exit:** corpus test; `cargo test` / clippy / fmt; review PASS.

## Files (expected)

| Path | Change |
|------|--------|
| `src/ids.rs` | New ids and runtime edge types |
| `src/python_parser.rs` | Structured HTTP/route/client extract |
| `src/parser.rs` | IR fields for routes/clients if needed |
| `src/indexer.rs` | Wire extractors; backfill; tombstone runtime facts |
| `src/config_keys.rs` | Structural values, redaction, Helm propagation |
| `src/runtime.rs` (new) | Link, confidence, runtime query |
| `src/architecture.rs` | `runtime()`, plan/impact evidence |
| `src/main.rs` | CLI |
| `tests/` | Unit, negative, incremental, golden corpus |
| `CLAUDE.md` / `README.md` | Agent surface note after API exists |

## Testing strategy

- Unit fixtures per extractor and linker rule.
- Negative fixtures listed in the spec.
- Incremental: backfill, no-op, delete, peer relink, two index orders.
- Golden: detached pinned SHAs; overlay store separate from original corpus.
- Commands: `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo fmt -- --check`.
- Deploy/validation: `make b` from `codeintel/` (Phase D).

## Dependencies

- Sibling `../bindb` path crate (unchanged contract).
- Pinned Git objects available locally for golden tests.
- No new network I/O.

## Out of this plan

SQL/gRPC confirmed edges, System map UI rewrite, live cluster, PR creation.

## Implementation record

| Field | Value |
|-------|--------|
| Branch | `feature/cross-service-architecture-discovery` |
| PR | pending |
| Status | I-6 round 2 fixes submitted for review |
| Deploy | not started |

### I-6 evidence commands

```bash
cd codeintel
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt -- --check
CODEINTEL_GOLDEN_CORPUS=1 cargo test --locked --test golden_corpus -- --nocapture --test-threads=1
```

`tests/golden_corpus.rs` checks out the four pinned SHAs into detached worktrees, indexes them, and asserts required results 1–11. Controlled Foreman overlays are separate stores. A missing pinned object fails coverage. Original-corpus Foreman `KEEPSAKE_*` links stay unverified. Default `cargo test --locked` skips the corpus unless `CODEINTEL_GOLDEN_CORPUS=1`. Ordinary CI keeps an inline worker stub regression and does not require product checkouts. The pinned Foreman narrated-poem files are parsed only in the opt-in corpus. `Cargo.lock` stays on bindb 0.1.2 to match CI pin `40730ea18571f2e1ba8cc9e9c7be635a33351a37`.
