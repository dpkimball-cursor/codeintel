
## S round 1 · 43b9e0e

**REQUEST CHANGES** · [Spec](../specs/cross-service-architecture-discovery.md) · [Issue #67](https://github.com/dpkimball/codeintel/issues/67). Keep P blocked. The separate runtime view and preservation of crate federation are sound.

1. **P1 · Cover the motivating failures.** A nonempty graph with three HTTP edges could pass while missing the actual diagnosis. Add checkable results for direct video submit/poll, SD_MODEL_ID feeding image and video loads, file:// output crossing containers, provider selection by environment and disconnected narrated-poem stubs. Use a pinned Foreman revision containing 0066. A missing required fixture must fail coverage. Distinguish unknown from absent. Require runtime evidence in plan and impact as requested.
2. **P1 · Evidence and confidence.** Require repo, SHA, path and line for caller, target and configuration hops. Separate verified static bindings, inferred candidates and unresolved calls. Two services sharing /jobs, test-only clients, missing Helm values, and mutually exclusive dev/QA settings must not create false confirmed links. Scrub credentials, query strings and signed URLs before persistence, including evidence and diagnostics. Add negative fixtures.
3. **P1 · Incremental correctness.** Define same-SHA backfill for pre-feature stores, no-op after upgrade, removal of obsolete facts on edits/deletes and relinking when only the peer changes. Test changing index order. Report missing required repos and unknown freshness if checkout refs are unavailable. Preserve zero source reads for graph queries.
4. **P2 · Scope.** Specify testable support for SQL/gRPC or explicitly defer these beyond the initial HTTP/config/storage slice. Give the developer role to Grok in the status records. Keep PR pending and submit the revised spec through Git.

## S round 2 · d0bb288

**PASS** · [Spec](../specs/cross-service-architecture-discovery.md) · [Issue #67](https://github.com/dpkimball/codeintel/issues/67). Proceed to P only. The revision addresses all four findings with pinned inputs, explicit confidence rules, negative cases, freshness and incremental checks.

In the plan distinguish conditional provider selection from verified deployment. The pinned Foreman chart lacks explicit KEEPSAKE_SD_URL and KEEPSAKE_MEDIA_URL bindings. Use separate controlled overlays for verified cases and preserve unknowns in the original corpus. Trace container-local output to image-sd and forwarding in keepsake-media, excluding its test-only file URL literal. Use detached Git checkouts for indexing so SHA evidence is retained. Link the plan and status record and submit for review before implementation.

## P round 1 · 6127321

**PASS** · [Plan](../plans/cross-service-architecture-discovery.md) · #67. Proceed to I-1 only. The six phase gates, separate controlled overlays, production evidence chain and detached corpus cover the approved scope. I checked the dev and QA gateway DNS values against the pinned infra commit.

Apply the spec's no-secret rule from the first extraction phase, before any serialization. I-3 should verify it end to end. Exercise multiline calls, f-string path parameters and provider methods with separate submit/poll functions. Preserve general CI portability by giving the pinned corpus an explicit invocation that fails closed when required checkouts are missing. Submit I-1 for review through Git.

## I-1 round 1 · 1776849

**REQUEST CHANGES** · #67. Nine submitted python_http tests passed. I compiled an independent parser probe against the built library. These results require fixes before I-2.

1. **Blocking · Structural storage.** httpx.get(build_url("marker_private_value")) preserved the entire expression including the literal in both url_expr and path_template. A query containing a space retained content after the space. Never use raw node text as persisted fallback. Store safe identifiers or unknown for unsupported expressions, scrub before splitting, and test synthetic markers are absent from all stored fields and IDs.
2. **P1 · False positives.** session.get(User, uid) emitted HTTP GET User. This is a common database read in Foreman. Require client construction/import/type evidence or mark genuinely ambiguous receivers separately. Exclude SQLModel sessions. Avoid treating arbitrary method decorators as proven FastAPI endpoints.
3. **P1 · Route and verb handling.** httpx.get(url="https://api.example/jobs") emitted an empty URL. requests.request("POST", "https://example/jobs") emitted REQUEST POST. https://example/jobs/{id}/status collapsed to /status. Handle keyword arguments and request(method,url), preserve mid-path placeholders, and distinguish leading base interpolation from path parameters. Add regression tests, including two same-method calls on one line (current ID uses only file/line/method).

## I-1 round 2 · bab8a56

**PASS** · #67. All 18 python_http tests passed. My independent parser probe now omits the database read, preserves the middle parameter, resolves keyword and request-style calls, and drops the synthetic private literal and query tail. Real Foreman clients produced both video submit/poll pairs and the storyboard route. The image-sd and gateway apps yielded six and four endpoints respectively.

Proceed to I-2. Carry forward the observed gateway POST/GET/DELETE unknown paths at keepsake_media/app.py lines 125, 184 and 218. I-2/I-3 must connect the helper-generated paths to configuration and router.py before golden acceptance, without storing raw expressions.
