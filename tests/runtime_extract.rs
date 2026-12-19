use codeintel::config_keys::{extract_helm_template_bindings, extract_helm_value_bindings};
use codeintel::indexer::{index, open_store, IndexOptions};
use codeintel::infra_extract::{extract_resources, extract_workloads};
use codeintel::model::{
    ConfigBindingRecord, PathHelperRecord, ResourceRecord, StorageContractRecord, WorkloadRecord,
};
use codeintel::parser::LanguageParser;
use codeintel::python_parser::PythonParser;
use codeintel::storage_extract::extract_helm_storage;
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
fn helm_sd_model_id_propagates_from_values_to_template_env() {
    let values = "sdModelId: \"stabilityai/stable-diffusion-xl-base-1.0\"\n";
    let binds = extract_helm_value_bindings("charts/keepsake-sd-api/values-qa.yaml", values);
    let model = binds
        .iter()
        .find(|b| b.key == "sdModelId")
        .expect("sdModelId");
    assert_eq!(model.context, "qa");
    assert_eq!(
        model.structural_value,
        "stabilityai/stable-diffusion-xl-base-1.0"
    );
    assert_eq!(model.propagates_to, "SD_MODEL_ID");

    let tpl = r#"
          env:
            - name: SD_MODEL_ID
              value: {{ .Values.sdModelId | quote }}
"#;
    let env =
        extract_helm_template_bindings("charts/keepsake-sd-api/templates/deployment.yaml", tpl);
    let sd = env.iter().find(|b| b.key == "SD_MODEL_ID").expect("env");
    assert_eq!(sd.propagates_to, "sdModelId");
}

#[test]
fn missing_helm_url_is_unknown_never_verified() {
    let values = "keepsakeSDUrl: \"\"\nstoryboardInferenceUrl: \"\"\n";
    let binds = extract_helm_value_bindings("charts/keepsake-media/values.yaml", values);
    let url = binds
        .iter()
        .find(|b| b.key == "keepsakeSDUrl")
        .expect("keepsakeSDUrl");
    assert_eq!(url.structural_value, "unknown");
    assert_eq!(url.context, "default");
}

#[test]
fn overlay_contexts_keep_distinct_service_hosts() {
    let dev = extract_helm_value_bindings(
        "charts/keepsake-media/values-dev.yaml",
        "keepsakeSDUrl: \"http://keepsake-sd-api-service.dev.svc.cluster.local:8000\"\n",
    );
    let qa = extract_helm_value_bindings(
        "charts/keepsake-media/values-qa.yaml",
        "keepsakeSDUrl: \"http://keepsake-sd-api-service.qa.svc.cluster.local:8000\"\n",
    );
    assert_eq!(dev[0].context, "dev");
    assert_eq!(qa[0].context, "qa");
    assert_ne!(dev[0].structural_value, qa[0].structural_value);
}

#[test]
fn secret_helm_values_are_redacted() {
    let binds = extract_helm_value_bindings(
        "charts/keepsake-media/values.yaml",
        "mediaGatewayApiKey: \"super-secret-key\"\n",
    );
    assert_eq!(binds[0].structural_value, "redacted");
}

#[test]
fn qa_values_declare_gpu_on_image_sd_chart() {
    let text = "resources:\n  limits:\n    nvidia.com/gpu: 1\n  requests:\n    nvidia.com/gpu: 1\n";
    let recs = extract_resources("charts/keepsake-sd-api/values-qa.yaml", text);
    assert!(recs
        .iter()
        .any(|r| r.resource == "nvidia.com/gpu" && r.quantity == "1"));
    assert!(recs.iter().all(|r| r.context == "qa"));
}

#[test]
fn helm_deployment_maps_keepsake_sd_api_to_image_sd() {
    let text = r#"
apiVersion: apps/v1
kind: Deployment
metadata:
  name: keepsake-sd-api
spec:
  template:
    spec:
      containers:
        - name: api
          image: "{{ .Values.image.repository }}:{{ .Values.image.tag }}"
          ports:
            - containerPort: 8000
"#;
    let w = extract_workloads("charts/keepsake-sd-api/templates/deployment.yaml", text);
    assert_eq!(w[0].kind, "Deployment");
    assert_eq!(w[0].repo_alias, "image-sd");
    assert!(w[0]
        .ports
        .iter()
        .any(|p| p.contains("8000") || p.contains("Values")));
}

#[test]
fn helm_storage_records_outdir_volume_and_s3_keys() {
    let values = "sdOutDir: \"/app/sd_out\"\ns3:\n  bucket: \"\"\n  useS3ForPanels: false\n";
    let stored = extract_helm_storage("charts/keepsake-sd-api/values.yaml", values);
    assert!(stored
        .iter()
        .any(|s| s.kind == "local_path" && s.name == "sdOutDir"));
    let s3 = extract_helm_storage(
        "charts/foreman/values.yaml",
        "s3:\n  bucket: \"\"\n  endpointUrl: \"\"\n",
    );
    assert!(s3.iter().any(|s| s.kind == "s3"));
    assert!(s3.iter().any(|s| s.structural_value == "unknown"));

    let tpl = "          volumeMounts:\n            - name: sd-out\n              mountPath: {{ .Values.sdOutDir }}\n      volumes:\n        - name: sd-out\n          emptyDir: {}\n";
    let mounts = extract_helm_storage("charts/keepsake-sd-api/templates/deployment.yaml", tpl);
    assert!(mounts
        .iter()
        .any(|s| s.kind == "volume" && s.role == "mount"));
    assert!(mounts.iter().any(|s| s.structural_value == "emptyDir"));
}

#[test]
fn python_reads_sd_model_id_and_outdir() {
    let src = r#"
import os
from pathlib import Path
_OUT_DIR = Path(os.getenv("SD_OUT_DIR", "./sd_out"))
_MODEL_ID = os.getenv("SD_MODEL_ID") or None
KEEPSAKE_SD_URL: str = os.getenv("KEEPSAKE_SD_URL", "")
"#;
    let ir = parse("server/app.py", src);
    assert!(ir.config_reads.iter().any(|c| c.key == "SD_MODEL_ID"));
    assert!(ir.config_reads.iter().any(|c| c.key == "SD_OUT_DIR"));
    assert!(ir
        .config_reads
        .iter()
        .any(|c| c.key == "KEEPSAKE_SD_URL" && c.structural_value == "unknown"));
    assert!(ir.storage_facts.iter().any(|s| s.kind == "local_path"));
}

#[test]
fn production_file_url_is_extracted_and_tests_are_marked() {
    let prod = parse(
        "review/storage.py",
        "def image_uri(image_path):\n    return f\"file://{image_path}\"\n",
    );
    assert!(prod
        .storage_facts
        .iter()
        .any(|s| s.kind == "file_url" && !s.in_test));
    let test = parse(
        "tests/test_jobs.py",
        "media_url = \"file:///tmp/video.mp4\"\n",
    );
    assert!(test
        .storage_facts
        .iter()
        .any(|s| s.kind == "file_url" && s.in_test));
}

#[test]
fn path_helpers_record_gateway_backend_routes() {
    let src = r#"
def submit_path(media_type: str) -> str:
    if media_type == "video":
        return "/v1/video/jobs"
    if media_type == "image":
        return "/v1/image/generate-panel"
    raise ValueError("no")

def status_path(media_type: str, provider_job_id: str) -> str:
    if media_type == "video":
        return f"/v1/video/jobs/{provider_job_id}"
    raise ValueError("no")
"#;
    let ir = parse("router.py", src);
    assert!(ir
        .path_helpers
        .iter()
        .any(|h| h.function == "submit_path" && h.path_template == "/v1/video/jobs"));
    assert!(ir.path_helpers.iter().any(|h| {
        h.function == "status_path" && h.path_template == "/v1/video/jobs/{provider_job_id}"
    }));
}

#[test]
fn concatenated_helper_client_keeps_structural_url() {
    let src = r#"
import httpx
async def submit_job(backend, submit):
    async with httpx.AsyncClient() as client:
        resp = await client.post(f"{backend}{submit}")
        return resp
"#;
    let ir = parse("app.py", src);
    let cl = ir.http_clients.first().expect("client");
    assert_eq!(cl.url_expr, "{backend}{submit}");
    assert_eq!(cl.path_template, "unknown");
    assert!(!format!("{cl:?}").contains("httpx.AsyncClient"));
}

#[test]
fn index_persists_runtime_extract_facts() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init"]);
    fs::create_dir_all(repo.path().join("charts/keepsake-sd-api/templates")).unwrap();
    fs::write(
        repo.path().join("charts/keepsake-sd-api/values-qa.yaml"),
        "sdModelId: \"stabilityai/stable-diffusion-xl-base-1.0\"\nresources:\n  limits:\n    nvidia.com/gpu: 1\n",
    )
    .unwrap();
    fs::write(
        repo.path()
            .join("charts/keepsake-sd-api/templates/deployment.yaml"),
        "kind: Deployment\nmetadata:\n  name: sd\nspec:\n  template:\n    spec:\n      containers:\n        - image: keepsake-sd-api\n          env:\n            - name: SD_MODEL_ID\n              value: {{ .Values.sdModelId | quote }}\n          ports:\n            - containerPort: 8000\n",
    )
    .unwrap();
    fs::write(
        repo.path().join("app.py"),
        "import os\n_MODEL_ID = os.getenv(\"SD_MODEL_ID\") or None\n",
    )
    .unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "init"]);
    let store = tempfile::tempdir().unwrap();
    index(IndexOptions {
        repo_root: repo.path().to_path_buf(),
        store_path: store.path().to_path_buf(),
        name: Some("demo".into()),
    })
    .unwrap();
    let db = open_store(store.path()).unwrap();
    let mut binds = Vec::new();
    for v in db.list(&codeintel::ids::prefix_cfgbind("demo")).unwrap() {
        let rec: ConfigBindingRecord = serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap();
        binds.push(rec);
    }
    let mut resources = Vec::new();
    for v in db.list(&codeintel::ids::prefix_resource("demo")).unwrap() {
        let rec: ResourceRecord = serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap();
        resources.push(rec);
    }
    let mut workloads = Vec::new();
    for v in db.list(&codeintel::ids::prefix_workload("demo")).unwrap() {
        let rec: WorkloadRecord = serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap();
        workloads.push(rec);
    }
    db.close().unwrap();
    assert!(binds
        .iter()
        .any(|b| b.key == "sdModelId" && b.context == "qa"));
    assert!(binds.iter().any(|b| b.key == "SD_MODEL_ID"));
    assert!(resources.iter().any(|r| r.resource == "nvidia.com/gpu"));
    assert!(workloads.iter().any(|w| w.repo_alias == "image-sd"));
}

#[test]
fn index_marks_test_file_url_and_persists_path_helpers() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init"]);
    fs::create_dir_all(repo.path().join("tests")).unwrap();
    fs::write(
        repo.path().join("router.py"),
        "def submit_path(media_type):\n    return \"/v1/video/jobs\"\n",
    )
    .unwrap();
    fs::write(
        repo.path().join("tests/test_jobs.py"),
        "media_url = \"file:///tmp/video.mp4\"\n",
    )
    .unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "init"]);
    let store = tempfile::tempdir().unwrap();
    index(IndexOptions {
        repo_root: repo.path().to_path_buf(),
        store_path: store.path().to_path_buf(),
        name: Some("demo".into()),
    })
    .unwrap();
    let db = open_store(store.path()).unwrap();
    let mut helpers = Vec::new();
    for v in db
        .list(&codeintel::ids::prefix_path_helper("demo"))
        .unwrap()
    {
        helpers
            .push(serde_json::from_slice::<PathHelperRecord>(v.payload.as_ref().unwrap()).unwrap());
    }
    let mut storage = Vec::new();
    for v in db.list(&codeintel::ids::prefix_storage("demo")).unwrap() {
        storage.push(
            serde_json::from_slice::<StorageContractRecord>(v.payload.as_ref().unwrap()).unwrap(),
        );
    }
    db.close().unwrap();
    assert!(helpers.iter().any(|h| h.path_template == "/v1/video/jobs"));
    assert!(storage.iter().any(|s| s.kind == "file_url" && s.in_test));
}
