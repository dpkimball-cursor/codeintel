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

#[test]
fn action_script_writes_summary_and_report_from_workflow_event() {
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
    git(origin.path(), &["init", "--bare", "-b", "master"]);
    git(
        repo.path(),
        &["remote", "add", "origin", origin.path().to_str().unwrap()],
    );
    git(repo.path(), &["push", "-u", "origin", "master"]);

    let event = tempfile::NamedTempFile::new().unwrap();
    fs::write(
        event.path(),
        format!(
            r#"{{"before":"{sha1}","after":"{sha2}","repository":{{"default_branch":"master"}}}}"#
        ),
    )
    .unwrap();
    let work = tempfile::tempdir().unwrap();
    let report = work.path().join("architecture-regression-report.json");
    let summary = work.path().join("summary.md");
    let status = work.path().join("status");
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/architecture-regression-action.sh");

    let out = Command::new("bash")
        .arg(&script)
        .env("CODEINTEL_BIN", env!("CARGO_BIN_EXE_codeintel"))
        .env("INPUT_REPO", repo.path())
        .env("INPUT_NAME", "demo")
        .env("INPUT_STORE", work.path().join("store"))
        .env("INPUT_BASELINE_DIR", work.path().join("baselines"))
        .env("INPUT_MODE", "enforce")
        .env("INPUT_REPORT", &report)
        .env("INPUT_STATUS_FILE", &status)
        .env("GITHUB_EVENT_PATH", event.path())
        .env("GITHUB_EVENT_NAME", "push")
        .env("GITHUB_SHA", &sha2)
        .env("GITHUB_REF", "refs/heads/master")
        .env("GITHUB_STEP_SUMMARY", &summary)
        .env("INPUT_ANALYZER_PROVENANCE", "trusted_default_branch")
        .env("RUNNER_TEMP", work.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "script must defer enforce exit\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        report.exists(),
        "JSON report must exist before enforce exit"
    );
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(json["from_sha"], sha1);
    assert_eq!(json["to_sha"], sha2);
    assert!(
        json["new"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["class"] == "cycle"),
        "{json}"
    );
    let summary_text = fs::read_to_string(&summary).unwrap();
    assert!(
        summary_text.contains("Architecture regression"),
        "{summary_text}"
    );
    assert!(
        summary_text.contains("architecture-regression-report"),
        "{summary_text}"
    );
    assert!(summary_text.contains("cycle"), "{summary_text}");
    assert_eq!(fs::read_to_string(&status).unwrap().trim(), "1");
    assert_eq!(json["analyzer_provenance"], "trusted_default_branch");
    assert_eq!(json["comparison_target"], "push");
}

fn fixture_repo() -> (tempfile::TempDir, tempfile::TempDir, String, String) {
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
    git(origin.path(), &["init", "--bare", "-b", "master"]);
    git(
        repo.path(),
        &["remote", "add", "origin", origin.path().to_str().unwrap()],
    );
    git(repo.path(), &["push", "-u", "origin", "master"]);
    (repo, origin, sha1, sha2)
}

fn run_action(
    repo: &Path,
    work: &Path,
    event_name: &str,
    event_json: &str,
    github_sha: &str,
    github_ref: &str,
    extra: &[(&str, &str)],
) -> (serde_json::Value, String, String) {
    let event = work.join("event.json");
    fs::write(&event, event_json).unwrap();
    let report = work.join("architecture-regression-report.json");
    let summary = work.join("summary.md");
    let status = work.join("status");
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/architecture-regression-action.sh");
    let mut cmd = Command::new("bash");
    cmd.arg(&script)
        .env("CODEINTEL_BIN", env!("CARGO_BIN_EXE_codeintel"))
        .env("INPUT_REPO", repo)
        .env("INPUT_NAME", "demo")
        .env("INPUT_STORE", work.join("store"))
        .env("INPUT_BASELINE_DIR", work.join("baselines"))
        .env("INPUT_MODE", "report")
        .env("INPUT_REPORT", &report)
        .env("INPUT_STATUS_FILE", &status)
        .env("GITHUB_EVENT_PATH", &event)
        .env("GITHUB_EVENT_NAME", event_name)
        .env("GITHUB_SHA", github_sha)
        .env("GITHUB_REF", github_ref)
        .env("GITHUB_STEP_SUMMARY", &summary)
        .env("RUNNER_TEMP", work);
    for (k, v) in extra {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    (
        json,
        fs::read_to_string(&summary).unwrap(),
        fs::read_to_string(&status).unwrap(),
    )
}

#[test]
fn workflow_dispatch_sample_compares_head_pair() {
    let (repo, _origin, sha1, sha2) = fixture_repo();
    let work = tempfile::tempdir().unwrap();
    let (json, summary, status) = run_action(
        repo.path(),
        work.path(),
        "workflow_dispatch",
        r#"{"repository":{"default_branch":"master"}}"#,
        &sha2,
        "refs/heads/master",
        &[
            ("INPUT_FROM", sha1.as_str()),
            ("INPUT_TO", sha2.as_str()),
            ("INPUT_ANALYZER_PROVENANCE", "untrusted_pr"),
        ],
    );
    assert_eq!(json["from_sha"], sha1);
    assert_eq!(json["to_sha"], sha2);
    assert_eq!(json["live_coverage"], "complete");
    assert_eq!(json["promotion"], "rejected");
    assert!(
        summary.contains("architecture-regression-report"),
        "{summary}"
    );
    assert_eq!(status.trim(), "0");
}

#[test]
fn pull_request_merge_ref_compares_merge_sha() {
    let (repo, _origin, sha1, sha2) = fixture_repo();
    let work = tempfile::tempdir().unwrap();
    let event = format!(
        r#"{{"repository":{{"default_branch":"master"}},"pull_request":{{"base":{{"sha":"{sha1}"}},"head":{{"sha":"ffffffffffffffffffffffffffffffffffffffff"}}}}}}"#
    );
    let (json, _, _) = run_action(
        repo.path(),
        work.path(),
        "pull_request",
        &event,
        &sha2,
        "refs/pull/1/merge",
        &[("INPUT_ANALYZER_PROVENANCE", "untrusted_pr")],
    );
    assert_eq!(json["from_sha"], sha1);
    assert_eq!(json["to_sha"], sha2);
    assert_eq!(json["comparison_target"], "merge");
    assert_eq!(json["live_coverage"], "complete");
}

#[test]
fn pull_request_head_checkout_is_used_even_when_ref_is_merge() {
    let (repo, _origin, sha1, sha2) = fixture_repo();
    let work = tempfile::tempdir().unwrap();
    let absent_merge = "06306d8e06306d8e06306d8e06306d8e06306d8e";
    let event = format!(
        r#"{{"repository":{{"default_branch":"master"}},"pull_request":{{"base":{{"sha":"{sha1}"}},"head":{{"sha":"{sha2}"}}}}}}"#
    );
    let (json, _, _) = run_action(
        repo.path(),
        work.path(),
        "pull_request",
        &event,
        absent_merge,
        "refs/pull/1/merge",
        &[("INPUT_ANALYZER_PROVENANCE", "untrusted_pr")],
    );
    assert_eq!(json["from_sha"], sha1);
    assert_eq!(json["to_sha"], sha2);
    assert_eq!(json["comparison_target"], "head");
    assert_eq!(json["live_coverage"], "complete", "{json}");
}

#[test]
fn explicit_override_disables_promotion_even_when_equal() {
    let (repo, _origin, sha1, sha2) = fixture_repo();
    let work = tempfile::tempdir().unwrap();
    let event = format!(
        r#"{{"before":"{sha1}","after":"{sha2}","repository":{{"default_branch":"master"}}}}"#
    );
    let (json, _, _) = run_action(
        repo.path(),
        work.path(),
        "push",
        &event,
        &sha2,
        "refs/heads/master",
        &[
            ("INPUT_FROM", sha1.as_str()),
            ("INPUT_TO", sha2.as_str()),
            ("INPUT_ANALYZER_PROVENANCE", "trusted_default_branch"),
        ],
    );
    assert_eq!(json["promotion"], "rejected", "{json}");
    let reasons = json["promotion_reasons"].as_array().unwrap();
    assert!(reasons.iter().any(|r| r == "sha_override"), "{reasons:?}");
}

#[test]
fn untrusted_pr_enforce_fails_after_report_and_trusted_pr_can_pass() {
    let (repo, _origin, sha1, sha2) = fixture_repo();
    let event = format!(
        r#"{{"repository":{{"default_branch":"master"}},"pull_request":{{"base":{{"sha":"{sha1}"}},"head":{{"sha":"{sha2}"}}}}}}"#
    );

    let untrusted = tempfile::tempdir().unwrap();
    let (_json, summary, status) = run_action(
        repo.path(),
        untrusted.path(),
        "pull_request",
        &event,
        &sha2,
        "refs/pull/1/merge",
        &[
            ("INPUT_MODE", "enforce"),
            ("INPUT_ANALYZER_PROVENANCE", "untrusted_pr"),
        ],
    );
    assert!(summary.contains("architecture-regression-report"));
    assert!(untrusted
        .path()
        .join("architecture-regression-report.json")
        .exists());
    assert_eq!(status.trim(), "1");

    let trusted = tempfile::tempdir().unwrap();
    let (json, _, status) = run_action(
        repo.path(),
        trusted.path(),
        "pull_request",
        &event,
        &sha2,
        "refs/pull/1/merge",
        &[
            ("INPUT_MODE", "enforce"),
            ("INPUT_ANALYZER_PROVENANCE", "trusted_default_branch"),
        ],
    );
    assert_eq!(json["live_coverage"], "complete");
    assert_eq!(status.trim(), "0");
}

#[test]
fn newline_separated_peers_are_not_collapsed() {
    let (repo, _origin, sha1, sha2) = fixture_repo();
    let peer_a = tempfile::tempdir().unwrap();
    let peer_b = tempfile::tempdir().unwrap();
    for peer in [&peer_a, &peer_b] {
        git(peer.path(), &["init", "-b", "master"]);
        write_acyclic(peer.path());
        git(peer.path(), &["add", "-A"]);
        git(peer.path(), &["commit", "-m", "peer"]);
    }
    let work = tempfile::tempdir().unwrap();
    let peers = format!(
        "peer-a={}\npeer-b={}",
        peer_a.path().display(),
        peer_b.path().display()
    );
    let event = format!(
        r#"{{"before":"{sha1}","after":"{sha2}","repository":{{"default_branch":"master"}}}}"#
    );
    let (json, _, _) = run_action(
        repo.path(),
        work.path(),
        "push",
        &event,
        &sha2,
        "refs/heads/master",
        &[
            ("INPUT_PEERS", peers.as_str()),
            ("INPUT_ANALYZER_PROVENANCE", "trusted_default_branch"),
        ],
    );
    let names: Vec<_> = json["peers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, vec!["peer-a", "peer-b"]);
}
