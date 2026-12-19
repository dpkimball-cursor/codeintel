use bindb::{EdgeId, ObjectId};
use sha2::{Digest, Sha256};

pub const SCHEME: &str = "code://";
pub const ACTOR: &str = "codeintel";
pub const NAMESPACE: &str = "code";

pub const REL_CONTAINS: &str = "CONTAINS";
pub const REL_DEFINED_IN: &str = "DEFINED_IN";
pub const REL_IMPORTS: &str = "IMPORTS";
pub const REL_CALLS: &str = "CALLS";
pub const REL_REFERENCES: &str = "REFERENCES";
pub const REL_IMPLEMENTS: &str = "IMPLEMENTS";
pub const REL_DEPENDS_ON: &str = "DEPENDS_ON";
pub const REL_AT_COMMIT: &str = "AT_COMMIT";
pub const REL_IN_REPO: &str = "IN_REPO";
pub const REL_PARENT_OF: &str = "PARENT_OF";
/// Written from issue_id → file_id when a commit subject references #NNN.
pub const REL_RESOLVES: &str = "RESOLVES";
/// Runtime HTTP hop. Distinct from crate `DEPENDS_ON`.
pub const REL_RUNTIME_HTTP: &str = "RUNTIME_HTTP";

pub fn repo_id(name: &str) -> ObjectId {
    ObjectId::new(format!("code://repo/{name}"))
}

pub fn commit_id(name: &str, sha: &str) -> ObjectId {
    ObjectId::new(format!("code://commit/{name}/{sha}"))
}

pub fn file_id(name: &str, path: &str) -> ObjectId {
    ObjectId::new(format!("code://file/{name}/{path}"))
}

pub fn module_id(name: &str, module: &str) -> ObjectId {
    ObjectId::new(format!("code://mod/{name}/{module}"))
}

pub fn crate_id(name: &str, crate_name: &str) -> ObjectId {
    ObjectId::new(format!("code://crate/{name}/{crate_name}"))
}

pub fn symbol_id(name: &str, qual: &str) -> ObjectId {
    ObjectId::new(format!("code://sym/{name}/{qual}"))
}

pub fn config_id(name: &str, path: &str, key: &str) -> ObjectId {
    ObjectId::new(format!("code://config/{name}/{path}/{key}"))
}

pub fn sync_id(name: &str) -> ObjectId {
    ObjectId::new(format!("code://sync/{name}"))
}

/// Marks that runtime extract facts for this feature have been written.
pub fn runtime_schema_id(name: &str) -> ObjectId {
    ObjectId::new(format!("code://runtime-schema/{name}"))
}

pub fn edge_id(rel: &str, from: &ObjectId, to: &ObjectId) -> EdgeId {
    let mut hasher = Sha256::new();
    hasher.update(rel.as_bytes());
    hasher.update([0u8]);
    hasher.update(from.0.as_bytes());
    hasher.update([0u8]);
    hasher.update(to.0.as_bytes());
    let digest = hasher.finalize();
    EdgeId::new(format!("code://e/{}", to_hex(&digest[..16])))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    to_hex(&digest)
}

pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn is_code_id(id: &ObjectId) -> bool {
    id.0.starts_with(SCHEME)
}

pub fn prefix_file(name: &str) -> String {
    format!("code://file/{name}/")
}

pub fn prefix_sym(name: &str) -> String {
    format!("code://sym/{name}/")
}

pub fn prefix_mod(name: &str) -> String {
    format!("code://mod/{name}/")
}

pub fn prefix_crate(name: &str) -> String {
    format!("code://crate/{name}/")
}

pub fn prefix_config(name: &str) -> String {
    format!("code://config/{name}/")
}

pub fn http_endpoint_id(repo: &str, path: &str, method: &str, route: &str, line: u32) -> ObjectId {
    ObjectId::new(format!(
        "code://http-ep/{repo}/{path}/{method}/{route}/{line}"
    ))
}

pub fn http_client_id(repo: &str, path: &str, line: u32, col: u32, method: &str) -> ObjectId {
    ObjectId::new(format!(
        "code://http-cl/{repo}/{path}/{line}/{col}/{method}"
    ))
}

pub fn prefix_http_ep(name: &str) -> String {
    format!("code://http-ep/{name}/")
}

pub fn prefix_http_cl(name: &str) -> String {
    format!("code://http-cl/{name}/")
}

pub fn config_binding_id(
    repo: &str,
    path: &str,
    kind: &str,
    key: &str,
    context: &str,
    line: u32,
) -> ObjectId {
    ObjectId::new(format!(
        "code://cfgbind/{repo}/{path}/{kind}/{key}/{context}/{line}"
    ))
}

pub fn prefix_cfgbind(name: &str) -> String {
    format!("code://cfgbind/{name}/")
}

pub fn workload_id(
    repo: &str,
    path: &str,
    kind: &str,
    name: &str,
    container: &str,
    context: &str,
    line: u32,
) -> ObjectId {
    ObjectId::new(format!(
        "code://workload/{repo}/{path}/{kind}/{name}/{container}/{context}/{line}"
    ))
}

pub fn prefix_workload(name: &str) -> String {
    format!("code://workload/{name}/")
}

pub fn resource_id(repo: &str, path: &str, resource: &str, context: &str, line: u32) -> ObjectId {
    ObjectId::new(format!(
        "code://resource/{repo}/{path}/{resource}/{context}/{line}"
    ))
}

pub fn prefix_resource(name: &str) -> String {
    format!("code://resource/{name}/")
}

pub fn storage_id(
    repo: &str,
    path: &str,
    kind: &str,
    name: &str,
    value: &str,
    line: u32,
) -> ObjectId {
    let token = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    ObjectId::new(format!(
        "code://storage/{repo}/{path}/{kind}/{name}/{token}/{line}"
    ))
}

pub fn prefix_storage(name: &str) -> String {
    format!("code://storage/{name}/")
}

pub fn path_helper_id(repo: &str, path: &str, function: &str, route: &str, line: u32) -> ObjectId {
    ObjectId::new(format!(
        "code://path-helper/{repo}/{path}/{function}/{route}/{line}"
    ))
}

pub fn prefix_path_helper(name: &str) -> String {
    format!("code://path-helper/{name}/")
}

pub fn location_helper_id(
    repo: &str,
    path: &str,
    function: &str,
    key: &str,
    line: u32,
) -> ObjectId {
    ObjectId::new(format!(
        "code://loc-helper/{repo}/{path}/{function}/{key}/{line}"
    ))
}

pub fn prefix_location_helper(name: &str) -> String {
    format!("code://loc-helper/{name}/")
}

pub fn name_bind_id(
    repo: &str,
    path: &str,
    function: &str,
    name: &str,
    callee: &str,
    line: u32,
) -> ObjectId {
    ObjectId::new(format!(
        "code://name-bind/{repo}/{path}/{function}/{name}/{callee}/{line}"
    ))
}

pub fn prefix_name_bind(name: &str) -> String {
    format!("code://name-bind/{name}/")
}

pub fn stub_id(repo: &str, path: &str, function: &str, line: u32) -> ObjectId {
    ObjectId::new(format!("code://stub/{repo}/{path}/{function}/{line}"))
}

pub fn prefix_stub(name: &str) -> String {
    format!("code://stub/{name}/")
}

pub fn runtime_edge_id(
    from_repo: &str,
    path: &str,
    line: u32,
    context: &str,
    to_repo: &str,
    route: &str,
) -> ObjectId {
    ObjectId::new(format!(
        "code://runtime/{from_repo}/{path}/{line}/{context}/{to_repo}/{route}"
    ))
}

pub fn prefix_runtime() -> String {
    "code://runtime/".into()
}

pub fn storage_finding_id(
    producer_repo: &str,
    consumer_repo: &str,
    context: &str,
    producer_path: &str,
    producer_line: u32,
) -> ObjectId {
    ObjectId::new(format!(
        "code://storage-finding/{producer_repo}/{consumer_repo}/{context}/{producer_path}/{producer_line}"
    ))
}

pub fn prefix_storage_finding() -> String {
    "code://storage-finding/".into()
}

pub fn prefix_commit(name: &str) -> String {
    format!("code://commit/{name}/")
}

pub fn issue_id(repo_name: &str, number: u64) -> ObjectId {
    ObjectId::new(format!("code://issue/{repo_name}/{number}"))
}

pub fn pr_id(repo_name: &str, number: u64) -> ObjectId {
    ObjectId::new(format!("code://pr/{repo_name}/{number}"))
}

pub fn doc_id(repo_name: &str, path: &str) -> ObjectId {
    ObjectId::new(format!("code://doc/{repo_name}/{path}"))
}

pub fn prefix_issue(name: &str) -> String {
    format!("code://issue/{name}/")
}

pub fn prefix_pr(name: &str) -> String {
    format!("code://pr/{name}/")
}

pub fn prefix_doc(name: &str) -> String {
    format!("code://doc/{name}/")
}

pub fn question_id(repo: &str, id: &str) -> ObjectId {
    let repo_seg = if repo.is_empty() { "cross" } else { repo };
    ObjectId::new(format!("code://question/{repo_seg}/{id}"))
}

pub fn prefix_question(repo: &str) -> String {
    let repo_seg = if repo.is_empty() { "cross" } else { repo };
    format!("code://question/{repo_seg}/")
}

pub const PREFIX_ALL_QUESTIONS: &str = "code://question/";
pub const PREFIX_ALL_CRATES: &str = "code://crate/";
pub const PREFIX_ALL_REPOS: &str = "code://repo/";
pub const PREFIX_ALL_COMMITS: &str = "code://commit/";

pub fn skill_id(namespace: &str, name: &str) -> ObjectId {
    ObjectId::new(format!("code://skill/{namespace}/{name}"))
}

pub fn prefix_skill(namespace: &str) -> String {
    format!("code://skill/{namespace}/")
}

pub const PREFIX_ALL_SKILLS: &str = "code://skill/";

/// Short technical terms that are meaningful despite being < 4 chars.
/// Indexed and matched regardless of the standard length filter.
pub const SHORT_TECHNICAL_TERMS: &[&str] = &[
    "api", "cli", "sdk", "llm", "rag", "gpu", "cpu", "pr", "ci", "cd", "gh", "url", "uri", "git",
    "rpc", "grpc", "http", "json", "toml", "yaml", "wasm", "fn",
];

/// `code://crate/{repo}/{crate}` → `(repo, crate)`.
pub fn parse_crate_id(id: &ObjectId) -> Option<(String, String)> {
    let rest = id.0.strip_prefix(PREFIX_ALL_CRATES)?;
    let (repo, crate_name) = rest.split_once('/')?;
    if repo.is_empty() || crate_name.is_empty() {
        return None;
    }
    Some((repo.to_string(), crate_name.to_string()))
}

/// `code://commit/{repo}/{sha}` → `(repo, sha)`.
pub fn parse_commit_id(id: &ObjectId) -> Option<(String, String)> {
    let rest = id.0.strip_prefix(PREFIX_ALL_COMMITS)?;
    let (repo, sha) = rest.split_once('/')?;
    if repo.is_empty() || sha.is_empty() {
        return None;
    }
    Some((repo.to_string(), sha.to_string()))
}
