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
**Developer:** Cursor  
**Independent adversarial reviewer:** ChatGPT (Codex)  
**Issue:** [#67](https://github.com/dpkimball/codeintel/issues/67)  
**PR:** pending Darin authorization  

Git remains the source of truth. bindb is the derived semantic graph. CodeIntel must not make network calls, call an LLM, or store source text or secret values.

## SPIDER status

| Phase | Status | Evidence |
|-------|--------|----------|
| **S — Specify** | in review | This spec; issue #67; awaiting independent reviewer PASS in `codev/reviews/` |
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

On 2026-12-19 the local store contained `foreman`, `image-sd`, `keepsake-media`, and `dpk-infra`. `architecture federation` returned **zero** `cross_repo_deps` involving those four names. The Engineering System map documents the missing hops by hand (`RUNTIME_EDGES`: “Runtime edges codeintel cannot see (Python HTTP, Helm DNS, as-built REST)”), including:

| From | To | Protocol | As-built note |
|------|----|----------|----------------|
| foreman | keepsake-media | http | Animation jobs `POST /jobs` |
| keepsake-media | image-sd | http | In-cluster DNS still `keepsake-sd-api-service` |
| foreman | image-sd | http | Direct `storyboardInferenceUrl` when gateway is skipped |
| foreman | s3 (`dpk-infra`) | s3 | `USE_S3_FOR_PANELS` — `FOREMAN_S3_BUCKET=media` |
| foreman | ollama (`dpk-infra`) | http | `OLLAMA_HOST` / `OLLAMA_BASE_URL` |
| foreman | postgres (`dpk-infra`) | sql | Foreman app DB on `postgres-service` |

Two of the four indexes were stale versus both local HEAD and `origin/master`:

| Repo | Indexed SHA | origin/master | Stale |
|------|-------------|---------------|-------|
| foreman | `f1ed3584bace` | `7960d4d8ad36` | yes |
| image-sd | `6a2397093105` | `6a2397093105` | no |
| keepsake-media | `c556282ea938` | `c556282ea938` | no |
| dpk-infra | `9f0fd82d67c6` | `b70d88e5ea39` | yes |

Each of the four repos reported `crates: 0`. Crate federation cannot recover the table above even after a fresh index.

## Current behavior (as-built)

| Surface | What it stores / returns | Gap |
|---------|--------------------------|-----|
| `PythonParser` | Class and function symbols from line prefixes | No imports, calls, FastAPI routes, httpx/requests clients, or job poll loops |
| `FileIr` | imports, calls, references, impls | Python parse leaves those collections empty |
| `config_keys.rs` | `dpk.toml` dotted keys; Helm/Docker env **names** of length ≥ 8 | No URL values, Service DNS, ports, volume paths, GPU requests, or S3 bucket/endpoint contracts |
| Infra YAML indexing | Doc tokens for search | No Deployment, Service, container, volume, or resource objects |
| `federation` / `Architecture::federation` | Cross-repo crate `DEPENDS_ON` | Empty for Python/Helm service graphs |
| `architecture plan` | File / config / crate / symbol inspect sets | A question such as “how does foreman call image-sd over HTTP?” does not return the HTTP client, route, or Helm Service; system-map guidance is injected by `binder-plan`, not by CodeIntel discovery |
| `architecture summary` | Per-repo indexed SHA | No stale-vs-checkout check; federation does not refuse a stale corpus |
| Agent API | `summary`, `plan`, `impact`, `federation`, … | No runtime / service / storage query |

Existing crate federation for the Rust Binder graph must keep working.

## Desired behavior

After each repository is indexed into the same store, CodeIntel extracts **runtime architecture facts** from Git blobs and links them across repositories. Agents query those facts through Architecture JSON. Query phases open zero source files.

### 1. Cross-service dependency discovery

Extract and link:

- HTTP server endpoints, including FastAPI route decorators and parameterized paths (`/jobs/{id}`).
- HTTP clients using FastAPI test clients only when they are production callers; primary clients are `httpx` and `requests` (sync and async).
- Configurable service locations: constructor arguments, settings fields, and environment variables that supply a base URL or host.
- Asynchronous job submission and polling (`POST` a job, then `GET` status until terminal).

A discovered call records: caller repo, caller evidence path, method, path template or URL expression, configured location key if any, resolved target repo/workload when matching succeeds, and confidence (`resolved` / `unresolved`).

### 2. Configuration intelligence

Record:

- Environment variable names and non-secret structural values (hosts, ports, bucket names, feature flags). Secret-shaped values (keys, tokens, passwords) are stored as `redacted`, never as plaintext.
- Application settings objects that bind those variables.
- Helm values and templates that inject the same keys.
- Propagation: values file → template env → process setting → client base URL.

Report **incompatible configuration usage** when a client’s resolved host/port/path cannot be matched to a Service, container port, or documented peer endpoint in the same store.

### 3. Infrastructure intelligence

From Helm charts and Kubernetes manifests in the indexed trees (including `dpk-infra` and app charts):

- Deployments (and equivalent workload kinds present in-tree) and Services.
- Containers in a workload, images, and ports.
- Workload-to-repository mapping via image name, chart name, or existing node/repo aliases already used by the workspace (`image-sd` ↔ `keepsake-sd-api`).
- GPU and resource requests/limits when declared (`nvidia.com/gpu`, CPU, memory).

Live cluster reads are out of scope. GitOps/Helm in Git is the source.

### 4. Storage contract intelligence

Record:

- Local filesystem paths used as asset roots.
- Shared volumes and mount paths on workloads.
- S3-compatible endpoints, buckets, and path prefixes (structural names only).
- Producers (writers) and consumers (readers) of the same contract.
- **Incompatible cross-container asset transfers**: producer writes path/bucket A, consumer reads path/bucket B, or one side uses a container-local path the other cannot see.

### 5. Architecture intelligence (cross-service federation)

Add an agent query, working name `architecture runtime` (exact CLI spelling is a plan decision), that returns:

- Service nodes (repo, workload, ports).
- Edges for HTTP/gRPC/SQL/S3/volume with evidence.
- Unresolved clients and incompatible contracts.
- Indexed SHA per involved repository and a `stale` flag when the operator supplies checkout paths whose HEAD differs.

`architecture federation` remains the crate graph. Runtime edges must not be stuffed into crate `DEPENDS_ON`.

`primary_source` is `bindb`. `source_files_opened` is `0`.

## Golden corpus (acceptance)

The motivating corpus is the four repositories named in #67. After a **fresh** index of the Git trees under test:

1. Runtime federation includes `foreman` → `keepsake-media` HTTP, including job submission (`POST /jobs` or the parameterized equivalent present in source).
2. Runtime federation includes `keepsake-media` → `image-sd` HTTP, resolving the configured location to the image-sd workload / `keepsake-sd-api` Service DNS when that DNS is declared in indexed Helm.
3. Runtime federation includes `foreman` → `image-sd` HTTP for the direct storyboard inference path when that client exists in the indexed foreman tree.
4. Storage intelligence reports foreman panel/media use of S3-compatible storage (`FOREMAN_S3_BUCKET` / equivalent) and the `dpk-infra` object-store endpoint contract when those keys exist in the indexed trees.
5. Infrastructure intelligence maps the image-sd workload to the `image-sd` repository (Helm/GHCR name `keepsake-sd-api` is an alias, not a second product).
6. If GPU resources are declared on the image-sd workload in indexed Helm, they appear on that workload node.
7. Crate `architecture federation` output for Binder Rust repos is unchanged in kind (still crate `DEPENDS_ON`).

If a golden hop is absent from the Git trees under test, the evaluation records the missing source evidence; it does not invent the edge.

## Acceptance criteria

- [ ] Fresh four-repo index produces a non-empty runtime graph covering golden hops 1–3.
- [ ] HTTP discovery covers FastAPI routes, `httpx`, `requests`, parameterized paths, configurable base URLs, and async job submit/poll, with `repo:path` evidence.
- [ ] Config intelligence records env vars, settings, Helm values/templates, and propagation; secret values are redacted.
- [ ] Incompatible client location vs declared Service/port is reported, not silently dropped.
- [ ] Infrastructure intelligence records workloads, Services, containers, repo mapping, and declared GPU/resources.
- [ ] Storage intelligence records paths, volumes, S3-compatible contracts, producers/consumers, and incompatible transfers.
- [ ] Agent Architecture JSON exposes the runtime graph with `primary_source: bindb` and `source_files_opened: 0`.
- [ ] Last-indexed SHA is visible per repository; the four-repo acceptance run fails if any involved index is stale versus the tree being indexed.
- [ ] Existing crate federation for Rust `DEPENDS_ON` remains available.
- [ ] Automated tests cover extractors and at least one cross-repo link fixture; `cargo test`, clippy `-D warnings`, and `fmt --check` pass.
- [ ] Spec/plan/review/SPIDER table stay linked; PR stays pending until Darin authorizes it.

## Out of scope

- Live Kubernetes API queries, packet capture, or runtime tracing.
- LLM extraction or network calls from CodeIntel.
- bindb WAL, query-IR, or storage-engine changes.
- Replacing the System map UI in the first implementation slice (dashboard consumption is a follow-on once CodeIntel emits the graph).
- rustc/HIR, embeddings, or storing full source.
- Indexing secret values.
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
