use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Module,
    Namespace,
    Type,
    Trait,
    Struct,
    Enum,
    Union,
    Function,
    Method,
    Constant,
    Static,
    Field,
    Impl,
    Use,
    Macro,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    Crate,
    Restricted,
    Private,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoRecord {
    pub name: String,
    pub root: String,
    pub default_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitRecord {
    pub sha: String,
    pub repository: String,
    pub timestamp: String,
    pub branch: String,
    /// bindb commit at which this Git SHA's graph is queryable via as_of.
    #[serde(default)]
    pub bindb_commit: Option<bindb::CommitId>,
    #[serde(default)]
    pub crate_names: Vec<String>,
    #[serde(default)]
    pub file_paths: Vec<String>,
    #[serde(default)]
    pub symbol_qualnames: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub path: String,
    pub language: String,
    pub hash: String,
    pub module: Option<String>,
    pub crate_name: Option<String>,
    pub loc: u32,
    pub parse_error: Option<String>,
    pub unwrap_count: u32,
    pub wildcard_imports: u32,
    pub symbol_ids: Vec<String>,
    pub edge_ids: Vec<String>,
    #[serde(default)]
    pub config_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleRecord {
    pub path: String,
    pub crate_name: String,
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrateRecord {
    pub name: String,
    pub manifest_path: String,
    #[serde(default)]
    pub repository: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolRecord {
    pub name: String,
    pub qualname: String,
    pub kind: SymbolKind,
    pub visibility: Visibility,
    pub parent_symbol: Option<String>,
    pub file_path: String,
    pub module: String,
    pub crate_name: String,
    pub loc: u32,
    pub complexity: u32,
    pub start_line: u32,
    pub end_line: u32,
    pub in_test: bool,
    pub exact_hash: Option<String>,
    pub structural_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBookmark {
    pub repository: String,
    pub sha: String,
    pub branch: String,
    pub indexed_files: u64,
    pub parsed_files: u64,
    pub skipped_unchanged: u64,
    pub symbol_count: u64,
    pub source_bytes: u64,
    pub model_bytes: u64,
    pub initial_index_ms: Option<u64>,
    pub last_incremental_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportRecord {
    pub path: String,
    pub is_wildcard: bool,
    pub is_crate_local: bool,
}

/// HTTP server route extracted at index time. URL fields are scrubbed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpEndpointRecord {
    pub file_path: String,
    pub method: String,
    pub path_template: String,
    pub handler: String,
    pub line: u32,
    pub in_test: bool,
    pub sha: String,
}

/// HTTP client call extracted at index time. URL fields are scrubbed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpClientRecord {
    pub file_path: String,
    pub method: String,
    pub url_expr: String,
    pub path_template: String,
    pub library: String,
    pub caller: String,
    pub line: u32,
    #[serde(default)]
    pub col: u32,
    pub in_test: bool,
    pub job_role: String,
    pub sha: String,
}

/// Flattened key from `dpk.toml` (and later other manifests). Values are tokens, not blobs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigKeyRecord {
    pub file_path: String,
    pub key: String,
    #[serde(default)]
    pub value_tokens: Vec<String>,
}

/// Config binding with a scrubbed structural value. Missing values are `unknown`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigBindingRecord {
    pub file_path: String,
    pub key: String,
    pub kind: String,
    pub structural_value: String,
    pub context: String,
    pub chart: String,
    pub propagates_to: String,
    pub line: u32,
    pub sha: String,
}

/// Kubernetes workload or Service extracted from Git Helm/manifests.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkloadRecord {
    pub file_path: String,
    pub kind: String,
    pub name: String,
    pub chart: String,
    pub image: String,
    pub ports: Vec<String>,
    /// Image repository or chart leaf from indexed evidence. Not a corpus mapping.
    pub repo_alias: String,
    /// Process module from the container command, when declared (`pkg.mod:app`).
    #[serde(default)]
    pub module: String,
    #[serde(default)]
    pub container: String,
    pub context: String,
    pub line: u32,
    pub sha: String,
}

/// Declared resource request or limit, including `nvidia.com/gpu`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceRecord {
    pub file_path: String,
    pub workload: String,
    pub resource: String,
    pub quantity: String,
    pub context: String,
    pub line: u32,
    pub sha: String,
}

/// Storage contract: local path, volume, `file://`, or S3 structural names.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageContractRecord {
    pub file_path: String,
    pub kind: String,
    pub name: String,
    pub structural_value: String,
    pub role: String,
    pub in_test: bool,
    pub context: String,
    pub line: u32,
    pub sha: String,
}

/// Cross-repo runtime hop with confidence and evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeEdgeRecord {
    pub from_repo: String,
    pub to_repo: String,
    pub method: String,
    pub path_template: String,
    pub location_key: String,
    pub location_value: String,
    pub confidence: String,
    pub context: String,
    pub alias_chart: String,
    pub alias_image: String,
    pub evidence_path: String,
    pub evidence_line: u32,
    #[serde(default)]
    pub evidence_col: u32,
    pub evidence_sha: String,
    #[serde(default)]
    pub config_repo: String,
    #[serde(default)]
    pub config_path: String,
    #[serde(default)]
    pub config_line: u32,
    #[serde(default)]
    pub config_sha: String,
    #[serde(default)]
    pub helper_function: String,
    #[serde(default)]
    pub helper_path: String,
    #[serde(default)]
    pub helper_line: u32,
    #[serde(default)]
    pub helper_sha: String,
    #[serde(default)]
    pub target_repo: String,
    #[serde(default)]
    pub target_path: String,
    #[serde(default)]
    pub target_line: u32,
    #[serde(default)]
    pub target_sha: String,
}

/// Storage contract finding, including incompatible cross-container transfers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageFindingRecord {
    pub producer_repo: String,
    pub consumer_repo: String,
    pub kind: String,
    pub detail: String,
    pub context: String,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub producer_path: String,
    #[serde(default)]
    pub producer_line: u32,
    #[serde(default)]
    pub producer_sha: String,
    #[serde(default)]
    pub consumer_path: String,
    #[serde(default)]
    pub consumer_line: u32,
    #[serde(default)]
    pub consumer_sha: String,
    #[serde(default)]
    pub asset: String,
    #[serde(default)]
    pub forwarder_repo: String,
    #[serde(default)]
    pub forwarder_path: String,
    #[serde(default)]
    pub forwarder_line: u32,
    #[serde(default)]
    pub forwarder_sha: String,
}

/// Indexed disconnected execution path with no outbound provider call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StubRecord {
    pub file_path: String,
    pub function: String,
    pub reason: String,
    pub line: u32,
    pub in_test: bool,
    pub sha: String,
}

/// Function that returns a path template for helper-generated client URLs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathHelperRecord {
    pub file_path: String,
    pub function: String,
    pub path_template: String,
    pub line: u32,
    pub in_test: bool,
    pub sha: String,
}

/// Function that returns a settings/env location key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocationHelperRecord {
    pub file_path: String,
    pub function: String,
    pub key: String,
    pub line: u32,
    pub in_test: bool,
    pub sha: String,
}

/// Local assignment that binds a name to a helper or location key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NameBindRecord {
    pub file_path: String,
    pub function: String,
    pub name: String,
    pub callee: String,
    pub line: u32,
    pub in_test: bool,
    pub sha: String,
}

/// GitHub issue fetched via `gh issue list`. Stored per codeintel repo name.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueRecord {
    pub number: u64,
    pub title: String,
    /// Body truncated to 2000 chars at index time.
    pub body: String,
    pub url: String,
    pub state: String,
    pub labels: Vec<String>,
    /// Full GitHub repo name, e.g. "owner/repo".
    pub github_repo: String,
    /// codeintel repo name, e.g. "binder-ai".
    pub repo_name: String,
    /// Words (≥ 4 chars) extracted from title + body for semantic matching.
    pub tokens: Vec<String>,
}

/// Markdown document indexed for content-based semantic search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocRecord {
    pub path: String,
    pub repo: String,
    /// First `# Heading`, frontmatter `title:`, or the filename stem.
    pub title: String,
    /// "spec", "claude_md", "readme", or "doc".
    pub kind: String,
    /// Words (≥ 4 chars) extracted from headings and body text.
    pub tokens: Vec<String>,
    /// First non-heading paragraph, or frontmatter `description:`.
    #[serde(default)]
    pub description: String,
    /// Frontmatter `category:` or path-inferred category.
    #[serde(default)]
    pub category: String,
    /// Frontmatter `use_cases:` list.
    #[serde(default)]
    pub use_cases: Vec<String>,
    /// Structural compliance issues detected at index time (missing frontmatter, bad headings, etc.).
    #[serde(default)]
    pub compliance_issues: Vec<String>,
}

/// Pre-authored Q&A pair for pre-implementation guidance.
/// Stored under `code://question/{repo}/{id}` or `code://question/cross/{id}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuestionStatus {
    #[default]
    Active,
    Retired,
    Deleted,
}

fn default_question_version() -> u64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestionRecord {
    pub id: String,
    /// codeintel repo name this question is scoped to, or "" for cross-repo.
    pub repo: String,
    pub question: String,
    pub answer: String,
    /// Tokens (≥ 4 chars) from question + answer text for overlap matching.
    pub tags: Vec<String>,
    #[serde(default)]
    pub status: QuestionStatus,
    #[serde(default = "default_question_version")]
    pub version: u64,
    /// Alternate phrasings that share the canonical answer (S1b).
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// GitHub pull request fetched via `gh pr list`. Stored per codeintel repo name.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullRequestRecord {
    pub number: u64,
    pub title: String,
    /// Body truncated to 2000 chars at index time.
    pub body: String,
    pub url: String,
    /// "open", "closed", or "merged".
    pub state: String,
    pub labels: Vec<String>,
    pub merged: bool,
    /// Full GitHub repo name, e.g. "owner/repo".
    pub github_repo: String,
    /// codeintel repo name, e.g. "binder-ai".
    pub repo_name: String,
    /// Words (≥ 4 chars) extracted from title + body for semantic matching.
    pub tokens: Vec<String>,
}

/// A Cursor/Claude skill file (.cursor/skills/*/SKILL.md or .claude/skills/*/SKILL.md)
/// indexed for semantic discovery via plan().
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    /// The `name:` field from SKILL.md frontmatter.
    pub name: String,
    /// Path relative to the skills root dir, e.g. "codeintel-query/SKILL.md".
    pub path: String,
    /// The `description:` field from SKILL.md frontmatter (multi-line ok).
    pub description: String,
    /// Words (≥ 4 chars) extracted from name + description for token matching.
    pub tokens: Vec<String>,
    /// Namespace supplied at index time, e.g. "my-workspace".
    pub namespace: String,
}
