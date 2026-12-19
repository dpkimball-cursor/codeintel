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

fn write_caller_chart(
    infra: &Path,
    chart: &str,
    env_name: &str,
    values_key: &str,
    overlays: &[(&str, &str)],
) {
    let root = infra.join(format!("charts/{chart}"));
    fs::create_dir_all(root.join("templates")).unwrap();
    fs::write(
        root.join("templates/deployment.yaml"),
        format!(
            "kind: Deployment\nmetadata:\n  name: {chart}\nspec:\n  template:\n    spec:\n      containers:\n        - name: {chart}\n          image: {chart}:dev\n          env:\n            - name: {env_name}\n              value: {{{{ .Values.{values_key} }}}}\n"
        ),
    )
    .unwrap();
    for (ctx, url) in overlays {
        fs::write(
            root.join(format!("values-{ctx}.yaml")),
            format!("{values_key}: \"{url}\"\n"),
        )
        .unwrap();
    }
}

fn write_service(infra: &Path, chart: &str, name: &str, port: u16) {
    let root = infra.join(format!("charts/{chart}/templates"));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("service.yaml"),
        format!("kind: Service\nmetadata:\n  name: {name}\nspec:\n  ports:\n    - port: {port}\n"),
    )
    .unwrap();
    fs::write(
        infra.join(format!("charts/{chart}/templates/deployment.yaml")),
        format!(
            "kind: Deployment\nmetadata:\n  name: {chart}\nspec:\n  template:\n    spec:\n      containers:\n        - name: {chart}\n          image: {chart}:dev\n          ports:\n            - containerPort: {port}\n"
        ),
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
        "import httpx\ndef submit():\n    return httpx.post(f\"{SD_URL}/v1/video/jobs\")\n",
    )
    .unwrap();
    write_caller_chart(infra.path(), "foreman", "SD_URL", "sdUrl", &[]);
    fs::write(
        infra.path().join("charts/foreman/values.yaml"),
        "sdUrl: \"\"\n",
    )
    .unwrap();
    write_service(infra.path(), "image-sd", "image-sd", 8000);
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
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[
            ("dev", "http://image-sd.dev.svc.cluster.local:8000"),
            ("qa", "http://image-sd.qa.svc.cluster.local:8000"),
        ],
    );
    write_service(infra.path(), "image-sd", "image-sd", 8000);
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
        assert_eq!(e.location_key, "SD_URL", "{e:?}");
        assert!(!e.config_path.is_empty(), "{e:?}");
        assert!(!e.target_path.is_empty(), "{e:?}");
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
        "from config import KEEPSAKE_SD_URL\ndef submit_path(media_type):\n    return \"/v1/video/jobs\"\ndef backend_url():\n    return KEEPSAKE_SD_URL\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("app.py"),
        "import httpx\nfrom router import backend_url, submit_path\nasync def submit_job():\n    backend = backend_url()\n    submit = submit_path(\"video\")\n    async with httpx.AsyncClient() as client:\n        return await client.post(f\"{backend}{submit}\")\n",
    )
    .unwrap();
    write_caller_chart(
        infra.path(),
        "keepsake-media",
        "KEEPSAKE_SD_URL",
        "keepsakeSDUrl",
        &[("dev", "http://image-sd.dev.svc.cluster.local:8000")],
    );
    write_service(infra.path(), "image-sd", "image-sd", 8000);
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
                && e.location_key == "KEEPSAKE_SD_URL"
                && e.helper_function == "submit_path"
                && !e.helper_path.is_empty()
                && !e.config_path.is_empty()
                && !e.target_path.is_empty()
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
        producer.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/jobs/{job_id}\")\ndef poll():\n    return f\"file://{job_id}\"\n",
    )
    .unwrap();
    fs::write(
        consumer.path().join("client.py"),
        "import httpx\ndef poll(job_id):\n    return httpx.get(f\"http://image-sd/jobs/{job_id}\")\n",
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
                && !f.producer_path.is_empty()
                && !f.consumer_path.is_empty()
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

#[test]
fn same_config_filename_in_other_repo_is_not_used() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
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
    fs::write(
        other.path().join("config.py"),
        "import os\nOTHER_URL: str = os.getenv(\"OTHER_URL\", \"\")\n",
    )
    .unwrap();
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd.dev.svc.cluster.local:8000")],
    );
    write_caller_chart(
        infra.path(),
        "other",
        "OTHER_URL",
        "otherUrl",
        &[("dev", "http://unrelated.dev.svc.cluster.local:8000")],
    );
    write_service(infra.path(), "image-sd", "image-sd", 8000);
    init_commit(server.path());
    init_commit(caller.path());
    init_commit(other.path());
    init_commit(infra.path());
    index_repo(store.path(), server.path(), "image-sd");
    index_repo(store.path(), caller.path(), "foreman");
    index_repo(store.path(), other.path(), "other");
    index_repo(store.path(), infra.path(), "dpk-infra");
    let edges = load_edges(store.path());
    assert!(
        edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.location_key == "SD_URL"
                && e.confidence == "verified_static"
        }),
        "{edges:?}"
    );
    assert!(
        edges
            .iter()
            .filter(|e| e.from_repo == "foreman")
            .all(|e| e.location_key != "OTHER_URL"),
        "{edges:?}"
    );
}

#[test]
fn unrelated_url_setting_is_not_bound() {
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
        "import os\nSD_URL: str = os.getenv(\"SD_URL\", \"\")\nOTHER_URL: str = os.getenv(\"OTHER_URL\", \"\")\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("client.py"),
        "import httpx\ndef submit():\n    return httpx.post(f\"{SD_URL}/v1/video/jobs\")\n",
    )
    .unwrap();
    write_caller_chart(
        infra.path(),
        "foreman",
        "OTHER_URL",
        "otherUrl",
        &[("dev", "http://unrelated.dev.svc.cluster.local:8000")],
    );
    write_service(infra.path(), "image-sd", "image-sd", 8000);
    write_service(infra.path(), "unrelated", "unrelated", 8000);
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
            .all(|e| e.confidence != "verified_static" && e.location_key != "OTHER_URL"),
        "{edges:?}"
    );
}

#[test]
fn overlapping_dns_names_do_not_confirm() {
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
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd.dev.svc.cluster.local:8000")],
    );
    write_service(infra.path(), "sd", "sd", 8000);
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
fn wrong_service_port_is_not_verified() {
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
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd.dev.svc.cluster.local:8000")],
    );
    write_service(infra.path(), "image-sd", "image-sd", 9000);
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
fn direct_and_gateway_hops_keep_own_targets() {
    let store = tempfile::tempdir().unwrap();
    let sd = tempfile::tempdir().unwrap();
    let media = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    let infra = tempfile::tempdir().unwrap();
    fs::write(
        sd.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/v1/video/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    fs::write(
        media.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("config.py"),
        "import os\nSD_URL: str = os.getenv(\"SD_URL\", \"\")\nMEDIA_URL: str = os.getenv(\"MEDIA_URL\", \"\")\n",
    )
    .unwrap();
    fs::write(
        caller.path().join("client.py"),
        "import httpx\ndef direct():\n    return httpx.post(f\"{SD_URL}/v1/video/jobs\")\ndef gateway():\n    return httpx.post(f\"{MEDIA_URL}/jobs\")\n",
    )
    .unwrap();
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd.dev.svc.cluster.local:8000")],
    );
    fs::write(
        infra.path().join("charts/foreman/templates/deployment.yaml"),
        "kind: Deployment\nmetadata:\n  name: foreman\nspec:\n  template:\n    spec:\n      containers:\n        - name: foreman\n          image: foreman:dev\n          env:\n            - name: SD_URL\n              value: {{ .Values.sdUrl }}\n            - name: MEDIA_URL\n              value: {{ .Values.mediaUrl }}\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/foreman/values-dev.yaml"),
        "sdUrl: \"http://image-sd.dev.svc.cluster.local:8000\"\nmediaUrl: \"http://keepsake-media.dev.svc.cluster.local:8080\"\n",
    )
    .unwrap();
    write_service(infra.path(), "image-sd", "image-sd", 8000);
    write_service(infra.path(), "keepsake-media", "keepsake-media", 8080);
    init_commit(sd.path());
    init_commit(media.path());
    init_commit(caller.path());
    init_commit(infra.path());
    index_repo(store.path(), sd.path(), "image-sd");
    index_repo(store.path(), media.path(), "keepsake-media");
    index_repo(store.path(), caller.path(), "foreman");
    index_repo(store.path(), infra.path(), "dpk-infra");
    let edges = load_edges(store.path());
    assert!(
        edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.location_key == "SD_URL"
                && e.to_repo == "image-sd"
                && e.confidence == "verified_static"
        }),
        "{edges:?}"
    );
    assert!(
        edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.location_key == "MEDIA_URL"
                && e.to_repo == "keepsake-media"
                && e.confidence == "verified_static"
        }),
        "{edges:?}"
    );
}

#[test]
fn unrelated_cache_path_does_not_create_storage_finding() {
    let store = tempfile::tempdir().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let consumer = tempfile::tempdir().unwrap();
    fs::write(
        producer.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    pass\n",
    )
    .unwrap();
    fs::write(
        producer.path().join("cache.py"),
        "CACHE_DIR = \"/tmp/cache\"\n",
    )
    .unwrap();
    fs::write(
        consumer.path().join("client.py"),
        "import httpx\ndef health():\n    return httpx.get(\"http://image-sd/health\")\n",
    )
    .unwrap();
    init_commit(producer.path());
    init_commit(consumer.path());
    index_repo(store.path(), producer.path(), "image-sd");
    index_repo(store.path(), consumer.path(), "foreman");
    let findings = load_findings(store.path());
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn third_repo_unrelated_call_does_not_create_storage_finding() {
    let store = tempfile::tempdir().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let third = tempfile::tempdir().unwrap();
    fs::write(
        producer.path().join("storage.py"),
        "def image_uri(p):\n    return f\"file://{p}\"\n",
    )
    .unwrap();
    fs::write(
        other.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    pass\n",
    )
    .unwrap();
    fs::write(
        third.path().join("client.py"),
        "import httpx\ndef health():\n    return httpx.get(\"http://other/health\")\n",
    )
    .unwrap();
    init_commit(producer.path());
    init_commit(other.path());
    init_commit(third.path());
    index_repo(store.path(), producer.path(), "image-sd");
    index_repo(store.path(), other.path(), "other");
    index_repo(store.path(), third.path(), "tools");
    let findings = load_findings(store.path());
    assert!(
        findings
            .iter()
            .all(|f| !(f.producer_repo == "image-sd" && f.consumer_repo == "tools")),
        "{findings:?}"
    );
}

#[test]
fn external_dns_suffix_is_not_verified() {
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
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd.unrelated.example:9000")],
    );
    write_service(infra.path(), "image-sd", "image-sd", 9000);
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
fn omitted_port_uses_default_and_is_not_verified_against_8000() {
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
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd.dev.svc.cluster.local")],
    );
    write_service(infra.path(), "image-sd", "image-sd", 8000);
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
fn only_media_response_file_url_creates_transfer_finding() {
    let store = tempfile::tempdir().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let health_client = tempfile::tempdir().unwrap();
    let media_client = tempfile::tempdir().unwrap();
    fs::write(
        producer.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    return \"ok\"\n@app.get(\"/media\")\ndef media():\n    return \"file:///out/panel.png\"\n",
    )
    .unwrap();
    fs::write(
        producer.path().join("storage.py"),
        "def unrelated():\n    return \"file:///tmp/other\"\n",
    )
    .unwrap();
    fs::write(
        health_client.path().join("client.py"),
        "import httpx\ndef health():\n    return httpx.get(\"http://image-sd/health\")\n",
    )
    .unwrap();
    fs::write(
        media_client.path().join("client.py"),
        "import httpx\ndef media():\n    return httpx.get(\"http://image-sd/media\")\n",
    )
    .unwrap();
    init_commit(producer.path());
    init_commit(health_client.path());
    init_commit(media_client.path());
    index_repo(store.path(), producer.path(), "image-sd");
    index_repo(store.path(), health_client.path(), "health-caller");
    index_repo(store.path(), media_client.path(), "foreman");
    let findings = load_findings(store.path());
    assert!(
        findings.iter().all(|f| f.consumer_repo != "health-caller"),
        "{findings:?}"
    );
    assert!(
        findings.iter().any(|f| {
            f.producer_repo == "image-sd"
                && f.consumer_repo == "foreman"
                && f.kind == "incompatible_cross_container"
                && f.producer_path == "app.py"
        }),
        "{findings:?}"
    );
    assert!(
        findings.iter().all(|f| f.producer_path != "storage.py"),
        "{findings:?}"
    );
}

#[test]
fn templated_helm_service_port_can_verify() {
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
    write_caller_chart(
        infra.path(),
        "foreman",
        "SD_URL",
        "sdUrl",
        &[("dev", "http://image-sd-service.dev.svc.cluster.local:8000")],
    );
    fs::create_dir_all(infra.path().join("charts/image-sd/templates")).unwrap();
    fs::write(
        infra.path().join("charts/image-sd/templates/service.yaml"),
        "kind: Service\nmetadata:\n  name: {{ include \"image-sd.fullname\" . }}-service\nspec:\n  ports:\n    - port: {{ .Values.service.port }}\n      targetPort: http\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/image-sd/templates/deployment.yaml"),
        "kind: Deployment\nmetadata:\n  name: image-sd\nspec:\n  template:\n    spec:\n      containers:\n        - name: image-sd\n          image: image-sd:dev\n          command: [\"uvicorn\", \"image_sd.app:app\"]\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/image-sd/values.yaml"),
        "service:\n  port: 8000\n",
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
        edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.to_repo == "image-sd"
                && e.confidence == "verified_static"
                && e.context == "dev"
        }),
        "{edges:?}"
    );
}

#[test]
fn branched_path_helper_emits_each_route() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let gateway = tempfile::tempdir().unwrap();
    fs::write(
        server.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/v1/video/jobs\")\ndef submit_video():\n    pass\n@app.post(\"/v1/image/generate-panel\")\ndef submit_image():\n    pass\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("router.py"),
        "def submit_path(media_type):\n    if media_type == \"video\":\n        return \"/v1/video/jobs\"\n    if media_type == \"image\":\n        return \"/v1/image/generate-panel\"\n    raise ValueError(\"x\")\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("app.py"),
        "import httpx\nfrom router import submit_path\nasync def submit_job():\n    backend = \"http://image-sd\"\n    submit = submit_path(\"video\")\n    async with httpx.AsyncClient() as client:\n        return await client.post(f\"{backend}{submit}\")\n",
    )
    .unwrap();
    init_commit(server.path());
    init_commit(gateway.path());
    index_repo(store.path(), server.path(), "image-sd");
    index_repo(store.path(), gateway.path(), "keepsake-media");
    let edges = load_edges(store.path());
    assert!(
        edges.iter().any(|e| e.path_template == "/v1/video/jobs"),
        "{edges:?}"
    );
    assert!(
        edges
            .iter()
            .any(|e| e.path_template == "/v1/image/generate-panel"),
        "{edges:?}"
    );
}

#[test]
fn as_uri_forwarded_by_poll_handler_is_incompatible() {
    let store = tempfile::tempdir().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let consumer = tempfile::tempdir().unwrap();
    fs::write(
        producer.path().join("pipeline.py"),
        "def generate(clip_path):\n    return {\"media_url\": clip_path.as_uri()}\ndef unrelated(clip_path):\n    return clip_path.as_uri()\n",
    )
    .unwrap();
    fs::write(
        producer.path().join("runner.py"),
        "import asyncio\nfrom pipeline import generate\nasync def run_job(state, clip_path):\n    result = await asyncio.to_thread(generate, clip_path)\n    state.media_url = result[\"media_url\"]\n",
    )
    .unwrap();
    fs::write(
        producer.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/jobs/{job_id}\")\ndef poll():\n    return {\"media_url\": state.media_url}\n",
    )
    .unwrap();
    fs::write(
        consumer.path().join("client.py"),
        "import httpx\ndef poll(job_id):\n    return httpx.get(f\"http://image-sd/jobs/{job_id}\")\n",
    )
    .unwrap();
    init_commit(producer.path());
    init_commit(consumer.path());
    index_repo(store.path(), producer.path(), "image-sd");
    index_repo(store.path(), consumer.path(), "foreman");
    let findings = load_findings(store.path());
    assert!(
        findings.iter().any(|f| {
            f.producer_repo == "image-sd"
                && f.consumer_repo == "foreman"
                && f.producer_path == "pipeline.py"
                && f.kind == "incompatible_cross_container"
                && f.producer_line > 0
                && !f.producer_sha.is_empty()
                && !f.forwarder_path.is_empty()
                && !f.consumer_sha.is_empty()
        }),
        "{findings:?}"
    );
    assert!(
        findings.iter().all(|f| f.producer_line != 3),
        "unrelated as_uri writer must not be attached: {findings:?}"
    );
}

#[test]
fn gateway_forwards_only_the_matched_downstream_poll() {
    let store = tempfile::tempdir().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let gateway = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let consumer = tempfile::tempdir().unwrap();
    fs::write(
        producer.path().join("pipeline.py"),
        "def generate(clip_path):\n    return {\"media_url\": clip_path.as_uri()}\n",
    )
    .unwrap();
    fs::write(
        producer.path().join("runner.py"),
        "import asyncio\nfrom pipeline import generate\nasync def run_job(state, clip_path):\n    result = await asyncio.to_thread(generate, clip_path)\n    state.media_url = result[\"media_url\"]\n",
    )
    .unwrap();
    fs::write(
        producer.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/v1/video/jobs/{job_id}\")\ndef poll():\n    return {\"media_url\": state.media_url}\n",
    )
    .unwrap();
    fs::write(
        other.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    return {\"ok\": True}\n",
    )
    .unwrap();
    fs::write(
        other.path().join("pipeline.py"),
        "def generate(clip_path):\n    return {\"media_url\": clip_path.as_uri()}\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("app.py"),
        "from fastapi import FastAPI\nimport httpx\napp = FastAPI()\n@app.get(\"/jobs/{job_id}\")\ndef get_job_status(job_id):\n    resp = httpx.get(f\"http://image-sd/v1/video/jobs/{job_id}\")\n    data = resp.json()\n    return data\n",
    )
    .unwrap();
    fs::write(
        consumer.path().join("client.py"),
        "import httpx\ndef poll(job_id):\n    return httpx.get(f\"http://gateway/jobs/{job_id}\")\n",
    )
    .unwrap();
    init_commit(producer.path());
    init_commit(gateway.path());
    init_commit(other.path());
    init_commit(consumer.path());
    index_repo(store.path(), producer.path(), "image-sd");
    index_repo(store.path(), gateway.path(), "keepsake-media");
    index_repo(store.path(), other.path(), "other");
    index_repo(store.path(), consumer.path(), "foreman");
    let findings = load_findings(store.path());
    assert!(
        findings.iter().any(|f| {
            f.producer_repo == "image-sd"
                && f.consumer_repo == "foreman"
                && f.producer_path == "pipeline.py"
                && f.forwarder_repo == "keepsake-media"
        }),
        "{findings:?}"
    );
    assert!(
        findings.iter().all(|f| f.producer_repo != "other"),
        "unrelated downstream API must not supply as_uri: {findings:?}"
    );
}

#[test]
fn provider_selection_uses_caller_chart_priority() {
    let store = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    let infra = tempfile::tempdir().unwrap();
    fs::write(
        caller.path().join("provider.py"),
        "def get_animation_provider():\n    if settings.DIRECT_URL:\n        return DirectClient(base_url=settings.DIRECT_URL)\n    if settings.GATEWAY_URL:\n        return GatewayClient(base_url=settings.GATEWAY_URL)\n    return DemoProvider()\n",
    )
    .unwrap();
    write_caller_chart(
        infra.path(),
        "caller",
        "DIRECT_URL",
        "directUrl",
        &[("dev", "http://direct.dev.svc.cluster.local:8000")],
    );
    let deploy = infra.path().join("charts/caller/templates/deployment.yaml");
    let mut text = fs::read_to_string(&deploy).unwrap();
    text.push_str(
        "            - name: GATEWAY_URL\n              value: {{ .Values.gatewayUrl }}\n",
    );
    fs::write(&deploy, text).unwrap();
    fs::write(
        infra.path().join("charts/caller/values-dev.yaml"),
        "directUrl: \"http://direct.dev.svc.cluster.local:8000\"\ngatewayUrl: \"http://gateway.dev.svc.cluster.local:8002\"\n",
    )
    .unwrap();
    write_caller_chart(
        infra.path(),
        "other",
        "DIRECT_URL",
        "directUrl",
        &[("dev", "http://other.dev.svc.cluster.local:8000")],
    );
    init_commit(caller.path());
    init_commit(infra.path());
    index_repo(store.path(), caller.path(), "caller");
    index_repo(store.path(), infra.path(), "infra");
    let db = open_store(store.path()).unwrap();
    let runtime = codeintel::runtime::query_runtime(&db, &[]).unwrap();
    db.close().unwrap();
    assert!(
        runtime
            .provider_selection
            .iter()
            .any(|p| { p.repo == "caller" && p.context == "dev" && p.selected == "DIRECT_URL" }),
        "both URLs set on the caller chart: direct must win: {:?}",
        runtime.provider_selection
    );
    assert!(
        runtime
            .provider_selection
            .iter()
            .all(|p| !(p.repo == "caller" && p.selected == "GATEWAY_URL")),
        "gateway must stay inactive when the direct URL is set: {:?}",
        runtime.provider_selection
    );

    let store_demo = tempfile::tempdir().unwrap();
    let caller_demo = tempfile::tempdir().unwrap();
    let infra_demo = tempfile::tempdir().unwrap();
    fs::write(
        caller_demo.path().join("provider.py"),
        "def get_animation_provider():\n    if settings.DIRECT_URL:\n        return DirectClient(base_url=settings.DIRECT_URL)\n    if settings.GATEWAY_URL:\n        return GatewayClient(base_url=settings.GATEWAY_URL)\n    return DemoProvider()\n",
    )
    .unwrap();
    write_caller_chart(infra_demo.path(), "caller", "OTHER_FLAG", "otherFlag", &[]);
    write_caller_chart(
        infra_demo.path(),
        "other",
        "DIRECT_URL",
        "directUrl",
        &[("dev", "http://other.dev.svc.cluster.local:8000")],
    );
    init_commit(caller_demo.path());
    init_commit(infra_demo.path());
    index_repo(store_demo.path(), caller_demo.path(), "caller");
    index_repo(store_demo.path(), infra_demo.path(), "infra");
    let db = open_store(store_demo.path()).unwrap();
    let runtime_demo = codeintel::runtime::query_runtime(&db, &[]).unwrap();
    db.close().unwrap();
    assert!(
        runtime_demo
            .provider_selection
            .iter()
            .any(|p| { p.repo == "caller" && p.selected == "demo" }),
        "another chart binding DIRECT_URL must not select the caller provider: {:?}",
        runtime_demo.provider_selection
    );

    let store_both = tempfile::tempdir().unwrap();
    let caller_both = tempfile::tempdir().unwrap();
    let direct = tempfile::tempdir().unwrap();
    let gateway = tempfile::tempdir().unwrap();
    let infra_both = tempfile::tempdir().unwrap();
    fs::write(
        caller_both.path().join("provider.py"),
        "def get_animation_provider():\n    if settings.DIRECT_URL:\n        return DirectClient(base_url=settings.DIRECT_URL)\n    if settings.GATEWAY_URL:\n        return GatewayClient(base_url=settings.GATEWAY_URL)\n    return DemoProvider()\n",
    )
    .unwrap();
    fs::write(
        caller_both.path().join("config.py"),
        "import os\nDIRECT_URL: str = os.getenv(\"DIRECT_URL\", \"\")\nGATEWAY_URL: str = os.getenv(\"GATEWAY_URL\", \"\")\n",
    )
    .unwrap();
    fs::write(
        caller_both.path().join("direct.py"),
        "import httpx\ndef submit():\n    return httpx.post(f\"{DIRECT_URL}/v1/video/jobs\")\n",
    )
    .unwrap();
    fs::write(
        caller_both.path().join("gateway.py"),
        "import httpx\ndef submit():\n    return httpx.post(f\"{GATEWAY_URL}/jobs\")\n",
    )
    .unwrap();
    fs::write(
        direct.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/v1/video/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    fs::write(
        gateway.path().join("app.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    )
    .unwrap();
    write_caller_chart(
        infra_both.path(),
        "caller",
        "DIRECT_URL",
        "directUrl",
        &[("dev", "http://direct.dev.svc.cluster.local:8000")],
    );
    let deploy = infra_both
        .path()
        .join("charts/caller/templates/deployment.yaml");
    let mut text = fs::read_to_string(&deploy).unwrap();
    text.push_str(
        "            - name: GATEWAY_URL\n              value: {{ .Values.gatewayUrl }}\n",
    );
    fs::write(&deploy, text).unwrap();
    fs::write(
        infra_both.path().join("charts/caller/values-dev.yaml"),
        "directUrl: \"http://direct.dev.svc.cluster.local:8000\"\ngatewayUrl: \"http://gateway.dev.svc.cluster.local:8002\"\n",
    )
    .unwrap();
    write_service(infra_both.path(), "direct", "direct", 8000);
    write_service(infra_both.path(), "gateway", "gateway", 8002);
    init_commit(caller_both.path());
    init_commit(direct.path());
    init_commit(gateway.path());
    init_commit(infra_both.path());
    index_repo(store_both.path(), caller_both.path(), "caller");
    index_repo(store_both.path(), direct.path(), "direct");
    index_repo(store_both.path(), gateway.path(), "gateway");
    index_repo(store_both.path(), infra_both.path(), "infra");
    let edges = load_edges(store_both.path());
    assert!(
        edges.iter().any(|e| {
            e.from_repo == "caller"
                && e.location_key == "DIRECT_URL"
                && e.confidence == "verified_static"
        }),
        "{edges:?}"
    );
    assert!(
        edges.iter().all(|e| {
            !(e.from_repo == "caller"
                && e.location_key == "GATEWAY_URL"
                && e.confidence == "verified_static")
        }),
        "inactive gateway must not be verified when direct URL wins: {edges:?}"
    );
}
