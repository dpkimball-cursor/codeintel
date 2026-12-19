---
title: Cross-service architecture discovery
description: >-
  Discover runtime communication, configuration, infrastructure, and storage
  contracts across repositories so agents can reason about distributed
  application architecture from bindb.
status: draft
github_issue: https://github.com/dpkimball/codeintel/issues/67
category: specs
spec_id: cross-service-architecture-discovery
implementation:
  repos:
    - https://github.com/dpkimball/codeintel
  branches:
    - feature/cross-service-architecture-discovery
  prs: []
---

# Cross-service architecture discovery

**Product owner:** Darin  
**Developer:** Grok  
**Independent adversarial reviewer:** ChatGPT (Codex)  
**Issue:** [#67](https://github.com/dpkimball/codeintel/issues/67)  
**PR:** pending Darin authorization  

Git remains the source of truth. bindb is the derived semantic graph. CodeIntel must not make network calls, call an LLM, or store source text or secret values.

## SPIDER status

| Phase | Status | Evidence |
|-------|--------|----------|
| **S — Specify** | in review (round 2) | Revised spec after S round 1 `REQUEST CHANGES`; awaiting independent reviewer PASS in `codev/reviews/` |
| **P — Plan** | blocked | Starts only after spec PASS |
| **I — Implement** | blocked | One approved phase at a time after plan PASS |
| **D — Deploy** | blocked | `make b` in `codeintel/` after implementation; record outcome |
| **E — Evaluate** | blocked | Independent evaluation against this spec |
| **R — Retro** | blocked | Lessons, remaining work, traceability; issue stays open until AC met |
| **PR** | pending | Do not open or merge without Darin authorization |

Reviewer findings are expected under `codev/reviews/`. Silence is not PASS.

## Problem

CodeIntel today answers “which crate depends on which crate?” across repositories in one store. It does not answer “which service calls which service, through which URL, sharing which volume or bucket, on which workload?”

Federation (`src/federation.rs`) writes `DEPENDS_ON` only when a crate’s declared dependency **name** matches a crate indexed under another repo prefix. Matching is name-based. Repositories with `crates: 0` cannot participate.

On 2026-12-19 the local store contained `foreman`, `image-sd`, `keepsake-media`, and `dpk-infra`. `architecture federation` returned **zero** `cross_repo_deps` involving those four names. The Engineering System map documents some missing hops by hand (`RUNTIME_EDGES`: “Runtime edges codeintel cannot see (Python HTTP, Helm DNS, as-built REST)”). A nonempty three-edge HTTP sketch is not enough: the motivating diagnosis also includes direct video submit/poll, a shared `SD_MODEL_ID` feeding both image and video loads, `file://` outputs that cannot cross containers, environment-selected providers, and narrated-poem workers that are still disconnected stubs.

Two of the four indexes were stale versus both local HEAD and `origin/master`:

| Repo | Indexed SHA | Compared ref | Stale |
|------|-------------|--------------|-------|
| foreman | `f1ed3584bace` | local `995121e6c2cb` / `origin/master` `7960d4d8ad36` | yes |
| image-sd | `6a2397093105` | `origin/master` `6a2397093105` | no |
| keepsake-media | `c556282ea938` | `origin/master` `c556282ea938` | no |
| dpk-infra | `9f0fd82d67c6` | local `09c5cf29fc04` / `origin/master` `b70d88e5ea39` | yes |

Each of the four repos reported `crates: 0`. Crate federation cannot recover the runtime graph even after a fresh index.

## Current behavior (as-built)

| Surface | What it stores / returns | Gap |
|---------|--------------------------|-----|
| `PythonParser` | Class and function symbols from line prefixes | No imports, calls, FastAPI routes, httpx/requests clients, or job poll loops |
| `FileIr` | imports, calls, references, impls | Python parse leaves those collections empty |
| `config_keys.rs` | `dpk.toml` dotted keys; Helm/Docker env **names** of length ≥ 8 | No URL values, Service DNS, ports, volume paths, GPU requests, or S3 bucket/endpoint contracts |
| Infra YAML indexing | Doc tokens for search | No Deployment, Service, container, volume, or resource objects |
| `federation` / `Architecture::federation` | Cross-repo crate `DEPENDS_ON` | Empty for Python/Helm service graphs |
| `architecture plan` / `impact` | File / config / crate / symbol inspect sets | Runtime callers, routes, and Helm Services are absent; `binder-plan` injects system-map guidance that CodeIntel itself did not discover |
| `architecture summary` | Per-repo indexed SHA | No stale-vs-checkout check; missing checkout refs are not reported as unknown freshness |
| Index skip | Same Git SHA → `skipped: true` | A store indexed before this feature would skip forever and never backfill runtime facts |
| Agent API | `summary`, `plan`, `impact`, `federation`, … | No runtime / service / storage query |

Existing crate federation for the Rust Binder graph must keep working.

## Desired behavior

After each repository is indexed into the same store, CodeIntel extracts **runtime architecture facts** from Git blobs and links them across repositories. Agents query those facts through Architecture JSON, including `plan` and `impact`. Query phases open zero source files.

Unknown is not absent. If a required repository, Helm values overlay, or checkout ref is missing, the result says `unknown` / `missing_required_repo` / `freshness_unknown`. It does not report “no dependency.”

### Confidence classes

Every runtime edge or contract finding carries one of:

| Class | Meaning |
|-------|---------|
| `verified_static` | Caller, location key, and target bind through static source/Helm evidence in the indexed SHAs |
| `inferred_candidate` | Names or path templates match, but a required binding (env value, Helm overlay, Service) is missing or ambiguous |
| `unresolved` | A client or route was found and no target could be bound |

Only `verified_static` counts as a confirmed cross-service link. Shared path templates alone (`/jobs` on two services) stay `inferred_candidate` or `unresolved`.

### Evidence

Every caller hop, target hop, and configuration hop records:

- `repo`
- `sha` (indexed Git SHA)
- `path`
- `line` (1-based start line of the evidence site)

Diagnostics and stored evidence scrub credentials, query strings, userinfo, and signed-URL parameters before persistence. Secret-shaped values are stored as `redacted`.

### 1. Cross-service dependency discovery

Extract and link:

- HTTP server endpoints, including FastAPI route decorators and parameterized paths (`/jobs/{job_id}`, `/v1/video/jobs/{job_id}`).
- HTTP clients: production `httpx` and `requests` (sync and async). Test-only clients (`TestClient`, pytest fixtures, `respx` mocks) are recorded as test evidence and **must not** create confirmed production links.
- Configurable service locations: constructor arguments, settings fields, and environment variables that supply a base URL or host.
- Asynchronous job submission and polling (`POST` a job, then `GET` status until terminal).
- Environment-selected providers, including mutually exclusive settings (direct URL vs gateway URL vs demo/stub).

A discovered call records method, path template or URL expression, configured location key if any, resolved target repo/workload when matching succeeds, confidence class, and the evidence tuple above.

### 2. Configuration intelligence

Record:

- Environment variable names and non-secret structural values (hosts, ports, bucket names, model ids, feature flags).
- Application settings objects that bind those variables.
- Helm values and templates that inject the same keys.
- Propagation: values file → template env → process setting → client base URL or model load.

When Helm values required to bind a client are missing, the hop is `inferred_candidate` or `unknown`, never `verified_static`.

Mutually exclusive overlays (for example `values-dev.yaml` vs `values-qa.yaml`, or `KEEPSAKE_SD_URL` set vs `KEEPSAKE_MEDIA_URL` set) are separate configuration contexts. A link confirmed in one context must not be copied into the other as confirmed.

Report **incompatible configuration usage** when a client’s resolved host/port/path cannot be matched to a Service, container port, or documented peer endpoint in the same store and context.

### 3. Infrastructure intelligence

From Helm charts and Kubernetes manifests in the indexed trees (including `dpk-infra` and app charts):

- Deployments (and equivalent workload kinds present in-tree) and Services.
- Containers in a workload, images, and ports.
- Workload-to-repository mapping via image name, chart name, or existing aliases (`image-sd` ↔ `keepsake-sd-api`).
- GPU and resource requests/limits when declared (`nvidia.com/gpu`, CPU, memory).

Live cluster reads are out of scope. GitOps/Helm in Git is the source.

### 4. Storage contract intelligence

Record:

- Local filesystem paths used as asset roots.
- Shared volumes and mount paths on workloads.
- S3-compatible endpoints, buckets, and path prefixes (structural names only).
- `file://` media URLs and container-local output directories.
- Producers (writers) and consumers (readers) of the same contract.
- **Incompatible cross-container asset transfers**: producer returns `file://` or a container-local path the consumer cannot see; producer writes path/bucket A, consumer reads path/bucket B.

### 5. Architecture intelligence (cross-service federation)

Add an agent query, working name `architecture runtime` (exact CLI spelling is a plan decision), that returns:

- Service nodes (repo, workload, ports).
- Edges for HTTP with evidence and confidence.
- Unresolved clients, incompatible contracts, disconnected stubs, and configuration contexts.
- Indexed SHA per involved repository.
- Freshness: `fresh`, `stale`, or `freshness_unknown` when checkout refs are unavailable.
- `missing_required_repos` when a corpus repo is not in the store.

`architecture federation` remains the crate graph. Runtime edges must not be stuffed into crate `DEPENDS_ON`.

`architecture plan` and `architecture impact` include runtime evidence when the request or target touches a discovered service, route, config key, or storage contract: peer repos, evidence paths, and confidence. Inspect sets stay `repo:path`. Graph queries keep `source_files_opened: 0`.

### 6. Incremental correctness

- **Same-SHA backfill.** If a repo’s bookmark SHA equals HEAD but runtime facts for this feature are missing (pre-feature store), index extracts and writes them. It does not return a no-op skip.
- **No-op after upgrade.** After a successful backfill or full extract, a second index of the same SHA with facts already present is a no-op for those facts.
- **Edits and deletes.** Changing or deleting a source/Helm file removes obsolete facts derived from that file and writes the new ones.
- **Peer-only change.** Reindexing repo B relinks edges whose target lives in B even when repo A’s SHA did not change.
- **Index order.** Linking results for the golden corpus are the same if the four repos are indexed in any order.
- **Missing inputs.** Required corpus repos absent from the store are listed. Freshness is `freshness_unknown` when checkout refs cannot be read. Neither case is reported as “no runtime dependency.”

## SQL and gRPC (deferred)

SQL (`FOREMAN_DB_URL`, postgres) and gRPC (`DPK_GRPC_TARGET` and similar) are **out of the first implementation slice**. Config intelligence may still record those env **names** as configuration keys. Confirmed SQL/gRPC service edges are a follow-on and are not acceptance criteria for #67. HTTP, configuration, infrastructure, and storage in this spec are in scope.

## Golden corpus (acceptance)

Pin these Git SHAs. Evaluation uses `git archive` / detached checkouts of these revisions, not floating branch HEADs.

| Repo | SHA | Why |
|------|-----|-----|
| foreman | `995121e6c2cb6b3877a5f2265137233fc0841ea9` | Contains spec 0066 narrated-poems and the animation HTTP clients |
| image-sd | `6a23970931053c534953214823bb8e4284232393` | FastAPI image + `/v1/video/jobs`; `SD_MODEL_ID` |
| keepsake-media | `c556282ea938065182ca0eed667abf788deb7999` | Gateway `POST /jobs` + poll; `file://` media_url contract |
| dpk-infra | `b70d88e5ea39d48799a72595a47fa1dd68a000e3` | Helm for `keepsake-sd-api`, `keepsake-media`, GPU |

If a pinned object is missing from the local Git checkout, coverage **fails**. Tests must not substitute a different revision silently.

### Required checkable results

After a fresh index of the pinned trees into one store:

1. **Gateway video submit/poll.** `foreman` `KeepsakeMediaClient` → `keepsake-media` `POST /jobs` and `GET /jobs/{job_id}` when `KEEPSAKE_MEDIA_URL` is the selected provider (`backend/app/services/animation/keepsake_media_client.py`, `provider.py`). Confidence `verified_static` only in the configuration context where `KEEPSAKE_SD_URL` is empty and `KEEPSAKE_MEDIA_URL` is set.
2. **Direct video submit/poll.** `foreman` `KeepsakeSDClient` → `image-sd` `POST /v1/video/jobs` and `GET /v1/video/jobs/{job_id}` when `KEEPSAKE_SD_URL` is set (`keepsake_sd_client.py`, `image-sd` `server/app.py`). This hop is absent from a three-edge gateway-only sketch and is required.
3. **Gateway to inference.** `keepsake-media` → `image-sd` HTTP for video (`KEEPSAKE_SD_URL`, `POST /v1/video/jobs`) and image (`POST /v1/image/generate-panel`), resolving to the `keepsake-sd-api` Service when that Helm is in the pinned `dpk-infra` tree.
4. **Storyboard image path.** `foreman` → `image-sd` HTTP for storyboard inference when `STORYBOARD_INFERENCE_URL` is set.
5. **`SD_MODEL_ID` feeds image and video loads.** Config/runtime output shows `SD_MODEL_ID` (Helm `sdModelId` → container env → `image-sd` process) feeding both image generation and video job execution (`app.py` passes `_MODEL_ID` into panel options and `video_job_runner.run_job`). Record that image and video currently share this one identifier.
6. **`file://` output crossing containers.** Storage intelligence reports image-sd / keepsake-media `file://` (or container-local) media URLs as incompatible with a consumer in another container unless a shared volume or S3 contract is also present. Absence of that shared contract is a finding, not a silent success.
7. **Provider selection by environment.** `get_animation_provider` priority `KEEPSAKE_SD_URL` → `KEEPSAKE_MEDIA_URL` → demo is represented as mutually exclusive contexts. Demo/stub is not linked as a confirmed call to keepsake-media or image-sd.
8. **Disconnected narrated-poem stubs.** On the pinned foreman SHA, narrated-poem stub operations (`narrated_poems_worker._run_stub_operation`, `ENABLE_STUB_PROVIDERS`) are reported as disconnected from the image/video providers. They must not appear as confirmed HTTP edges to `keepsake-media` or `image-sd`.
9. **GPU.** The pinned `dpk-infra` `keepsake-sd-api` QA values declare `nvidia.com/gpu: 1`; that resource appears on the image-sd workload node.
10. **S3 when declared.** If the pinned trees declare `USE_S3_FOR_PANELS` / `FOREMAN_S3_BUCKET` / equivalent, storage intelligence records the contract. If undeclared in those SHAs, the result is `unknown` or `absent` with evidence, not an invented bucket.
11. **Crate federation.** `architecture federation` for Binder Rust repos remains crate `DEPENDS_ON`.

A missing required fixture or pinned SHA **fails coverage**. Unknown is distinct from absent.

### Negative fixtures (must not confirm)

Automated tests include at least:

- Two services that both expose `/jobs` without a matching configured location → no `verified_static` link.
- Test-only clients / mocks → no confirmed production edge.
- Client URL present, Helm values overlay missing → not `verified_static`.
- Dev overlay vs QA overlay with different hosts → no cross-context confirmed link.
- Stored evidence containing `X-API-Key`, password userinfo, query tokens, or signed-URL parameters → persisted form is scrubbed.

## Acceptance criteria

- [ ] Pinned four-repo corpus produces the required checkable results 1–11; missing fixture/SHA fails coverage.
- [ ] Direct video submit/poll, gateway submit/poll, `SD_MODEL_ID` image+video feed, `file://` cross-container finding, env provider selection, and disconnected narrated-poem stubs are all present as specified.
- [ ] HTTP discovery covers FastAPI routes, `httpx`, `requests`, parameterized paths, configurable base URLs, and async job submit/poll, with repo/SHA/path/line evidence.
- [ ] Confidence is `verified_static`, `inferred_candidate`, or `unresolved`; only the first counts as confirmed.
- [ ] Negative fixtures do not create false confirmed links; secrets, query strings, and signed URLs are scrubbed in store and diagnostics.
- [ ] Config intelligence records env vars, settings, Helm values/templates, propagation, and mutually exclusive contexts.
- [ ] Infrastructure intelligence records workloads, Services, containers, repo mapping, and declared GPU/resources.
- [ ] Storage intelligence records paths, volumes, S3-compatible contracts, `file://` outputs, producers/consumers, and incompatible transfers.
- [ ] `architecture runtime` (or the planned equivalent), `plan`, and `impact` expose runtime evidence with `primary_source: bindb` and `source_files_opened: 0`.
- [ ] Same-SHA backfill, post-upgrade no-op, delete/edit tombstones, peer-only relink, and index-order independence are tested.
- [ ] Missing required repos and unavailable checkout refs are reported as missing/unknown, not as empty architecture.
- [ ] SQL and gRPC confirmed edges are deferred; HTTP/config/infra/storage in this spec are not.
- [ ] Existing crate federation for Rust `DEPENDS_ON` remains available.
- [ ] `cargo test`, clippy `-D warnings`, and `fmt --check` pass.
- [ ] Spec/plan/review/SPIDER table stay linked; developer is recorded as Grok; PR stays pending until Darin authorizes it.

## Out of scope

- Live Kubernetes API queries, packet capture, or runtime tracing.
- LLM extraction or network calls from CodeIntel.
- bindb WAL, query-IR, or storage-engine changes.
- Confirmed SQL and gRPC service edges (deferred; see above).
- Replacing the System map UI in the first implementation slice.
- rustc/HIR, embeddings, or storing full source.
- Indexing secret values, raw query strings, or signed URLs.
- Opening a PR or merging without Darin.

## Constraints

- New languages still implement `LanguageParser` and wire through `indexer.rs`. HTTP/route extraction for Python belongs in the Python plugin (or a dedicated extractor called from the indexer), not inside `rust_parser.rs`.
- New edge types and object ids are declared in `ids.rs`; actor `codeintel`; scheme `code://`.
- Do not log file contents.
- Implementation proceeds one approved plan phase at a time after independent review PASS.
- Do not self-approve. Do not advance on silence.

## Traceability

| Artifact | Location |
|----------|----------|
| Issue | https://github.com/dpkimball/codeintel/issues/67 |
| Spec | `codev/specs/cross-service-architecture-discovery.md` |
| Plan | `codev/plans/cross-service-architecture-discovery.md` (after spec PASS) |
| Reviews | `codev/reviews/` |
| Branch | `feature/cross-service-architecture-discovery` |
| PR | pending |
| Prior crate federation | `docs/specs/cross-repository.md` (POC #7) |
| Related SHA visibility | https://github.com/dpkimball/codeintel/issues/40 |
| Motivating Foreman spec | foreman `codev/specs/0066-narrated-poems.md` at pinned SHA |
