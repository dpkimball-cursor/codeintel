---
title: Architecture regression Action
description: Direct uses of the CodeIntel architecture regression GitHub Action.
category: examples
---

# Architecture regression Action

Compare architecture findings across two Git SHAs with the composite action at the CodeIntel repo root.

```yaml
permissions:
  contents: read

jobs:
  architecture-regression:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
        with:
          fetch-depth: 0
      - uses: dtolnay/rust-toolchain@b725eda525362e7cf34af9a7243cac1e3f01a7ec # stable
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
        with:
          repository: dpkimball/bindb
          ref: 40730ea18571f2e1ba8cc9e9c7be635a33351a37
          path: bindb
          persist-credentials: false
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
        with:
          repository: dpkimball/codeintel
          path: codeintel
      - name: Build analyzer
        working-directory: codeintel
        run: cargo build --locked --release
      - uses: ./codeintel
        with:
          repo: .
          name: my-repo
          mode: report
          codeintel-bin: codeintel/target/release/codeintel
```

The action derives event name, event SHA, event ref, and default branch from the workflow environment. Pull requests compare the base SHA to the revision actually checked out: the PR head when `HEAD` matches the head SHA, or the merge commit when `HEAD` matches `GITHUB_SHA`. Pushes use `GITHUB_SHA`. `workflow_dispatch` uses `HEAD~1` and `HEAD` unless `from` / `to` are supplied.

Analyzer provenance is an explicit input. `enforce` refuses an untrusted analyzer after the summary and artifact upload. Any explicit `from` / `to` override disables promotion, even when the value equals the event SHA.

Default mode is `report`. `enforce` writes the job summary and uploads `architecture-regression-report` before the failing exit.

The sample consumer is `.github/workflows/architecture-regression-sample.yml`. It is `workflow_dispatch` only and supplies a real `HEAD~1` / `HEAD` pair.

The CodeIntel pilot is `.github/workflows/architecture-regression.yml`. It runs on `pull_request` and `push` to `master` in report-only mode on `ubuntu-latest`, matching `ci.yml`. Fork pull requests must not be scheduled onto `product-ci`. The job fetches both comparison SHAs, restores the baseline object for the fresh default-branch tip, and saves only after a successful `master` promotion. The shared dpk-ci workflow pins the reviewed analyzer, skips fork pull requests before `product-ci`, and repeats that gate in the Foreman example at `docs/examples/architecture-regression-foreman.yml`.
