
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
