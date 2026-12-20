use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args([
            "-c",
            "user.email=test@example.com",
            "-c",
            "user.name=test",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?} failed");
}

fn sha(dir: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn write_acyclic(root: &Path) {
    fs::write(
        root.join("Cargo.toml"),
        r#"
[workspace]
members = ["alpha", "beta"]
"#,
    )
    .unwrap();
    fs::create_dir_all(root.join("alpha/src")).unwrap();
    fs::write(
        root.join("alpha/Cargo.toml"),
        r#"
[package]
name = "alpha"
version = "0.1.0"
edition = "2021"
[dependencies]
beta = { path = "../beta" }
"#,
    )
    .unwrap();
    fs::write(root.join("alpha/src/lib.rs"), "pub fn a() {}\n").unwrap();
    fs::create_dir_all(root.join("beta/src")).unwrap();
    fs::write(
        root.join("beta/Cargo.toml"),
        r#"
[package]
name = "beta"
version = "0.1.0"
edition = "2021"
"#,
    )
    .unwrap();
    fs::write(root.join("beta/src/lib.rs"), "pub fn b() {}\n").unwrap();
}

fn write_cycle(root: &Path) {
    fs::write(
        root.join("beta/Cargo.toml"),
        r#"
[package]
name = "beta"
version = "0.1.0"
edition = "2021"
[dependencies]
alpha = { path = "../alpha" }
"#,
    )
    .unwrap();
}

fn write_stub(root: &Path, leading_blank_lines: usize) {
    fs::create_dir_all(root.join("svc")).unwrap();
    let mut src = "\n".repeat(leading_blank_lines);
    src.push_str(
        "def run_placeholder_operation():\n    error = \"stub_not_implemented\"\n    return fail_job(error)\n",
    );
    fs::write(root.join("svc/worker.py"), src).unwrap();
}

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_codeintel"))
}

fn run_cli(args: &[&str]) -> (i32, serde_json::Value, String) {
    let out = Command::new(bin()).args(args).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json = serde_json::from_str(&stdout).unwrap_or_else(|_| {
        panic!("cli stdout was not JSON\nstdout={stdout}\nstderr={stderr}");
    });
    (out.status.code().unwrap_or(1), json, stderr)
}

#[test]
fn cli_detects_new_and_resolved_cycles_on_two_commits() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "acyclic"]);
    let sha1 = sha(repo.path());

    write_cycle(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "cycle"]);
    let sha2 = sha(repo.path());

    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "cycle resolved"]);
    let sha3 = sha(repo.path());

    let store = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let report_path = out.path().join("new.json");
    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "enforce",
        "--out",
        report_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 1, "new cycle must fail enforce: {report}");
    assert_eq!(report["repository"], "demo");
    assert_eq!(report["from_sha"], sha1);
    assert_eq!(report["to_sha"], sha2);
    assert_eq!(report["live_coverage"], "complete");
    let new = report["new"].as_array().unwrap();
    assert!(
        new.iter().any(|f| f["class"] == "cycle"),
        "expected new cycle, got {new:?}"
    );
    assert!(report_path.exists());

    let store2 = tempfile::tempdir().unwrap();
    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store2.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha2,
        "--to",
        &sha3,
        "--mode",
        "enforce",
    ]);
    assert_eq!(code, 0, "resolved cycle must pass enforce: {report}");
    let resolved = report["resolved"].as_array().unwrap();
    assert!(
        resolved.iter().any(|f| f["class"] == "cycle"),
        "expected resolved cycle, got {resolved:?}"
    );
}

#[test]
fn cli_line_only_stub_motion_stays_existing() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    write_stub(repo.path(), 0);
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "stub"]);
    let sha1 = sha(repo.path());

    write_stub(repo.path(), 4);
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "stub moved"]);
    let sha2 = sha(repo.path());

    let store = tempfile::tempdir().unwrap();
    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "enforce",
    ]);
    assert_eq!(code, 0, "line-only stub motion must not fail: {report}");
    let existing = report["existing"].as_array().unwrap();
    assert!(
        existing.iter().any(|f| f["class"] == "stub"),
        "stub should stay existing after line move: {report}"
    );
    let new = report["new"].as_array().unwrap();
    assert!(
        !new.iter().any(|f| f["class"] == "stub"),
        "line move must not create a new stub: {new:?}"
    );
}

#[test]
fn cli_missing_peer_is_incomplete_and_does_not_resolve_contracts() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v1"]);
    let sha1 = sha(repo.path());
    fs::write(repo.path().join("README.md"), "two\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v2"]);
    let sha2 = sha(repo.path());

    let store = tempfile::tempdir().unwrap();
    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--peer",
        "ghost=/no/such/codeintel-peer",
        "--mode",
        "enforce",
    ]);
    assert_eq!(code, 1, "missing peer must fail enforce: {report}");
    assert_eq!(report["live_coverage"], "incomplete");
    let reasons = report["live_coverage_reasons"].as_array().unwrap();
    assert!(reasons.iter().any(|r| r == "missing_peer"), "{reasons:?}");
    assert_eq!(report["repository"], "demo");
}

#[test]
fn snapshot_stale_when_indexed_sha_differs() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v1"]);
    let sha1 = sha(repo.path());
    fs::write(repo.path().join("README.md"), "two\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v2"]);
    let sha2 = sha(repo.path());

    let store = tempfile::tempdir().unwrap();
    codeintel::indexer::index(codeintel::indexer::IndexOptions {
        repo_root: repo.path().to_path_buf(),
        store_path: store.path().to_path_buf(),
        name: Some("demo".into()),
    })
    .unwrap();
    let db = codeintel::indexer::open_store(store.path()).unwrap();
    assert!(
        codeintel::regression::snapshot_stale(&db, "demo", &sha1).unwrap(),
        "indexed {sha2} must be stale versus requested {sha1}"
    );
    assert!(!codeintel::regression::snapshot_stale(&db, "demo", &sha2).unwrap());
    db.close().unwrap();
}

fn finding(
    confidence: &str,
    asset: &str,
    producer_line: u32,
    consumer_line: u32,
) -> codeintel::model::StorageFindingRecord {
    codeintel::model::StorageFindingRecord {
        producer_repo: "image-sd".into(),
        consumer_repo: "foreman".into(),
        kind: "incompatible_cross_container".into(),
        detail: "file".into(),
        context: "source".into(),
        confidence: confidence.into(),
        producer_path: "app.py".into(),
        producer_line,
        producer_sha: "aaa".into(),
        consumer_path: "client.py".into(),
        consumer_line,
        consumer_sha: "bbb".into(),
        asset: asset.into(),
        forwarder_repo: String::new(),
        forwarder_path: String::new(),
        forwarder_line: 0,
        forwarder_sha: String::new(),
    }
}

fn hop(method: &str, route: &str, helper: &str, line: u32) -> codeintel::model::RuntimeEdgeRecord {
    codeintel::model::RuntimeEdgeRecord {
        from_repo: "foreman".into(),
        to_repo: "image-sd".into(),
        method: method.into(),
        path_template: route.into(),
        location_key: String::new(),
        location_value: String::new(),
        confidence: "inferred_candidate".into(),
        context: "source".into(),
        alias_chart: String::new(),
        alias_image: String::new(),
        evidence_path: "client.py".into(),
        evidence_line: line,
        evidence_col: 0,
        evidence_sha: "bbb".into(),
        config_repo: String::new(),
        config_path: String::new(),
        config_line: 0,
        config_sha: String::new(),
        helper_function: helper.into(),
        helper_path: "client.py".into(),
        helper_line: line,
        helper_sha: "bbb".into(),
        target_repo: "image-sd".into(),
        target_path: "app.py".into(),
        target_line: 1,
        target_sha: "aaa".into(),
    }
}

#[test]
fn contract_identity_keeps_confidence_route_and_ignores_lines() {
    let inferred = finding("inferred_candidate", "file:///out/panel.png", 4, 2);
    let verified = finding("verified_static", "file:///out/panel.png", 4, 2);
    let media = hop("GET", "/media", "media", 2);
    let export = hop("GET", "/export", "export", 8);
    let moved = finding("inferred_candidate", "file:///out/panel.png", 12, 9);
    let moved_hop = hop("GET", "/media", "media", 9);

    let inferred_id = codeintel::regression::contract_identity(&inferred, Some(&media));
    let verified_id = codeintel::regression::contract_identity(&verified, Some(&media));
    let export_id = codeintel::regression::contract_identity(
        &finding("inferred_candidate", "file:///out/other.png", 8, 8),
        Some(&export),
    );
    let moved_id = codeintel::regression::contract_identity(&moved, Some(&moved_hop));

    assert_ne!(
        inferred_id, verified_id,
        "confidence upgrade must be a new identity"
    );
    assert_ne!(
        inferred_id, export_id,
        "distinct calls in the same files must stay distinct"
    );
    assert_eq!(
        inferred_id, moved_id,
        "line-only movement must keep the same identity"
    );
}

fn write_producer(root: &Path, extra_blank: usize, second_route: bool) {
    let mut src = "\n".repeat(extra_blank);
    src.push_str(
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    return \"ok\"\n@app.get(\"/media\")\ndef media():\n    return \"file:///out/panel.png\"\n",
    );
    if second_route {
        src.push_str(
            "@app.get(\"/export\")\ndef export():\n    return \"file:///out/other.png\"\n",
        );
    }
    fs::write(root.join("app.py"), src).unwrap();
}

fn write_consumer(root: &Path, second_route: bool) {
    let mut src = String::from(
        "import httpx\ndef media():\n    return httpx.get(\"http://image-sd/media\")\n",
    );
    if second_route {
        src.push_str("def export():\n    return httpx.get(\"http://image-sd/export\")\n");
    }
    fs::write(root.join("client.py"), src).unwrap();
}

fn init_repo(root: &Path) {
    git(root, &["init", "-b", "master"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-m", "init"]);
}

#[test]
fn cli_present_peer_and_contract_identity_across_commits() {
    let producer = tempfile::tempdir().unwrap();
    let consumer = tempfile::tempdir().unwrap();
    write_producer(producer.path(), 0, false);
    write_consumer(consumer.path(), false);
    init_repo(producer.path());
    init_repo(consumer.path());
    let sha1 = sha(producer.path());

    write_producer(producer.path(), 3, false);
    git(producer.path(), &["add", "-A"]);
    git(producer.path(), &["commit", "-m", "line move"]);
    let sha2 = sha(producer.path());

    let store = tempfile::tempdir().unwrap();
    let peer = format!("foreman={}", consumer.path().display());
    let (code, report, _) = run_cli(&[
        "regression",
        producer.path().to_str().unwrap(),
        "--store",
        store.path().to_str().unwrap(),
        "--name",
        "image-sd",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--peer",
        &peer,
        "--mode",
        "report",
    ]);
    assert_eq!(
        code, 0,
        "present peer line move must stay report-ok: {report}"
    );
    assert_eq!(report["live_coverage"], "complete");
    assert_eq!(report["peers"][0]["name"], "foreman");
    let existing = report["existing"].as_array().unwrap();
    assert!(
        existing
            .iter()
            .any(|f| f["class"] == "inferred" || f["class"] == "contract"),
        "line-only contract/inferred finding must stay existing: {report}"
    );

    write_producer(producer.path(), 3, true);
    write_consumer(consumer.path(), true);
    git(producer.path(), &["add", "-A"]);
    git(producer.path(), &["commit", "-m", "second handoff"]);
    git(consumer.path(), &["add", "-A"]);
    git(consumer.path(), &["commit", "-m", "second call"]);
    let sha3 = sha(producer.path());
    let peer = format!("foreman={}", consumer.path().display());

    let store2 = tempfile::tempdir().unwrap();
    let (_code, report, _) = run_cli(&[
        "regression",
        producer.path().to_str().unwrap(),
        "--store",
        store2.path().to_str().unwrap(),
        "--name",
        "image-sd",
        "--from",
        &sha2,
        "--to",
        &sha3,
        "--peer",
        &peer,
        "--mode",
        "report",
    ]);
    let new = report["new"].as_array().unwrap();
    let existing = report["existing"].as_array().unwrap();
    let contractish = |f: &serde_json::Value| f["class"] == "inferred" || f["class"] == "contract";
    assert!(
        existing.iter().any(contractish),
        "first handoff must stay existing: {report}"
    );
    assert!(
        new.iter().any(contractish),
        "second distinct handoff must be new: {report}"
    );
}

#[test]
fn cli_forced_index_failure_writes_report_and_cleans_worktrees() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v1"]);
    let sha1 = sha(repo.path());
    fs::write(repo.path().join("README.md"), "two\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v2"]);
    let sha2 = sha(repo.path());

    let store_file = tempfile::NamedTempFile::new().unwrap();
    let out = tempfile::tempdir().unwrap();
    let report_path = out.path().join("fail.json");
    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store_file.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "enforce",
        "--out",
        report_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 1, "forced failure must fail enforce: {report}");
    assert!(report_path.exists(), "failure must still write report JSON");
    assert_eq!(report["live_coverage"], "incomplete");
    let reasons = report["live_coverage_reasons"].as_array().unwrap();
    assert!(
        reasons
            .iter()
            .any(|r| r == "index_failed" || r == "stale_index"),
        "{reasons:?}"
    );
    assert_eq!(report["resolved"].as_array().unwrap().len(), 0);

    let trees = Command::new("git")
        .args(["worktree", "list"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    let listing = String::from_utf8_lossy(&trees.stdout);
    assert!(
        !listing.contains("codeintel-reg-"),
        "worktrees must be cleaned: {listing}"
    );
}

#[test]
fn cli_existing_store_cannot_introduce_unrequested_peers() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "acyclic"]);
    let sha1 = sha(repo.path());
    write_cycle(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "cycle"]);
    let sha2 = sha(repo.path());

    let leftover = tempfile::tempdir().unwrap();
    let ghost = tempfile::tempdir().unwrap();
    git(ghost.path(), &["init", "-b", "master"]);
    write_acyclic(ghost.path());
    write_cycle(ghost.path());
    git(ghost.path(), &["add", "-A"]);
    git(ghost.path(), &["commit", "-m", "ghost cycle"]);
    codeintel::indexer::index(codeintel::indexer::IndexOptions {
        repo_root: ghost.path().to_path_buf(),
        store_path: leftover.path().to_path_buf(),
        name: Some("ghost".into()),
    })
    .unwrap();

    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        leftover.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "enforce",
    ]);
    assert_eq!(code, 1, "new cycle must still fail: {report}");
    assert_eq!(report["live_coverage"], "complete");
    let blob = report.to_string();
    assert!(
        !blob.contains("ghost"),
        "leftover store repo must not leak into the report: {report}"
    );
}

#[test]
fn cli_peer_name_cannot_alias_primary() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-b", "master"]);
    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v1"]);
    let sha1 = sha(repo.path());
    fs::write(repo.path().join("README.md"), "two\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v2"]);
    let sha2 = sha(repo.path());

    let store = tempfile::tempdir().unwrap();
    let peer = format!("demo={}", repo.path().display());
    let (code, report, _) = run_cli(&[
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--peer",
        &peer,
        "--mode",
        "enforce",
    ]);
    assert_eq!(code, 1, "aliased peer must fail enforce: {report}");
    assert_eq!(report["live_coverage"], "incomplete");
    let reasons = report["live_coverage_reasons"].as_array().unwrap();
    assert!(reasons.iter().any(|r| r == "index_failed"), "{reasons:?}");
}
