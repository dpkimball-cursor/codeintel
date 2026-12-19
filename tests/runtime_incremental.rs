use codeintel::indexer::{index, open_store, IndexOptions};
use codeintel::model::{HttpEndpointRecord, RuntimeEdgeRecord};
use codeintel::runtime::runtime_index_status;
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

fn index_repo(store: &Path, repo: &Path, name: &str) -> codeintel::indexer::IndexStats {
    index(IndexOptions {
        repo_root: repo.to_path_buf(),
        store_path: store.to_path_buf(),
        name: Some(name.into()),
    })
    .unwrap()
}

fn endpoints(store: &Path, repo: &str) -> Vec<HttpEndpointRecord> {
    let db = open_store(store).unwrap();
    let mut out = Vec::new();
    for v in db.list(&codeintel::ids::prefix_http_ep(repo)).unwrap() {
        out.push(serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap());
    }
    db.close().unwrap();
    out
}

fn edges(store: &Path) -> Vec<RuntimeEdgeRecord> {
    let db = open_store(store).unwrap();
    let mut out = Vec::new();
    for v in db.list(&codeintel::ids::prefix_runtime()).unwrap() {
        out.push(serde_json::from_slice(v.payload.as_ref().unwrap()).unwrap());
    }
    db.close().unwrap();
    out
}

fn write_server(dir: &Path, route: &str) {
    fs::write(
        dir.join("app.py"),
        format!(
            "from fastapi import FastAPI\napp = FastAPI()\n@app.post(\"{route}\")\ndef submit():\n    pass\n"
        ),
    )
    .unwrap();
}

fn write_client(dir: &Path, route: &str) {
    fs::write(
        dir.join("client.py"),
        format!("import httpx\ndef submit():\n    return httpx.post(\"http://svc-a{route}\")\n"),
    )
    .unwrap();
}

#[test]
fn same_sha_backfill_restores_missing_runtime_facts() {
    let store = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    write_server(repo.path(), "/jobs");
    fs::write(
        repo.path().join("gone.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/gone\")\ndef gone():\n    pass\n",
    )
    .unwrap();
    init_commit(repo.path());
    index_repo(store.path(), repo.path(), "svc-a");
    assert!(!endpoints(store.path(), "svc-a").is_empty());

    let db = open_store(store.path()).unwrap();
    let mut tx = bindb::Transaction::new();
    tx.delete_object(codeintel::ids::runtime_schema_id("svc-a"));
    for v in db.list(&codeintel::ids::prefix_http_ep("svc-a")).unwrap() {
        tx.delete_object(v.object_id.clone());
    }
    db.commit_buffered(tx, "codeintel", "drop runtime facts")
        .unwrap();
    db.close().unwrap();
    assert!(endpoints(store.path(), "svc-a").is_empty());

    fs::write(repo.path().join("README.md"), "unrelated\n").unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "unrelated"]);
    fs::remove_file(repo.path().join("gone.py")).unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "drop gone"]);

    let stats = index_repo(store.path(), repo.path(), "svc-a");
    assert!(!stats.skipped, "{stats:?}");
    let eps = endpoints(store.path(), "svc-a");
    assert!(eps.iter().any(|e| e.path_template == "/jobs"), "{eps:?}");
    assert!(eps.iter().all(|e| e.path_template != "/gone"), "{eps:?}");
    let sha = git_sha(repo.path());
    assert!(eps.iter().all(|e| e.sha == sha), "{eps:?}");
    let again = index_repo(store.path(), repo.path(), "svc-a");
    assert!(again.skipped, "{again:?}");
}

#[test]
fn unrelated_commit_stamps_unchanged_runtime_evidence_sha() {
    let store = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    write_server(repo.path(), "/jobs");
    init_commit(repo.path());
    index_repo(store.path(), repo.path(), "svc-a");
    let before = endpoints(store.path(), "svc-a");
    assert!(!before.is_empty());

    fs::write(repo.path().join("README.md"), "unrelated\n").unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "unrelated"]);
    let stats = index_repo(store.path(), repo.path(), "svc-a");
    assert!(!stats.skipped, "{stats:?}");
    assert!(stats.files_indexed <= 1, "{stats:?}");
    let sha = git_sha(repo.path());
    let eps = endpoints(store.path(), "svc-a");
    assert!(eps.iter().any(|e| e.path_template == "/jobs"), "{eps:?}");
    assert!(eps.iter().all(|e| e.sha == sha), "{eps:?}");
}

fn git_sha(dir: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn second_same_sha_index_is_noop() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    write_server(server.path(), "/jobs");
    write_client(caller.path(), "/jobs");
    init_commit(server.path());
    init_commit(caller.path());
    index_repo(store.path(), server.path(), "svc-a");
    index_repo(store.path(), caller.path(), "caller");
    assert!(
        !edges(store.path()).is_empty(),
        "noop fixture needs a nonempty runtime graph"
    );
    let db = open_store(store.path()).unwrap();
    let before = db.head().unwrap();
    db.close().unwrap();
    let stats = index_repo(store.path(), caller.path(), "caller");
    assert!(stats.skipped, "{stats:?}");
    assert_eq!(stats.files_indexed, 0);
    let db = open_store(store.path()).unwrap();
    let after = db.head().unwrap();
    db.close().unwrap();
    assert_eq!(
        before, after,
        "clean same-SHA skip must not rewrite the graph"
    );
}

#[test]
fn edit_and_delete_tombstone_runtime_facts() {
    let store = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    write_server(repo.path(), "/jobs");
    init_commit(repo.path());
    index_repo(store.path(), repo.path(), "svc-a");
    write_server(repo.path(), "/v1/jobs");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "edit"]);
    index_repo(store.path(), repo.path(), "svc-a");
    let eps = endpoints(store.path(), "svc-a");
    assert!(eps.iter().any(|e| e.path_template == "/v1/jobs"), "{eps:?}");
    assert!(eps.iter().all(|e| e.path_template != "/jobs"), "{eps:?}");

    fs::remove_file(repo.path().join("app.py")).unwrap();
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "delete"]);
    index_repo(store.path(), repo.path(), "svc-a");
    assert!(endpoints(store.path(), "svc-a").is_empty());
}

#[test]
fn peer_reindex_relinks_without_caller_sha_change() {
    let store = tempfile::tempdir().unwrap();
    let server = tempfile::tempdir().unwrap();
    let caller = tempfile::tempdir().unwrap();
    write_server(server.path(), "/jobs");
    write_client(caller.path(), "/jobs");
    init_commit(server.path());
    init_commit(caller.path());
    index_repo(store.path(), caller.path(), "caller");
    index_repo(store.path(), server.path(), "svc-a");
    assert!(
        edges(store.path())
            .iter()
            .any(|e| e.from_repo == "caller" && e.to_repo == "svc-a"),
        "{:?}",
        edges(store.path())
    );

    write_server(server.path(), "/other");
    git(server.path(), &["add", "."]);
    git(server.path(), &["commit", "-m", "peer"]);
    index_repo(store.path(), server.path(), "svc-a");
    assert!(
        edges(store.path()).iter().all(|e| !(e.from_repo == "caller"
            && e.path_template == "/jobs"
            && e.to_repo == "svc-a")),
        "{:?}",
        edges(store.path())
    );
}

#[test]
fn index_order_does_not_change_runtime_edges() {
    let a1 = tempfile::tempdir().unwrap();
    let b1 = tempfile::tempdir().unwrap();
    let a2 = tempfile::tempdir().unwrap();
    let b2 = tempfile::tempdir().unwrap();
    write_server(a1.path(), "/jobs");
    write_client(b1.path(), "/jobs");
    write_server(a2.path(), "/jobs");
    write_client(b2.path(), "/jobs");
    init_commit(a1.path());
    init_commit(b1.path());
    init_commit(a2.path());
    init_commit(b2.path());

    let s1 = tempfile::tempdir().unwrap();
    index_repo(s1.path(), a1.path(), "svc-a");
    index_repo(s1.path(), b1.path(), "caller");
    let s2 = tempfile::tempdir().unwrap();
    index_repo(s2.path(), b2.path(), "caller");
    index_repo(s2.path(), a2.path(), "svc-a");

    let mut e1: Vec<_> = edges(s1.path())
        .into_iter()
        .map(|e| (e.from_repo, e.to_repo, e.path_template, e.confidence))
        .collect();
    let mut e2: Vec<_> = edges(s2.path())
        .into_iter()
        .map(|e| (e.from_repo, e.to_repo, e.path_template, e.confidence))
        .collect();
    e1.sort();
    e2.sort();
    assert_eq!(e1, e2);
}

#[test]
fn missing_required_repos_and_unknown_freshness_are_reported() {
    let store = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    write_server(repo.path(), "/jobs");
    init_commit(repo.path());
    index_repo(store.path(), repo.path(), "svc-a");
    let db = open_store(store.path()).unwrap();
    let status = runtime_index_status(
        &db,
        &["svc-a".into(), "image-sd".into(), "dpk-infra".into()],
    )
    .unwrap();
    db.close().unwrap();
    assert_eq!(
        status.missing_required_repos,
        vec!["dpk-infra".to_string(), "image-sd".to_string()]
    );
    assert!(status
        .freshness
        .iter()
        .any(|f| f.repo == "svc-a" && f.status == "fresh"));

    fs::remove_dir_all(repo.path()).unwrap();
    let db = open_store(store.path()).unwrap();
    let status = runtime_index_status(&db, &["svc-a".into()]).unwrap();
    db.close().unwrap();
    assert!(
        status
            .freshness
            .iter()
            .any(|f| f.repo == "svc-a" && f.status == "freshness_unknown"),
        "{status:?}"
    );
}
