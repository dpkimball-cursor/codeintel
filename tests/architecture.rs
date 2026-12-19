use codeintel::indexer::{index, IndexOptions};
use codeintel::Architecture;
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

fn init_crate(dir: &Path, name: &str, dep: Option<&str>) {
    fs::create_dir_all(dir.join("src")).unwrap();
    let dep_toml = match dep {
        Some(d) => format!("[dependencies]\n{d} = \"0.1\"\n"),
        None => String::new(),
    };
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{dep_toml}"
        ),
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), format!("pub fn {name}_fn() {{}}\n")).unwrap();
    git(dir, &["init", "-b", "master"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-m", "init"]);
}

fn opts(root: &Path, store: &Path, name: &str) -> IndexOptions {
    IndexOptions {
        repo_root: root.to_path_buf(),
        store_path: store.to_path_buf(),
        name: Some(name.into()),
    }
}

#[test]
fn architecture_api_reasons_from_bindb_after_trees_removed() {
    let lib = tempfile::tempdir().unwrap();
    let app = tempfile::tempdir().unwrap();
    init_crate(lib.path(), "libx", Some("appx"));
    init_crate(app.path(), "appx", Some("libx"));

    let store_dir = tempfile::tempdir().unwrap();
    index(opts(lib.path(), store_dir.path(), "libs")).unwrap();
    index(opts(app.path(), store_dir.path(), "apps")).unwrap();

    let lib_path: PathBuf = lib.keep();
    let app_path: PathBuf = app.keep();
    fs::remove_dir_all(&lib_path).unwrap();
    fs::remove_dir_all(&app_path).unwrap();

    let arch = Architecture::open(store_dir.path()).unwrap();
    let health = arch.health().unwrap();
    assert_eq!(health.source_files_opened, 0);
    assert!(health.repositories.iter().any(|n| n == "libs"));
    assert!(health.repositories.iter().any(|n| n == "apps"));

    let summary = arch.summary().unwrap();
    assert_eq!(summary.source_files_opened, 0);
    assert!(summary.repositories.iter().any(|r| r.name == "libs"));
    assert!(summary.repositories.iter().any(|r| r.name == "apps"));

    let doctrine = arch.doctrine().unwrap();
    assert_eq!(doctrine.source_files_opened, 0);

    let impact = arch.impact("libx").unwrap();
    assert_eq!(impact.source_files_opened, 0);
    assert!(impact.repositories.contains(&"libs".to_string()));

    let deps = arch.dependencies("appx").unwrap();
    assert_eq!(deps.source_files_opened, 0);

    let cycles = arch.cycles().unwrap();
    assert!(cycles.iter().any(|c| c.scope == "federation"));

    let fed = arch.federation().unwrap();
    assert_eq!(fed.source_files_opened, 0);
    assert!(fed
        .shared_libraries
        .iter()
        .any(|c| c.name == "libx" || c.name == "appx"));

    let plan = arch
        .plan("smallest file set to change libx while keeping doctrine")
        .unwrap();
    assert_eq!(plan.source_files_opened, 0);
    assert_eq!(plan.matched_kind, "crate");
    assert!(plan.interpretation.contains("libx"));
    assert!(!plan.smallest_file_set.is_empty());
    assert!(!plan.rules_must_remain_satisfied.is_empty());
    arch.close().unwrap();
}

fn init_runtime_repo(dir: &Path, body: &str) {
    fs::write(dir.join("app.py"), body).unwrap();
    git(dir, &["init", "-b", "master"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-m", "init"]);
}

#[test]
fn architecture_runtime_plan_and_impact_from_bindb_after_trees_removed() {
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    init_runtime_repo(
        server.path(),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    );
    init_runtime_repo(
        caller.path(),
        "import httpx\ndef submit():\n    return httpx.post(\"http://svc-a/jobs\")\n",
    );

    let store_dir = tempfile::tempdir().unwrap();
    index(opts(server.path(), store_dir.path(), "svc-a")).unwrap();
    index(opts(caller.path(), store_dir.path(), "caller")).unwrap();

    let server_path: PathBuf = server.keep();
    let caller_path: PathBuf = caller.keep();
    fs::remove_dir_all(&server_path).unwrap();
    fs::remove_dir_all(&caller_path).unwrap();

    let arch = Architecture::open(store_dir.path()).unwrap();
    let runtime = arch
        .runtime(&["svc-a".into(), "caller".into(), "image-sd".into()])
        .unwrap();
    assert_eq!(runtime.source_files_opened, 0);
    assert_eq!(runtime.primary_source, "bindb");
    assert_eq!(runtime.missing_required_repos, vec!["image-sd".to_string()]);
    assert!(
        runtime
            .freshness
            .iter()
            .any(|f| f.repo == "svc-a" && f.status == "freshness_unknown"),
        "{runtime:?}"
    );
    assert!(
        runtime
            .edges
            .iter()
            .any(|e| e.from_repo == "caller" && e.path_template == "/jobs"),
        "{runtime:?}"
    );
    assert!(
        !runtime.edges.is_empty(),
        "missing checkout must not be reported as no runtime dependency"
    );

    let plan = arch.plan("change caller /jobs submit").unwrap();
    assert_eq!(plan.source_files_opened, 0);
    assert!(
        plan.runtime_evidence
            .peer_repos
            .iter()
            .any(|r| r == "caller" || r == "svc-a"),
        "{plan:?}"
    );
    assert!(
        plan.inspect_before_change
            .iter()
            .any(|p| p.contains("app.py")),
        "{plan:?}"
    );

    let impact = arch.impact("caller:app.py").unwrap();
    assert_eq!(impact.source_files_opened, 0);
    assert!(
        impact
            .runtime_evidence
            .edges
            .iter()
            .any(|e| e.from_repo == "caller"),
        "{impact:?}"
    );

    let fed = arch.federation().unwrap();
    assert_eq!(fed.source_files_opened, 0);
    assert!(
        fed.dependency_graph.is_empty(),
        "runtime HTTP edges must not appear in crate federation: {fed:?}"
    );
    arch.close().unwrap();
}

#[test]
fn runtime_api_keeps_stubs_contexts_and_scoped_evidence() {
    let store = tempfile::tempdir().unwrap();
    let server_a = tempfile::tempdir().unwrap();
    let caller_a = tempfile::tempdir().unwrap();
    let server_b = tempfile::tempdir().unwrap();
    let caller_b = tempfile::tempdir().unwrap();
    let infra = tempfile::tempdir().unwrap();
    let facts = tempfile::tempdir().unwrap();

    init_runtime_repo(
        server_a.path(),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"/jobs\")\ndef submit():\n    pass\n",
    );
    fs::write(
        caller_a.path().join("app.py"),
        "import httpx\ndef submit():\n    return httpx.post(\"http://svc-a/jobs\")\ndef stub_fetch():\n    return httpx.get(\"https://api.example/jobs\")\ndef stubborn():\n    return 3\ndef run_placeholder_operation():\n    error = \"stub_not_implemented\"\n    return fail_job(error)\ndef execute_render_mix():\n    try:\n        return render()\n    except Exception:\n        return fail_job(\"render_failed\")\n",
    )
    .unwrap();
    git(caller_a.path(), &["init", "-b", "master"]);
    git(caller_a.path(), &["add", "-A"]);
    git(caller_a.path(), &["commit", "-m", "init"]);

    init_runtime_repo(
        server_b.path(),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/health\")\ndef health():\n    pass\n",
    );
    init_runtime_repo(
        caller_b.path(),
        "import httpx\ndef ping():\n    return httpx.get(\"http://svc-b/health\")\n",
    );

    fs::create_dir_all(infra.path().join("charts/svc-a/templates")).unwrap();
    fs::create_dir_all(infra.path().join("charts/svc-b/templates")).unwrap();
    fs::write(
        infra.path().join("charts/svc-a/templates/deployment.yaml"),
        "kind: Deployment\nmetadata:\n  name: svc-a\nspec:\n  template:\n    spec:\n      containers:\n        - name: app\n          image: svc-a:dev\n          volumeMounts:\n            - name: data-a\n              mountPath: /data-a\n        - name: sidecar\n          image: sidecar:dev\n          volumeMounts:\n            - name: side-a\n              mountPath: /side-a\n          env:\n            - name: SVC_A_URL\n              value: {{ .Values.svcAUrl }}\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/svc-b/templates/deployment.yaml"),
        "kind: Deployment\nmetadata:\n  name: svc-b\nspec:\n  template:\n    spec:\n      containers:\n        - name: app\n          image: svc-b:dev\n          volumeMounts:\n            - name: data-b\n              mountPath: /data-b\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/svc-a/values-dev.yaml"),
        "svcAUrl: \"http://svc-a\"\n",
    )
    .unwrap();
    fs::write(
        infra.path().join("charts/svc-a/values-qa.yaml"),
        "svcAUrl: \"http://svc-a\"\nresources:\n  limits:\n    nvidia.com/gpu: 1\n",
    )
    .unwrap();
    git(infra.path(), &["init", "-b", "master"]);
    git(infra.path(), &["add", "-A"]);
    git(infra.path(), &["commit", "-m", "init"]);

    fs::write(
        facts.path().join("settings.py"),
        "import os\nSD_MODEL_ID = os.getenv(\"SD_MODEL_ID\")\nOUTPUT = \"file:///tmp/out.mp4\"\n",
    )
    .unwrap();
    git(facts.path(), &["init", "-b", "master"]);
    git(facts.path(), &["add", "-A"]);
    git(facts.path(), &["commit", "-m", "init"]);

    index(opts(server_a.path(), store.path(), "svc-a")).unwrap();
    index(opts(caller_a.path(), store.path(), "caller-a")).unwrap();
    index(opts(server_b.path(), store.path(), "svc-b")).unwrap();
    index(opts(caller_b.path(), store.path(), "caller-b")).unwrap();
    index(opts(infra.path(), store.path(), "infra")).unwrap();
    index(opts(facts.path(), store.path(), "facts")).unwrap();

    let arch = Architecture::open(store.path()).unwrap();
    let runtime = arch.runtime(&[]).unwrap();
    assert!(
        runtime
            .disconnected_stubs
            .iter()
            .any(|s| s.repo == "caller-a" && s.function.ends_with("run_placeholder_operation")),
        "{runtime:?}"
    );
    assert!(
        runtime.disconnected_stubs.iter().all(|s| {
            !s.function.ends_with("stub_fetch")
                && !s.function.ends_with("stubborn")
                && !s.function.ends_with("submit")
                && !s.function.ends_with("execute_render_mix")
        }),
        "{runtime:?}"
    );
    assert!(
        runtime
            .unresolved_clients
            .iter()
            .any(|c| c.repo == "caller-a"),
        "unbound or missing-overlay caller must stay unresolved: {runtime:?}"
    );
    assert!(
        runtime.services.iter().any(|s| {
            s.repo == "infra"
                && s.workload == "svc-a"
                && s.context == "qa"
                && s.resources
                    .iter()
                    .any(|r| r.resource == "nvidia.com/gpu" && r.quantity == "1")
        }),
        "{runtime:?}"
    );
    assert!(
        runtime.services.iter().all(|s| {
            !(s.repo == "infra"
                && s.workload == "svc-a"
                && s.context == "dev"
                && s.resources.iter().any(|r| r.resource == "nvidia.com/gpu"))
        }),
        "{runtime:?}"
    );
    let svc_a_mounts: Vec<_> = runtime
        .services
        .iter()
        .filter(|s| s.repo == "infra" && s.workload == "svc-a" && s.container == "app")
        .flat_map(|s| s.storage.iter().map(|m| m.structural_value.clone()))
        .collect();
    assert!(
        svc_a_mounts.iter().any(|m| m.contains("/data-a")),
        "{runtime:?}"
    );
    assert!(
        svc_a_mounts.iter().all(|m| !m.contains("/data-b")),
        "{runtime:?}"
    );
    assert!(
        runtime
            .unresolved_clients
            .iter()
            .all(|c| { c.repo != "caller-a" || c.context == "source" || c.context.is_empty() }),
        "unrelated infra overlays must not create unresolved caller rows: {runtime:?}"
    );

    let scoped = arch.impact("caller-a:app.py").unwrap();
    assert!(
        scoped
            .runtime_evidence
            .edges
            .iter()
            .all(|e| e.from_repo == "caller-a"),
        "{scoped:?}"
    );
    assert!(
        scoped
            .runtime_evidence
            .peer_repos
            .iter()
            .all(|r| r != "caller-b" && r != "svc-b"),
        "{scoped:?}"
    );

    let cfg = arch.plan("SD_MODEL_ID").unwrap();
    assert!(
        cfg.runtime_evidence
            .bindings
            .iter()
            .any(|b| b.key == "SD_MODEL_ID"),
        "{cfg:?}"
    );
    let storage = arch.impact("file:///tmp/out.mp4").unwrap();
    assert!(
        storage
            .runtime_evidence
            .storage
            .iter()
            .any(|s| s.structural_value.contains("file:///tmp/out.mp4")),
        "{storage:?}"
    );
    arch.close().unwrap();
}
