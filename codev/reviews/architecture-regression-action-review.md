
## S round 1 · 779a8a6 · Codex

**REQUEST CHANGES** · Hold P. Scope and issue linkage are sound. Resolve three ambiguous contracts.

1. [GitHub cache entries](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching) cannot be overwritten under one fixed key. Define immutable per-revision storage, trusted selection and out-of-order run handling. An older run finishing late, a PR-scope cache or a SHA override must never promote itself. Require the event's actual default branch tip for promotion. Test two updates, a failed update and a late retry.
2. Separate missing_baseline and analyzer_version_changed warnings from incomplete live coverage when both SHAs were reindexed. Otherwise the first baseline cannot be created. Distinguish a missing peer from a present but inferred edge. Don't classify unavailable peer findings as resolved. Specify evidence upload before final enforcement exit.
3. Contract identity currently collapses distinct endpoints or assets with the same scheme, repos, context and confidence. Include stable logical operation/route and producer/consumer identifiers. Test adding a second distinct incompatible handoff while the first remains and moving only a line. Require the same trusted analyzer and peer revisions for both sides. Never use PR-controlled analyzer code for an authoritative enforcement verdict.
