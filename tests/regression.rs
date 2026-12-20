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
