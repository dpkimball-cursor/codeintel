use codeintel::indexer::{index, open_store, IndexOptions};
use codeintel::model::{RuntimeEdgeRecord, StorageFindingRecord};
use std::fs;
use std::path::Path;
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

fn init_commit(dir: &Path) {
    git(dir, &["init"]);
    git(dir, &["add", "."]);
    git(dir, &["commit", "-m", "init"]);
}

fn index_repo(store: &Path, repo: &Path, name: &str) {
    index(IndexOptions {
        repo_root: repo.to_path_buf(),
        store_path: store.to_path_buf(),
        name: Some(name.into()),
    })
    .unwrap();
}

fn load_edges(store: &Path) -> Vec<RuntimeEdgeRecord> {
    let db = open_store(store).unwrap();
    let mut out = Vec::new();
    for v in db.list(&codeintel::ids::prefix_runtime()).unwrap() {
        out.push(serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap());
    }
    db.close().unwrap();
    out
}

fn load_findings(store: &Path) -> Vec<StorageFindingRecord> {
    let db = open_store(store).unwrap();
    let mut out = Vec::new();
    for v in db.list(&codeintel::ids::prefix_storage_finding()).unwrap() {
        out.push(serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap());
    }
    db.close().unwrap();
    out
}

fn write_fastapi_jobs(dir: &Path) {
    fs::write(
        dir.join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
}

#[test]
fn shared_jobs_path_without_location_is_not_verified() {
    let store = tempfile::tempdir().unwrap();
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    write_fastapi_jobs(a.path());
    fs::write(
        b.path().join("client.py"),
        "import httpx\ndef submit():\n    return httpx.post(\"/jobs\")\n",
    )
    .unwrap();
    fs::write(
        b.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    pass\n",
    )
    .unwrap();
    init_commit(a.path());
    init_commit(b.path());
    index_repo(store.path(), a.path(), "svc-a");
    index_repo(store.path(), b.path(), "svc-b");
    let edges = load_edges(store.path());
    assert!(
        edges.iter().all(|e| e.confidence != "verified_static"),
        "{edges:?}"
    );
}

#[test]
fn test_clients_do_not_create_confirmed_edges() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let client = tempfile::tempdir().unwrap();
    write_fastapi_jobs(server.path());
    fs::create_dir_all(client.path().join("tests")).unwrap();
    fs::write(
        client.path().join("tests/test_jobs.py"),
        "import httpx\ndef test_submit():\n    return httpx.post(\"http://svc-a/jobs\")\n",
    )
    .unwrap();
    init_commit(server.path());
    init_commit(client.path());
    index_repo(store.path(), server.path(), "svc-a");
    index_repo(store.path(), client.path(), "caller");
    let edges = load_edges(store.path());
    assert!(
        edges.iter().all(|e| e.confidence != "verified_static"),
        "{edges:?}"
    );
}

#[test]
fn missing_helm_overlay_is_not_verified() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    let infra = tempfile::tempdir().unwrap();
    fs::write(
        server.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/v1/video/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("config.py"),
        "import os\nSD_URL: str = os.getenv(\"SD_URL\", \"\")\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("client.py"),
        "import httpx\ndef submit():\n    return httpx.post(\"http://image-sd/v1/video/jobs\")\n",
    )
    .unwrap();
    fs::create_dir_all(infra.path().join("charts/image-sd/templates")).unwrap();
    fs::write(
        infra.path().join("charts/image-sd/values.yaml"),
        "sdUrl: \"\"\n",
    )
    .unwrap();
    init_commit(server.path());
    init_commit(caller.path());
    init_commit(infra.path());
    index_repo(store.path(), server.path(), "image-sd");
    index_repo(store.path(), caller.path(), "foreman");
    index_repo(store.path(), infra.path(), "dpk-infra");
    let edges = load_edges(store.path());
    assert!(
        edges
            .iter()
            .filter(|e| e.from_repo == "foreman")
            .all(|e| e.confidence != "verified_static"),
        "{edges:?}"
    );
}

#[test]
fn overlay_contexts_do_not_cross_confirm() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    let infra = tempfile::tempdir().unwrap();
    fs::write(
        server.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/v1/video/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("config.py"),
        "import os\nSD_URL: str = os.getenv(\"SD_URL\", \"\")\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("client.py"),
        "import httpx\ndef submit():\n    return httpx.post(f\"{SD_URL}/v1/video/jobs\")\n",
    )
    .unwrap();
    fs::create_dir_all(infra.path().join("charts/image-sd/templates")).unwrap();
    fs::write(
        infra.path().join("charts/image-sd/templates/service.yaml"),
        "kind: Service\nmetadata:\n  name: image-sd\nspec:\n  ports:\n    - port: 8000\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/image-sd/values-dev.yaml"),
        "sdUrl: \"http://image-sd.dev.svc.cluster.local:8000\"\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/image-sd/values-qa.yaml"),
        "sdUrl: \"http://image-sd.qa.svc.cluster.local:8000\"\n",
    )
    .unwrap();
    init_commit(server.path());
    init_commit(caller.path());
    init_commit(infra.path());
    index_repo(store.path(), server.path(), "image-sd");
    index_repo(store.path(), caller.path(), "foreman");
    index_repo(store.path(), infra.path(), "dpk-infra");
    let edges = load_edges(store.path());
    let verified: Vec<_> = edges
        .iter()
        .filter(|e| e.from_repo == "foreman" && e.confidence == "verified_static")
        .collect();
    assert!(!verified.is_empty(), "{edges:?}");
    for e in &verified {
        assert!(e.context == "dev" || e.context == "qa", "{e:?}");
        assert!(
            e.location_value.contains(&e.context),
            "cross-context leak: {e:?}"
        );
    }
}

#[test]
fn helper_paths_and_overlay_can_verify_gateway_hop() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let gateway = tempfile::tempdir().unwrap();
    let infra = tempfile::tempdir().unwrap();
    fs::write(
        server.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/v1/video/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("config.py"),
        "import os\nKEEPSAKE_SD_URL: str = os.getenv(\"KEEPSAKE_SD_URL\", \"\")\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("router.py"),
        "def submit_path(media_type):\n    return \"/v1/video/jobs\"\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("app.py"),
        "import httpx\nasync def submit_job(backend, submit):\n    async with httpx.AsyncClient() as client:\n        return await client.post(f\"{backend}{submit}\")\n",
    )
    .unwrap();
    fs::create_dir_all(infra.path().join("charts/image-sd/templates")).unwrap();
    fs::write(
        infra.path().join("charts/image-sd/templates/service.yaml"),
        "kind: Service\nmetadata:\n  name: image-sd\nspec:\n  ports:\n    - port: 8000\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/image-sd/values-dev.yaml"),
        "keepsakeSDUrl: \"http://image-sd.dev.svc.cluster.local:8000\"\n",
    )
    .unwrap();
    init_commit(server.path());
    init_commit(gateway.path());
    init_commit(infra.path());
    index_repo(store.path(), server.path(), "image-sd");
    index_repo(store.path(), gateway.path(), "keepsake-media");
    index_repo(store.path(), infra.path(), "dpk-infra");
    let edges = load_edges(store.path());
    assert!(
        edges.iter().any(|e| {
            e.from_repo == "keepsake-media"
                && e.path_template == "/v1/video/jobs"
                && e.confidence == "verified_static"
                && e.context == "dev"
        }),
        "{edges:?}"
    );
}

#[test]
fn file_url_without_shared_contract_is_incompatible() {
    let store = tempfile::tempdir().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let consumer = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    fs::write(
        producer.path().join("storage.py"),
        "def image_uri(p):\n    return f\"file://{p}\"\n",
    )
    .unwrap();
    fs::write(
        consumer.path().join("client.py"),
        "import httpx\ndef poll():\n    return httpx.get(\"http://producer/jobs/1\")\n",
    )
    .unwrap();
    fs::create_dir_all(other.path().join("charts/tools")).unwrap();
    fs::write(
        other.path().join("charts/tools/values.yaml"),
        "s3:\n  bucket: unrelated-bucket\n",
    )
    .unwrap();
    init_commit(producer.path());
    init_commit(consumer.path());
    init_commit(other.path());
    index_repo(store.path(), producer.path(), "image-sd");
    index_repo(store.path(), consumer.path(), "foreman");
    index_repo(store.path(), other.path(), "tools");
    let findings = load_findings(store.path());
    assert!(
        findings.iter().any(|f| {
            f.producer_repo == "image-sd"
                && f.consumer_repo == "foreman"
                && f.kind == "incompatible_cross_container"
        }),
        "{findings:?}"
    );
}

#[test]
fn linked_evidence_is_scrubbed() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    write_fastapi_jobs(server.path());
    fs::write(
        caller.path().join("client.py"),
        "import httpx\ndef submit():\n    return httpx.post(\"https://user:s3cret@host/jobs?token=leak\")\n",
    )
    .unwrap();
    init_commit(server.path());
    init_commit(caller.path());
    index_repo(store.path(), server.path(), "svc-a");
    index_repo(store.path(), caller.path(), "caller");
    let db = open_store(store.path()).unwrap();
    for v in db.list("code://").unwrap() {
        if let Some(payload) = v.payload.as_ref() {
            let text = String::from_utf8_lossy(payload);
            assert!(!text.contains("s3cret"), "{text}");
            assert!(!text.contains("leak"), "{text}");
        }
        assert!(!v.object_id.0.contains("s3cret"));
    }
    db.close().unwrap();
}
