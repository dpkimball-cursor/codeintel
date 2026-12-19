use codeintel::indexer::{index, open_store, IndexOptions};
use codeintel::model::{HttpClientRecord, HttpEndpointRecord};
use codeintel::parser::LanguageParser;
use codeintel::python_parser::PythonParser;
use codeintel::redact::scrub_http_text;
use std::fs;
use std::path::Path;
use std::process::Command;

fn parse(path: &str, src: &str) -> codeintel::parser::FileIr {
    PythonParser {
        module_path: "app".into(),
        crate_name: "demo".into(),
    }
    .parse(path, src)
}

#[test]
fn extracts_fastapi_routes_including_params() {
    let src = r#"
from fastapi import FastAPI
app = FastAPI()

@app.post("/jobs", status_code=202)
async def submit_job():
    return {}

@app.get("/jobs/{job_id}")
async def get_job(job_id: str):
    return {}

@app.get("/v1/video/jobs/{job_id}")
async def get_video_job(job_id: str):
    return {}
"#;
    let ir = parse("server/app.py", src);
    assert!(ir.parse_error.is_none(), "{:?}", ir.parse_error);
    assert!(ir
        .http_endpoints
        .iter()
        .any(|e| e.method == "POST" && e.path_template == "/jobs"));
    assert!(ir
        .http_endpoints
        .iter()
        .any(|e| e.method == "GET" && e.path_template == "/jobs/{job_id}"));
    assert!(ir
        .http_endpoints
        .iter()
        .any(|e| e.path_template == "/v1/video/jobs/{job_id}"));
}

#[test]
fn extracts_multiline_httpx_and_fstring_params() {
    let src = r#"
import httpx

class KeepsakeSDClient:
    def animate_frame(self, handle):
        resp = httpx.post(
            f"{self._base}/v1/video/jobs",
            json=payload,
            timeout=_TIMEOUT,
        )
        return resp

    def get_status(self, handle):
        resp = httpx.get(
            f"{self._base}/v1/video/jobs/{handle.job_id}",
            timeout=_TIMEOUT,
        )
        return resp
"#;
    let ir = parse("client.py", src);
    let post = ir
        .http_clients
        .iter()
        .find(|c| c.method == "POST")
        .expect("post");
    assert_eq!(post.library, "httpx");
    assert_eq!(post.path_template, "/v1/video/jobs");
    assert_eq!(post.job_role, "submit");
    let get = ir
        .http_clients
        .iter()
        .find(|c| c.method == "GET")
        .expect("get");
    assert_eq!(get.path_template, "/v1/video/jobs/{handle.job_id}");
    assert_eq!(get.job_role, "poll");
}

#[test]
fn extracts_requests_and_gateway_jobs() {
    let src = r#"
import requests

def submit(base):
    return requests.post(f"{base}/jobs", json=payload)

def poll(base, job_id):
    return requests.get(f"{base}/jobs/{job_id}")
"#;
    let ir = parse("gateway.py", src);
    assert!(ir
        .http_clients
        .iter()
        .any(|c| c.library == "requests" && c.method == "POST" && c.path_template == "/jobs"));
    assert!(ir
        .http_clients
        .iter()
        .any(|c| c.method == "GET" && c.path_template == "/jobs/{job_id}"));
}

#[test]
fn two_services_sharing_jobs_are_both_extracted() {
    let a = parse(
        "gateway.py",
        "@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    );
    let b = parse(
        "other.py",
        "@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    );
    assert_eq!(a.http_endpoints[0].path_template, "/jobs");
    assert_eq!(b.http_endpoints[0].path_template, "/jobs");
}

#[test]
fn test_files_are_marked_in_test() {
    let src = r#"
from fastapi.testclient import TestClient
def test_submit(client: TestClient):
    client.post("/jobs", json={})
"#;
    let ir = parse("tests/test_jobs.py", src);
    assert!(ir.http_clients.iter().all(|c| c.in_test) || ir.http_clients.is_empty());
    // TestClient(...) constructor is not a production HTTP client library call.
    assert!(!ir.http_clients.iter().any(|c| c.library == "httpx"));
}

#[test]
fn secrets_are_scrubbed_before_ir_serialization() {
    let src = r#"
import httpx
def leak():
    return httpx.get("https://user:s3cret@host/jobs?X-Amz-Signature=abcd")
"#;
    let ir = parse("client.py", src);
    let cl = ir.http_clients.first().expect("client");
    assert!(!cl.url_expr.contains("s3cret"), "{}", cl.url_expr);
    assert!(!cl.url_expr.contains("abcd"), "{}", cl.url_expr);
    let dumped = format!("{cl:?}");
    assert!(!dumped.contains("s3cret"));
    assert!(!scrub_http_text("https://user:s3cret@host/jobs?token=1").contains("s3cret"));
}

#[test]
fn python_parser_still_extracts_symbols() {
    let src = "class Thing:\n    def visible(self):\n        pass\n";
    let ir = parse("mod.py", src);
    assert!(ir.symbols.iter().any(|s| s.name == "Thing"));
    assert!(ir.symbols.iter().any(|s| s.name == "visible"));
}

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

#[test]
fn index_persists_scrubbed_http_facts() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init"]);
    fs::write(
        repo.path().join("app.py"),
        r#"
import httpx
@app.post("/jobs")
def submit():
    return httpx.post("https://user:s3cret@host/jobs?token=leak")
"#,
    )
    .unwrap();
    git(repo.path(), &["add", "app.py"]);
    git(repo.path(), &["commit", "-m", "init"]);
    let store = tempfile::tempdir().unwrap();
    index(IndexOptions {
        repo_root: repo.path().to_path_buf(),
        store_path: store.path().to_path_buf(),
        name: Some("demo".into()),
    })
    .unwrap();
    let db = open_store(store.path()).unwrap();
    let mut endpoints = Vec::new();
    for v in db.list(&codeintel::ids::prefix_http_ep("demo")).unwrap() {
        let rec: HttpEndpointRecord = serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap();
        endpoints.push(rec);
    }
    let mut clients = Vec::new();
    for v in db.list(&codeintel::ids::prefix_http_cl("demo")).unwrap() {
        let rec: HttpClientRecord = serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap();
        clients.push(rec);
    }
    db.close().unwrap();
    assert!(endpoints.iter().any(|e| e.path_template == "/jobs"));
    assert!(!clients.is_empty());
    for c in &clients {
        assert!(!c.url_expr.contains("s3cret"), "{}", c.url_expr);
        assert!(!c.url_expr.contains("leak"), "{}", c.url_expr);
        assert!(!c.sha.is_empty());
        assert!(c.line >= 1);
    }
}

/// Golden corpus invocation fails closed when pinned checkouts are missing.
pub fn require_pinned_checkout(path: &Path, sha: &str) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("missing checkout {}", path.display()));
    }
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(path)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("not a git checkout {}", path.display()));
    }
    let head = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if head != sha {
        return Err(format!(
            "checkout {} is {head}, required {sha}",
            path.display()
        ));
    }
    Ok(())
}

#[test]
fn pinned_corpus_fails_closed_when_checkout_missing() {
    let err = require_pinned_checkout(
        Path::new("/no/such/foreman-corpus"),
        "995121e6c2cb6b3877a5f2265137233fc0841ea9",
    )
    .unwrap_err();
    assert!(err.contains("missing checkout"), "{err}");
}
