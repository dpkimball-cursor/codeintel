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

fn attach_origin(repo: &Path, origin: &Path) {
    git(origin, &["init", "--bare", "-b", "master"]);
    git(repo, &["remote", "add", "origin", origin.to_str().unwrap()]);
    git(repo, &["push", "-u", "origin", "master"]);
}

fn push_master(repo: &Path) {
    git(repo, &["push", "origin", "master"]);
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

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_codeintel"))
}

fn run_cli(args: &[&str]) -> (i32, serde_json::Value) {
    let out = Command::new(bin()).args(args).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let json = serde_json::from_str(&stdout).unwrap_or_else(|_| {
        panic!("cli stdout was not JSON\nstdout={stdout}\nstderr={stderr}");
    });
    (out.status.code().unwrap_or(1), json)
}

fn baseline_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    files
}

fn load_baseline(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn promote_args<'a>(
    repo: &'a str,
    store: &'a str,
    baseline: &'a str,
    from: &'a str,
    to: &'a str,
) -> Vec<&'a str> {
    vec![
        "regression",
        repo,
        "--store",
        store,
        "--name",
        "demo",
        "--from",
        from,
        "--to",
        to,
        "--mode",
        "report",
        "--baseline-dir",
        baseline,
        "--event",
        "push",
        "--event-sha",
        to,
        "--event-ref",
        "refs/heads/master",
        "--default-branch",
        "master",
        "--analyzer-provenance",
        "trusted_default_branch",
        "--workflow-source",
        "trusted_default_branch",
    ]
}

#[test]
fn first_complete_default_branch_run_creates_baseline_despite_missing_baseline() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let store = tempfile::tempdir().unwrap();
    let baseline = tempfile::tempdir().unwrap();
    let args = promote_args(
        repo.path().to_str().unwrap(),
        store.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha1,
        &sha2,
    );
    let (code, report) = run_cli(&args);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["live_coverage"], "complete");
    assert_eq!(report["promotion"], "promoted");
    let warnings = report["baseline_warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w == "missing_baseline"),
        "first run must warn missing_baseline: {report}"
    );
    let files = baseline_files(baseline.path());
    assert_eq!(files.len(), 1, "{files:?}");
    let object = load_baseline(&files[0]);
    assert_eq!(object["to_sha"], sha2);
    assert_eq!(object["event"], "push");
}

#[test]
fn two_tip_updates_write_immutable_objects_and_select_current_tip() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let baseline = tempfile::tempdir().unwrap();
    let store1 = tempfile::tempdir().unwrap();
    let first = promote_args(
        repo.path().to_str().unwrap(),
        store1.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha1,
        &sha2,
    );
    let (_code, report) = run_cli(&first);
    assert_eq!(report["promotion"], "promoted", "{report}");

    fs::write(repo.path().join("README.md"), "three\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v3"]);
    let sha3 = sha(repo.path());
    push_master(repo.path());

    let store2 = tempfile::tempdir().unwrap();
    let args = promote_args(
        repo.path().to_str().unwrap(),
        store2.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha2,
        &sha3,
    );
    let (_code, report) = run_cli(&args);
    assert_eq!(report["promotion"], "promoted", "{report}");

    let files = baseline_files(baseline.path());
    assert_eq!(
        files.len(),
        2,
        "each tip must keep its own object: {files:?}"
    );
    let selected = codeintel::regression::select_baseline(baseline.path(), "demo", "master", &sha3)
        .unwrap()
        .expect("current tip");
    assert_eq!(selected.to_sha, sha3);
    let older = codeintel::regression::select_baseline(baseline.path(), "demo", "master", &sha2)
        .unwrap()
        .expect("older tip object remains stored");
    assert_eq!(older.to_sha, sha2);
}

#[test]
fn failed_successor_writes_no_object_and_keeps_previous_tip() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let baseline = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let args = promote_args(
        repo.path().to_str().unwrap(),
        store.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha1,
        &sha2,
    );
    let (_code, report) = run_cli(&args);
    assert_eq!(report["promotion"], "promoted", "{report}");
    assert_eq!(baseline_files(baseline.path()).len(), 1);

    write_cycle(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v3 cycle"]);
    let sha3 = sha(repo.path());
    push_master(repo.path());
    let store_file = tempfile::NamedTempFile::new().unwrap();
    let fail_args = [
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store_file.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha2,
        "--to",
        &sha3,
        "--mode",
        "report",
        "--baseline-dir",
        baseline.path().to_str().unwrap(),
        "--event",
        "push",
        "--event-sha",
        &sha3,
        "--event-ref",
        "refs/heads/master",
        "--default-branch",
        "master",
        "--analyzer-provenance",
        "trusted_default_branch",
        "--workflow-source",
        "trusted_default_branch",
    ];
    let (_code, report) = run_cli(&fail_args);
    assert_eq!(report["live_coverage"], "incomplete", "{report}");
    assert_eq!(report["promotion"], "rejected", "{report}");
    assert_eq!(report["repository"], "demo");
    assert_eq!(baseline_files(baseline.path()).len(), 1);
    let kept = load_baseline(&baseline_files(baseline.path())[0]);
    assert_eq!(kept["to_sha"], sha2);
}

#[test]
fn late_retry_of_older_sha_does_not_promote_and_still_reports() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let baseline = tempfile::tempdir().unwrap();
    let store1 = tempfile::tempdir().unwrap();
    let first = promote_args(
        repo.path().to_str().unwrap(),
        store1.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha1,
        &sha2,
    );
    let (_code, report) = run_cli(&first);
    assert_eq!(report["promotion"], "promoted", "{report}");

    fs::write(repo.path().join("README.md"), "three\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "v3"]);
    let sha3 = sha(repo.path());
    push_master(repo.path());

    let store2 = tempfile::tempdir().unwrap();
    let second = promote_args(
        repo.path().to_str().unwrap(),
        store2.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha2,
        &sha3,
    );
    let (_code, report) = run_cli(&second);
    assert_eq!(report["promotion"], "promoted", "{report}");

    let store3 = tempfile::tempdir().unwrap();
    let retry = [
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store3.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "report",
        "--baseline-dir",
        baseline.path().to_str().unwrap(),
        "--event",
        "push",
        "--event-sha",
        &sha2,
        "--event-ref",
        "refs/heads/master",
        "--default-branch",
        "master",
        "--analyzer-provenance",
        "trusted_default_branch",
        "--workflow-source",
        "trusted_default_branch",
        "--fresh-tip",
        &sha2,
    ];
    let (code, report) = run_cli(&retry);
    assert_eq!(
        code, 0,
        "late retry must still emit the live report: {report}"
    );
    assert_eq!(report["from_sha"], sha1);
    assert_eq!(report["to_sha"], sha2);
    assert_eq!(report["live_coverage"], "complete");
    assert_eq!(report["promotion"], "rejected", "{report}");
    let reasons = report["promotion_reasons"].as_array().unwrap();
    assert!(
        reasons.iter().any(|r| r == "not_fresh_tip"),
        "fresh tip lookup must reject the older SHA: {reasons:?}"
    );
    assert_eq!(report["selected_baseline_sha"], sha3);
    let shas: Vec<_> = baseline_files(baseline.path())
        .iter()
        .map(|p| load_baseline(p)["to_sha"].as_str().unwrap().to_string())
        .collect();
    assert!(shas.contains(&sha2));
    assert!(shas.contains(&sha3));
    assert_eq!(shas.len(), 2);
}

#[test]
fn pull_request_and_sha_override_cannot_promote() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let baseline = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let pr = [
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
        "report",
        "--baseline-dir",
        baseline.path().to_str().unwrap(),
        "--event",
        "pull_request",
        "--event-sha",
        &sha2,
        "--event-ref",
        "refs/pull/1/merge",
        "--default-branch",
        "master",
        "--workflow-source",
        "pull_request",
        "--analyzer-provenance",
        "untrusted_pr",
    ];
    let (code, report) = run_cli(&pr);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["promotion"], "rejected", "{report}");
    assert!(baseline_files(baseline.path()).is_empty());

    let store2 = tempfile::tempdir().unwrap();
    let override_args = [
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store2.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "report",
        "--baseline-dir",
        baseline.path().to_str().unwrap(),
        "--event",
        "push",
        "--event-sha",
        &sha2,
        "--event-ref",
        "refs/heads/master",
        "--default-branch",
        "master",
        "--analyzer-provenance",
        "trusted_default_branch",
        "--workflow-source",
        "trusted_default_branch",
        "--sha-override",
    ];
    let (_code, report) = run_cli(&override_args);
    assert_eq!(report["promotion"], "rejected", "{report}");
    let reasons = report["promotion_reasons"].as_array().unwrap();
    assert!(reasons.iter().any(|r| r == "sha_override"), "{reasons:?}");
    assert!(baseline_files(baseline.path()).is_empty());
}

#[test]
fn resolved_cycle_is_absent_from_next_tip_baseline() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let baseline = tempfile::tempdir().unwrap();
    let store1 = tempfile::tempdir().unwrap();
    let first = promote_args(
        repo.path().to_str().unwrap(),
        store1.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha1,
        &sha2,
    );
    let (_code, report) = run_cli(&first);

    write_acyclic(repo.path());
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "-m", "resolved"]);
    let sha3 = sha(repo.path());
    push_master(repo.path());
    assert_eq!(report["promotion"], "promoted", "{report}");
    let cycle_object = load_baseline(&baseline_files(baseline.path())[0]);
    let findings = cycle_object["findings"].as_array().unwrap();
    assert!(
        findings.iter().any(|f| f["class"] == "cycle"),
        "tip with cycle must record it: {cycle_object}"
    );

    let store2 = tempfile::tempdir().unwrap();
    let second = promote_args(
        repo.path().to_str().unwrap(),
        store2.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha2,
        &sha3,
    );
    let (_code, report) = run_cli(&second);
    assert_eq!(report["promotion"], "promoted", "{report}");
    let selected = codeintel::regression::select_baseline(baseline.path(), "demo", "master", &sha3)
        .unwrap()
        .unwrap();
    assert!(
        selected.findings.iter().all(|f| f.class != "cycle"),
        "resolved cycle must be absent from the next tip baseline: {:?}",
        selected.findings
    );
}

#[test]
fn stale_clone_cannot_promote_when_origin_tip_moved() {
    let origin_work = tempfile::tempdir().unwrap();
    git(origin_work.path(), &["init", "-b", "master"]);
    write_acyclic(origin_work.path());
    git(origin_work.path(), &["add", "-A"]);
    git(origin_work.path(), &["commit", "-m", "A"]);
    let sha_a = sha(origin_work.path());
    fs::write(origin_work.path().join("README.md"), "B\n").unwrap();
    git(origin_work.path(), &["add", "-A"]);
    git(origin_work.path(), &["commit", "-m", "B"]);
    let sha_b = sha(origin_work.path());

    let origin = tempfile::tempdir().unwrap();
    attach_origin(origin_work.path(), origin.path());

    let clone = tempfile::tempdir().unwrap();
    git(
        clone.path(),
        &["clone", origin.path().to_str().unwrap(), "repo"],
    );
    let clone_repo = clone.path().join("repo");

    fs::write(origin_work.path().join("README.md"), "C\n").unwrap();
    git(origin_work.path(), &["add", "-A"]);
    git(origin_work.path(), &["commit", "-m", "C"]);
    let sha_c = sha(origin_work.path());
    push_master(origin_work.path());

    let remote_tip = Command::new("git")
        .args([
            "ls-remote",
            origin.path().to_str().unwrap(),
            "refs/heads/master",
        ])
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&remote_tip.stdout);
    assert!(listed.starts_with(&sha_c), "{listed}");

    let store = tempfile::tempdir().unwrap();
    let baseline = tempfile::tempdir().unwrap();
    let args = promote_args(
        clone_repo.to_str().unwrap(),
        store.path().to_str().unwrap(),
        baseline.path().to_str().unwrap(),
        &sha_a,
        &sha_b,
    );
    let (code, report) = run_cli(&args);
    assert_eq!(code, 0, "stale clone must still emit live JSON: {report}");
    assert_eq!(report["from_sha"], sha_a);
    assert_eq!(report["to_sha"], sha_b);
    assert_eq!(report["live_coverage"], "complete");
    assert_eq!(report["promotion"], "rejected", "{report}");
    let reasons = report["promotion_reasons"].as_array().unwrap();
    assert!(
        reasons.iter().any(|r| r == "not_fresh_tip"),
        "ls-remote tip C must reject B: {reasons:?}"
    );
    assert!(baseline_files(baseline.path()).is_empty());
}

#[test]
fn missing_event_context_and_non_default_push_cannot_promote() {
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
    let origin = tempfile::tempdir().unwrap();
    attach_origin(repo.path(), origin.path());

    let store = tempfile::tempdir().unwrap();
    let baseline = tempfile::tempdir().unwrap();
    let missing = [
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
        "report",
        "--baseline-dir",
        baseline.path().to_str().unwrap(),
    ];
    let (code, report) = run_cli(&missing);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["live_coverage"], "complete");
    assert_eq!(report["promotion"], "rejected", "{report}");
    let reasons = report["promotion_reasons"].as_array().unwrap();
    assert!(
        reasons.iter().any(|r| r == "missing_event_context"),
        "{reasons:?}"
    );
    assert!(baseline_files(baseline.path()).is_empty());

    let store2 = tempfile::tempdir().unwrap();
    let feature = [
        "regression",
        repo.path().to_str().unwrap(),
        "--store",
        store2.path().to_str().unwrap(),
        "--name",
        "demo",
        "--from",
        &sha1,
        "--to",
        &sha2,
        "--mode",
        "report",
        "--baseline-dir",
        baseline.path().to_str().unwrap(),
        "--event",
        "push",
        "--event-sha",
        &sha2,
        "--event-ref",
        "refs/heads/feature",
        "--default-branch",
        "master",
        "--analyzer-provenance",
        "trusted_default_branch",
        "--workflow-source",
        "trusted_default_branch",
    ];
    let (_code, report) = run_cli(&feature);
    assert_eq!(report["promotion"], "rejected", "{report}");
    let reasons = report["promotion_reasons"].as_array().unwrap();
    assert!(
        reasons.iter().any(|r| r == "event_ref_mismatch"),
        "{reasons:?}"
    );
    assert!(baseline_files(baseline.path()).is_empty());
}
