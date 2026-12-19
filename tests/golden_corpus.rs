use codeintel::indexer::{index, IndexOptions};
use codeintel::parser::LanguageParser;
use codeintel::python_parser::PythonParser;
use codeintel::Architecture;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const FOREMAN_SHA: &str = "995121e6c2cb6b3877a5f2265137233fc0841ea9";
const IMAGE_SD_SHA: &str = "6a23970931053c534953214823bb8e4284232393";
const MEDIA_SHA: &str = "c556282ea938065182ca0eed667abf788deb7999";
const INFRA_SHA: &str = "b70d88e5ea39d48799a72595a47fa1dd68a000e3";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("codeintel parent")
        .to_path_buf()
}

fn require_sha(repo: &Path, sha: &str) {
    assert!(
        repo.is_dir(),
        "missing required checkout {}; coverage fails",
        repo.display()
    );
    let st = Command::new("git")
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .current_dir(repo)
        .status()
        .unwrap();
    assert!(
        st.success(),
        "missing pinned object {sha} in {}; coverage fails",
        repo.display()
    );
}

fn add_worktree(repo: &Path, dest: &Path, sha: &str) {
    if dest.exists() {
        let _ = Command::new("git")
            .args(["worktree", "remove", "--force", dest.to_str().unwrap()])
            .current_dir(repo)
            .status();
    }
    let st = Command::new("git")
        .args(["worktree", "add", "--detach", dest.to_str().unwrap(), sha])
        .current_dir(repo)
        .status()
        .unwrap();
    assert!(st.success(), "worktree {} {sha}", repo.display());
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dest)
        .output()
        .unwrap();
    let got = String::from_utf8_lossy(&head.stdout).trim().to_string();
    assert_eq!(got, sha, "detached checkout drifted");
}

fn remove_worktree(repo: &Path, dest: &Path) {
    let _ = Command::new("git")
        .args(["worktree", "remove", "--force", dest.to_str().unwrap()])
        .current_dir(repo)
        .status();
}

fn index_repo(store: &Path, repo: &Path, name: &str) {
    index(IndexOptions {
        repo_root: repo.to_path_buf(),
        store_path: store.to_path_buf(),
        name: Some(name.into()),
    })
    .unwrap();
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if entry.file_name() == ".git" || meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            copy_dir(&entry.path(), &to);
        } else if meta.is_file() {
            fs::copy(entry.path(), to).unwrap();
        }
    }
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

fn overlay_foreman(infra_src: &Path, dest: &Path, sd: bool, media: bool) {
    copy_dir(infra_src, dest);
    assert!(
        !dest.join(".git").exists(),
        "overlay copy must not inherit the source git dir"
    );
    git(dest, &["init", "-b", "master"]);
    let deploy = dest.join("charts/foreman/templates/deployment.yaml");
    let mut text = fs::read_to_string(&deploy).unwrap();
    if sd {
        text.push_str(
            "            - name: KEEPSAKE_SD_URL\n              value: {{ .Values.keepsakeSdUrl | quote }}\n",
        );
    }
    if media {
        text.push_str(
            "            - name: KEEPSAKE_MEDIA_URL\n              value: {{ .Values.keepsakeMediaUrl | quote }}\n",
        );
    }
    fs::write(&deploy, text).unwrap();
    for (file, ns) in [("values-dev.yaml", "dev"), ("values-qa.yaml", "qa")] {
        let path = dest.join("charts/foreman").join(file);
        let mut values = if path.exists() {
            fs::read_to_string(&path).unwrap()
        } else {
            String::new()
        };
        if sd {
            values.push_str(&format!(
                "keepsakeSdUrl: \"http://keepsake-sd-api-service.{ns}.svc.cluster.local:8000\"\n"
            ));
        }
        if media {
            values.push_str(&format!(
                "keepsakeMediaUrl: \"http://keepsake-media-service.{ns}.svc.cluster.local:8002\"\n"
            ));
        }
        fs::write(path, values).unwrap();
    }
    git(dest, &["add", "-A"]);
    git(dest, &["commit", "-m", "overlay"]);
}

struct Corpus {
    _tmp: tempfile::TempDir,
    foreman: PathBuf,
    image_sd: PathBuf,
    media: PathBuf,
    infra: PathBuf,
    roots: (PathBuf, PathBuf, PathBuf, PathBuf),
}

impl Drop for Corpus {
    fn drop(&mut self) {
        remove_worktree(&self.roots.0, &self.foreman);
        remove_worktree(&self.roots.1, &self.image_sd);
        remove_worktree(&self.roots.2, &self.media);
        remove_worktree(&self.roots.3, &self.infra);
    }
}

fn checkout_corpus() -> Corpus {
    let root = workspace_root();
    let roots = (
        root.join("foreman"),
        root.join("image-sd"),
        root.join("keepsake-media"),
        root.join("dpk-infra"),
    );
    require_sha(&roots.0, FOREMAN_SHA);
    require_sha(&roots.1, IMAGE_SD_SHA);
    require_sha(&roots.2, MEDIA_SHA);
    require_sha(&roots.3, INFRA_SHA);
    let tmp = tempfile::tempdir().unwrap();
    let foreman = tmp.path().join("foreman");
    let image_sd = tmp.path().join("image-sd");
    let media = tmp.path().join("keepsake-media");
    let infra = tmp.path().join("dpk-infra");
    add_worktree(&roots.0, &foreman, FOREMAN_SHA);
    add_worktree(&roots.1, &image_sd, IMAGE_SD_SHA);
    add_worktree(&roots.2, &media, MEDIA_SHA);
    add_worktree(&roots.3, &infra, INFRA_SHA);
    Corpus {
        _tmp: tmp,
        foreman,
        image_sd,
        media,
        infra,
        roots,
    }
}

fn index_four(store: &Path, corpus: &Corpus, infra: &Path) {
    index_repo(store, &corpus.foreman, "foreman");
    index_repo(store, &corpus.image_sd, "image-sd");
    index_repo(store, &corpus.media, "keepsake-media");
    index_repo(store, infra, "dpk-infra");
}

fn golden_opt_in() -> bool {
    std::env::var("CODEINTEL_GOLDEN_CORPUS").ok().as_deref() == Some("1")
}

fn assert_pinned_narrated_stubs(foreman: &Path) {
    let routes = foreman.join("backend/app/api/routes/narrated_poems.py");
    let worker = foreman.join("backend/app/workers/narrated_poems_worker.py");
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
fn golden_corpus_required_results_and_overlays() {
    if !golden_opt_in() {
        return;
    }
    let corpus = checkout_corpus();
    assert_pinned_narrated_stubs(&corpus.foreman);
    let store = tempfile::tempdir().unwrap();
    index_four(store.path(), &corpus, &corpus.infra);

    let arch = Architecture::open(store.path()).unwrap();
    let runtime = arch
        .runtime(&[
            "foreman".into(),
            "image-sd".into(),
            "keepsake-media".into(),
            "dpk-infra".into(),
        ])
        .unwrap();
    assert_eq!(runtime.source_files_opened, 0);
    assert_eq!(runtime.primary_source, "bindb");
    assert!(runtime.missing_required_repos.is_empty(), "{runtime:?}");
    for (repo, sha) in [
        ("foreman", FOREMAN_SHA),
        ("image-sd", IMAGE_SD_SHA),
        ("keepsake-media", MEDIA_SHA),
        ("dpk-infra", INFRA_SHA),
    ] {
        assert!(
            runtime
                .indexed_shas
                .iter()
                .any(|f| f.repo == repo && f.indexed_sha.as_deref() == Some(sha)),
            "missing indexed sha {repo} {sha}: {:?}",
            runtime.indexed_shas
        );
    }

    // Result 2: direct video clients extracted even without Foreman URL bindings.
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.evidence_path.ends_with("keepsake_sd_client.py")
                && e.method == "POST"
                && e.path_template == "/v1/video/jobs"
        }),
        "direct video submit missing: {:?}",
        runtime.edges
    );
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.evidence_path.ends_with("keepsake_sd_client.py")
                && e.method == "GET"
                && e.path_template.contains("/v1/video/jobs/")
        }),
        "direct video poll missing: {:?}",
        runtime.edges
    );

    // Result 1: gateway clients extracted; original corpus must not verify Foreman media URL.
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.evidence_path.ends_with("keepsake_media_client.py")
                && e.method == "POST"
                && e.path_template == "/jobs"
        }),
        "gateway submit missing: {:?}",
        runtime.edges
    );
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.evidence_path.ends_with("keepsake_media_client.py")
                && e.method == "GET"
                && e.path_template.contains("/jobs/")
        }),
        "gateway poll missing: {:?}",
        runtime.edges
    );
    assert!(
        runtime.edges.iter().all(|e| {
            !(e.from_repo == "foreman"
                && (e.location_key == "KEEPSAKE_SD_URL" || e.location_key == "KEEPSAKE_MEDIA_URL")
                && e.confidence == "verified_static")
        }),
        "original corpus must keep Foreman KEEPSAKE_* deployment unknown: {:?}",
        runtime.edges
    );

    // Result 3: gateway to inference, verified when Helm binds KEEPSAKE_SD_URL.
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "keepsake-media"
                && e.to_repo == "image-sd"
                && e.method == "POST"
                && e.path_template == "/v1/video/jobs"
                && e.location_key == "KEEPSAKE_SD_URL"
                && e.confidence == "verified_static"
                && (e.context == "dev" || e.context == "qa")
                && e.alias_chart.contains("keepsake-sd-api")
        }),
        "gateway video hop: {:?}",
        runtime.edges
    );
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "keepsake-media"
                && e.to_repo == "image-sd"
                && e.method == "POST"
                && e.path_template == "/v1/image/generate-panel"
                && e.location_key == "KEEPSAKE_SD_URL"
        }),
        "gateway image hop: {:?}",
        runtime.edges
    );

    // Result 4: storyboard QA overlay can verify; original Foreman chart has the binding.
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.evidence_path
                    .ends_with("storyboard_generation_service.py")
                && e.path_template == "/v1/image/generate-panel"
                && e.location_key == "STORYBOARD_INFERENCE_URL"
        }),
        "storyboard client missing: {:?}",
        runtime.edges
    );
    assert!(
        runtime.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.to_repo == "image-sd"
                && e.location_key == "STORYBOARD_INFERENCE_URL"
                && e.confidence == "verified_static"
                && e.context == "qa"
        }),
        "storyboard QA verification missing: {:?}",
        runtime.edges
    );
    assert!(
        runtime.edges.iter().all(|e| {
            !(e.location_key == "STORYBOARD_INFERENCE_URL"
                && e.context == "dev"
                && e.confidence == "verified_static")
        }),
        "dev NodePort storyboard URL must not verify as cluster Service: {:?}",
        runtime.edges
    );

    // Result 5: SD_MODEL_ID feeds image and video through two distinct call sites.
    let model = arch.plan("SD_MODEL_ID").unwrap();
    assert_eq!(model.source_files_opened, 0);
    let model_uses: Vec<_> = model
        .runtime_evidence
        .bindings
        .iter()
        .filter(|b| {
            b.key == "SD_MODEL_ID" && b.kind == "config_use" && b.file_path.ends_with("app.py")
        })
        .collect();
    let mut model_lines: Vec<u32> = model_uses.iter().map(|b| b.line).collect();
    model_lines.sort();
    model_lines.dedup();
    assert!(
        model_lines.len() >= 2,
        "need distinct image and video SD_MODEL_ID call sites: {:?}",
        model.runtime_evidence.bindings
    );
    assert!(
        model_uses.iter().any(|b| {
            b.structural_value == "generate_panel_endpoint"
                || b.structural_value == "_parse_options"
        }),
        "image SD_MODEL_ID flow missing: {model_uses:?}"
    );
    assert!(
        model_uses
            .iter()
            .any(|b| b.structural_value == "submit_video_job"),
        "video SD_MODEL_ID flow missing: {model_uses:?}"
    );

    // Result 6: file:// / as_uri transfer is a finding; test literal is not a producer.
    assert!(
        runtime.incompatible_contracts.iter().any(|f| {
            f.producer_repo == "image-sd"
                && (f.consumer_repo == "keepsake-media" || f.consumer_repo == "foreman")
                && f.producer_path.contains("wan2_pipeline.py")
                && f.kind == "incompatible_cross_container"
                && !f.producer_sha.is_empty()
                && f.producer_line > 0
                && !f.forwarder_path.is_empty()
                && f.forwarder_line > 0
                && !f.consumer_path.is_empty()
                && f.consumer_line > 0
        }),
        "file:// finding missing: {:?}",
        runtime.incompatible_contracts
    );
    assert!(
        runtime.incompatible_contracts.iter().all(|f| {
            !f.producer_path.contains("tests/") && !f.asset.contains("/tmp/video.mp4")
        }),
        "test-only file URL must not produce findings: {:?}",
        runtime.incompatible_contracts
    );

    // Result 7: original corpus has neither Foreman URL, so demo is selected.
    assert!(
        runtime
            .provider_selection
            .iter()
            .any(|p| { p.repo == "foreman" && p.priority.len() >= 2 && p.selected == "demo" }),
        "demo selection missing: {:?}",
        runtime.provider_selection
    );
    assert!(
        runtime.edges.iter().all(|e| {
            !(e.from_repo == "foreman"
                && e.confidence == "verified_static"
                && (e.location_key == "KEEPSAKE_SD_URL" || e.location_key == "KEEPSAKE_MEDIA_URL"))
        }),
        "demo/unbound Foreman URLs must not confirm HTTP: {:?}",
        runtime.edges
    );

    // Result 8: narrated stub disconnected.
    assert!(
        runtime
            .disconnected_stubs
            .iter()
            .any(|s| { s.repo == "foreman" && s.function.ends_with("_run_stub_operation") }),
        "{:?}",
        runtime.disconnected_stubs
    );
    assert!(
        runtime.edges.iter().all(|e| {
            !(e.confidence == "verified_static"
                && e.evidence_path.contains("narrated_poems")
                && (e.to_repo == "keepsake-media" || e.to_repo == "image-sd"))
        }),
        "{:?}",
        runtime.edges
    );

    // Result 9: QA GPU on keepsake-sd-api.
    assert!(
        runtime.services.iter().any(|s| {
            s.context == "qa"
                && (s.repo_alias.contains("keepsake-sd-api")
                    || s.file_path.contains("keepsake-sd-api"))
                && s.resources
                    .iter()
                    .any(|r| r.resource == "nvidia.com/gpu" && r.quantity == "1")
        }),
        "QA GPU missing: {:?}",
        runtime
            .services
            .iter()
            .filter(|s| s.file_path.contains("keepsake-sd-api"))
            .collect::<Vec<_>>()
    );

    // Result 10: S3 declared on Foreman chart.
    let s3 = arch.plan("FOREMAN_S3_BUCKET").unwrap();
    assert!(
        s3.runtime_evidence
            .bindings
            .iter()
            .any(|b| b.key == "FOREMAN_S3_BUCKET" || b.key.contains("s3")),
        "{:?}",
        s3.runtime_evidence
    );

    // Result 11: crate federation stays crate-only on this Python/Helm store.
    let fed = arch.federation().unwrap();
    assert_eq!(fed.source_files_opened, 0);
    assert!(
        fed.dependency_graph.iter().all(|d| {
            !["foreman", "image-sd", "keepsake-media", "dpk-infra"].contains(&d.from_repo.as_str())
        }),
        "{fed:?}"
    );
    arch.close().unwrap();

    // Controlled overlays: verified Foreman deployment cases, original unknowns preserved above.
    let overlay_sd = tempfile::tempdir().unwrap();
    overlay_foreman(&corpus.infra, overlay_sd.path(), true, false);
    let store_sd = tempfile::tempdir().unwrap();
    index_four(store_sd.path(), &corpus, overlay_sd.path());
    let arch_sd = Architecture::open(store_sd.path()).unwrap();
    let runtime_sd = arch_sd.runtime(&[]).unwrap();
    assert!(
        runtime_sd.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.to_repo == "image-sd"
                && e.location_key == "KEEPSAKE_SD_URL"
                && e.path_template == "/v1/video/jobs"
                && e.confidence == "verified_static"
        }),
        "controlled SD overlay: {:?}",
        runtime_sd.edges
    );
    assert!(
        runtime_sd.edges.iter().all(|e| {
            !(e.from_repo == "foreman"
                && e.location_key == "KEEPSAKE_MEDIA_URL"
                && e.confidence == "verified_static")
        }),
        "SD overlay must not confirm gateway: {:?}",
        runtime_sd.edges
    );
    assert!(
        runtime_sd.provider_selection.iter().any(|p| {
            p.repo == "foreman"
                && p.selected == "KEEPSAKE_SD_URL"
                && (p.context == "dev" || p.context == "qa")
        }),
        "SD overlay must select the direct provider: {:?}",
        runtime_sd.provider_selection
    );
    arch_sd.close().unwrap();

    let overlay_both = tempfile::tempdir().unwrap();
    overlay_foreman(&corpus.infra, overlay_both.path(), true, true);
    let store_both = tempfile::tempdir().unwrap();
    index_four(store_both.path(), &corpus, overlay_both.path());
    let arch_both = Architecture::open(store_both.path()).unwrap();
    let runtime_both = arch_both.runtime(&[]).unwrap();
    assert!(
        runtime_both.provider_selection.iter().any(|p| {
            p.repo == "foreman"
                && p.selected == "KEEPSAKE_SD_URL"
                && (p.context == "dev" || p.context == "qa")
        }),
        "both URLs set: direct must win: {:?}",
        runtime_both.provider_selection
    );
    assert!(
        runtime_both.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.to_repo == "image-sd"
                && e.location_key == "KEEPSAKE_SD_URL"
                && e.confidence == "verified_static"
        }),
        "{:?}",
        runtime_both.edges
    );
    assert!(
        runtime_both.edges.iter().all(|e| {
            !(e.from_repo == "foreman"
                && e.location_key == "KEEPSAKE_MEDIA_URL"
                && e.confidence == "verified_static")
        }),
        "gateway must stay inactive when direct URL is set: {:?}",
        runtime_both.edges
    );
    arch_both.close().unwrap();

    let overlay_media = tempfile::tempdir().unwrap();
    overlay_foreman(&corpus.infra, overlay_media.path(), false, true);
    let store_media = tempfile::tempdir().unwrap();
    index_four(store_media.path(), &corpus, overlay_media.path());
    let arch_media = Architecture::open(store_media.path()).unwrap();
    let runtime_media = arch_media.runtime(&[]).unwrap();
    assert!(
        runtime_media.edges.iter().any(|e| {
            e.from_repo == "foreman"
                && e.to_repo == "keepsake-media"
                && e.location_key == "KEEPSAKE_MEDIA_URL"
                && e.path_template == "/jobs"
                && e.confidence == "verified_static"
        }),
        "controlled media overlay: {:?}",
        runtime_media.edges
    );
    assert!(
        runtime_media.provider_selection.iter().any(|p| {
            p.repo == "foreman"
                && p.selected == "KEEPSAKE_MEDIA_URL"
                && (p.context == "dev" || p.context == "qa")
        }),
        "media overlay must select the gateway provider: {:?}",
        runtime_media.provider_selection
    );
    arch_media.close().unwrap();
}

#[test]
fn missing_pinned_sha_fails_coverage() {
    if !golden_opt_in() {
        return;
    }
    let root = workspace_root().join("foreman");
    require_sha(&root, FOREMAN_SHA);
    let missing = "0000000000000000000000000000000000000000";
    let st = Command::new("git")
        .args(["cat-file", "-e", &format!("{missing}^{{commit}}")])
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(
        !st.success(),
        "zero SHA must be absent so coverage can fail closed"
    );
}

#[test]
fn binder_rust_federation_remains_crate_depends_on() {
    let lib = tempfile::tempdir().unwrap();
    let app = tempfile::tempdir().unwrap();
    fs::create_dir_all(lib.path().join("src")).unwrap();
    fs::create_dir_all(app.path().join("src")).unwrap();
    fs::write(
        lib.path().join("Cargo.toml"),
        "[package]\nname = \"libx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(lib.path().join("src/lib.rs"), "pub fn libx_fn() {}\n").unwrap();
    fs::write(
        app.path().join("Cargo.toml"),
        "[package]\nname = \"appx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nlibx = \"0.1\"\n",
    )
    .unwrap();
    fs::write(app.path().join("src/lib.rs"), "pub fn appx_fn() {}\n").unwrap();
    git(lib.path(), &["init", "-b", "master"]);
    git(lib.path(), &["add", "-A"]);
    git(lib.path(), &["commit", "-m", "init"]);
    git(app.path(), &["init", "-b", "master"]);
    git(app.path(), &["add", "-A"]);
    git(app.path(), &["commit", "-m", "init"]);
    let store = tempfile::tempdir().unwrap();
    index_repo(store.path(), lib.path(), "libs");
    index_repo(store.path(), app.path(), "apps");
    let arch = Architecture::open(store.path()).unwrap();
    let fed = arch.federation().unwrap();
    assert_eq!(fed.source_files_opened, 0);
    assert!(
        fed.dependency_graph
            .iter()
            .any(|d| d.from_repo == "apps" && d.to_crate == "libx"),
        "{fed:?}"
    );
    arch.close().unwrap();
}
