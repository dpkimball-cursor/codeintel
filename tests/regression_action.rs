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
}
