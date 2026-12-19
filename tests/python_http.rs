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
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    );
    let b = parse(
        "other.py",
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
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
from fastapi import FastAPI
import httpx
app = FastAPI()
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
        assert!(!v.object_id.0.contains("s3cret"), "{}", v.object_id.0);
        assert!(!v.object_id.0.contains("leak"), "{}", v.object_id.0);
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

fn stored_blob(ir: &codeintel::parser::FileIr) -> String {
    format!("{:?}{:?}", ir.http_endpoints, ir.http_clients)
}

#[test]
fn unsupported_url_expr_does_not_persist_literals() {
    let src = r#"
import httpx
def leak():
    return httpx.get(build_url("marker_private_value"))
"#;
    let ir = parse("client.py", src);
    let cl = ir.http_clients.first().expect("client");
    assert_eq!(cl.url_expr, "unknown");
    assert_eq!(cl.path_template, "unknown");
    let dumped = stored_blob(&ir);
    assert!(!dumped.contains("marker_private_value"), "{dumped}");
}

#[test]
fn query_with_space_is_scrubbed_before_split() {
    let src = r#"
import httpx
def leak():
    return httpx.get("https://host/jobs?foo=a marker_private_value")
"#;
    let ir = parse("client.py", src);
    let cl = ir.http_clients.first().expect("client");
    let dumped = stored_blob(&ir);
    assert!(
        !cl.url_expr.contains("marker_private_value"),
        "{}",
        cl.url_expr
    );
    assert!(!dumped.contains("marker_private_value"), "{dumped}");
}

#[test]
fn sqlmodel_session_get_is_not_http() {
    let src = r#"
from sqlmodel import Session
def load(session: Session, uid):
    return session.get(User, uid)
"#;
    let ir = parse("db.py", src);
    assert!(ir.http_clients.is_empty(), "{:?}", ir.http_clients);
}

#[test]
fn arbitrary_method_decorator_is_not_fastapi() {
    let src = r#"
@cached.get("/jobs")
def submit():
    pass
"#;
    let ir = parse("cache.py", src);
    assert!(ir.http_endpoints.is_empty(), "{:?}", ir.http_endpoints);
}

#[test]
fn keyword_url_and_requests_request_are_extracted() {
    let src = r#"
import httpx
import requests
def via_kw():
    return httpx.get(url="https://api.example/jobs")
def via_request():
    return requests.request("POST", "https://example/jobs")
"#;
    let ir = parse("client.py", src);
    assert!(ir
        .http_clients
        .iter()
        .any(|c| { c.library == "httpx" && c.method == "GET" && c.path_template == "/jobs" }));
    assert!(ir
        .http_clients
        .iter()
        .any(|c| { c.library == "requests" && c.method == "POST" && c.path_template == "/jobs" }));
}

#[test]
fn mid_path_placeholders_are_preserved() {
    let src = r#"
import httpx
def poll():
    return httpx.get("https://example/jobs/{id}/status")
"#;
    let ir = parse("client.py", src);
    let cl = ir.http_clients.first().expect("client");
    assert_eq!(cl.path_template, "/jobs/{id}/status");
}

#[test]
fn two_same_method_calls_on_one_line_have_distinct_ids() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init"]);
    fs::write(
        repo.path().join("app.py"),
        "import httpx\ndef both():\n    httpx.get(\"/a\"); httpx.get(\"/b\")\n",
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
    let ids: Vec<String> = db
        .list(&codeintel::ids::prefix_http_cl("demo"))
        .unwrap()
        .into_iter()
        .map(|v| v.object_id.0)
        .collect();
    db.close().unwrap();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn constructed_httpx_client_is_extracted() {
    let src = r#"
import httpx
def fetch():
    client = httpx.Client()
    return client.get("https://api.example/jobs")
"#;
    let ir = parse("client.py", src);
    assert!(ir
        .http_clients
        .iter()
        .any(|c| c.method == "GET" && c.path_template == "/jobs"));
}

#[test]
fn persist_omits_unsupported_literal_from_ids_and_payloads() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init"]);
    fs::write(
        repo.path().join("app.py"),
        "import httpx\ndef leak():\n    return httpx.get(build_url(\"marker_private_value\"))\n",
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
    for v in db.list(&codeintel::ids::prefix_http_cl("demo")).unwrap() {
        assert!(
            !v.object_id.0.contains("marker_private_value"),
            "{}",
            v.object_id.0
        );
        let rec: HttpClientRecord = serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap();
        let dumped = format!("{rec:?}");
        assert!(!dumped.contains("marker_private_value"), "{dumped}");
        assert_eq!(rec.url_expr, "unknown");
    }
    db.close().unwrap();
}

#[test]
fn narrated_poem_sources_mark_only_unimplemented_stub() {
    let routes = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../foreman/backend/app/api/routes/narrated_poems.py");
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../foreman/backend/app/workers/narrated_poems_worker.py");
    assert!(routes.is_file(), "missing {}", routes.display());
    assert!(worker.is_file(), "missing {}", worker.display());
    let route_ir = PythonParser {
        module_path: "app.api.routes.narrated_poems".into(),
        crate_name: "foreman".into(),
    }
    .parse(
        "backend/app/api/routes/narrated_poems.py",
        &fs::read_to_string(&routes).unwrap(),
    );
    let worker_ir = PythonParser {
        module_path: "app.workers.narrated_poems_worker".into(),
        crate_name: "foreman".into(),
    }
    .parse(
        "backend/app/workers/narrated_poems_worker.py",
        &fs::read_to_string(&worker).unwrap(),
    );
    assert!(
        route_ir.disconnected_stubs.is_empty(),
        "{:?}",
        route_ir.disconnected_stubs
    );
    let names: Vec<_> = worker_ir
        .disconnected_stubs
        .iter()
        .map(|s| s.function.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["app.workers.narrated_poems_worker._run_stub_operation"],
        "{names:?}"
    );
}

#[test]
fn production_url_helpers_constructors_and_as_uri_are_structural() {
    let router = parse(
        "router.py",
        "from keepsake_media import config\ndef backend_url(media_type):\n    if media_type in (\"video\", \"image\"):\n        return config.KEEPSAKE_SD_URL or None\n    return None\n",
    );
    assert!(
        router
            .location_helpers
            .iter()
            .any(|h| h.function == "backend_url" && h.key == "KEEPSAKE_SD_URL"),
        "{:?}",
        router.location_helpers
    );

    let storyboard = parse(
        "storyboard.py",
        "import httpx\ndef _call_inference():\n    url = settings.STORYBOARD_INFERENCE_URL\n    return httpx.post(f\"{url.rstrip('/')}/v1/image/generate-panel\")\n",
    );
    assert!(
        storyboard
            .http_clients
            .iter()
            .any(|c| c.url_expr.contains("{url}") && c.path_template == "/v1/image/generate-panel"),
        "{:?}",
        storyboard.http_clients
    );
    assert!(
        storyboard
            .name_binds
            .iter()
            .any(|b| b.name == "url" && b.callee == "STORYBOARD_INFERENCE_URL"),
        "{:?}",
        storyboard.name_binds
    );

    let client = parse(
        "client.py",
        "class KeepsakeSDClient:\n    def __init__(self, base_url: str) -> None:\n        self._base = base_url.rstrip(\"/\")\n    def animate_frame(self):\n        return httpx.post(f\"{self._base}/v1/video/jobs\")\n",
    );
    assert!(
        client
            .name_binds
            .iter()
            .any(|b| b.function == "__init__" && b.name == "self._base" && b.callee == "base_url"),
        "{:?}",
        client.name_binds
    );
    assert!(
        client
            .http_clients
            .iter()
            .any(|c| c.url_expr.contains("self._base") && c.path_template == "/v1/video/jobs"),
        "{:?}",
        client.http_clients
    );

    let provider = parse(
        "provider.py",
        "def get_animation_provider():\n    return KeepsakeSDClient(base_url=settings.KEEPSAKE_SD_URL)\n",
    );
    assert!(
        provider.name_binds.iter().any(|b| {
            b.function == "KeepsakeSDClient"
                && b.name == "base_url"
                && b.callee == "KEEPSAKE_SD_URL"
        }),
        "{:?}",
        provider.name_binds
    );

    let writer = parse(
        "wan2_pipeline.py",
        "def generate_wan2_video(clip_path):\n    return {\"media_url\": clip_path.as_uri()}\n",
    );
    assert!(
        writer.storage_facts.iter().any(|s| {
            s.kind == "file_url" && s.role == "producer" && s.structural_value == "file://"
        }),
        "{:?}",
        writer.storage_facts
    );

    let poll = parse(
        "app.py",
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/v1/video/jobs/{job_id}\")\nasync def get_video_job(job_id: str):\n    return VideoJobStatusResponse(media_url=state.media_url)\n",
    );
    assert!(
        poll.storage_facts
            .iter()
            .any(|s| s.role == "forwarder" && s.name == "get_video_job"),
        "{:?}",
        poll.storage_facts
    );

    let runner = parse(
        "video_job_runner.py",
        "import asyncio\nasync def run_job(state):\n    result = await asyncio.to_thread(generate_wan2_video, state.spec)\n    state.media_url = result[\"media_url\"]\n",
    );
    assert!(
        runner.storage_facts.iter().any(|s| {
            s.role == "calls" && s.name == "run_job" && s.structural_value == "generate_wan2_video"
        }),
        "{:?}",
        runner.storage_facts
    );

    let model = parse(
        "app.py",
        "import os\n_MODEL_ID = os.getenv(\"SD_MODEL_ID\") or None\ndef generate_panel_endpoint():\n    return GenerationOptions(model_id=_MODEL_ID)\ndef submit_video_job():\n    return run_job(model_id=_MODEL_ID)\n",
    );
    let uses: Vec<_> = model
        .config_reads
        .iter()
        .filter(|r| r.key == "SD_MODEL_ID" && r.kind == "config_use")
        .collect();
    assert!(uses.len() >= 2, "{:?}", model.config_reads);

    let provider = parse(
        "provider.py",
        "def get_animation_provider():\n    if settings.KEEPSAKE_SD_URL:\n        return KeepsakeSDClient(base_url=settings.KEEPSAKE_SD_URL)\n    if settings.KEEPSAKE_MEDIA_URL:\n        return KeepsakeMediaClient(base_url=settings.KEEPSAKE_MEDIA_URL)\n    return DemoAnimationProvider()\n",
    );
    let keys: Vec<_> = provider
        .config_reads
        .iter()
        .filter(|r| r.kind == "provider_priority")
        .map(|r| r.key.as_str())
        .collect();
    assert_eq!(
        keys,
        vec!["KEEPSAKE_SD_URL", "KEEPSAKE_MEDIA_URL"],
        "{keys:?}"
    );
}
