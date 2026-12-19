use crate::model::{ImportRecord, SymbolKind, Visibility};

/// Language-agnostic file IR produced by a parser plugin.
#[derive(Debug, Clone, Default)]
pub struct FileIr {
    pub language: String,
    pub module: Option<String>,
    pub crate_name: Option<String>,
    pub loc: u32,
    pub unwrap_count: u32,
    pub wildcard_imports: u32,
    pub parse_error: Option<String>,
    pub imports: Vec<ImportRecord>,
    pub symbols: Vec<SymbolIr>,
    pub calls: Vec<CallIr>,
    pub references: Vec<RefIr>,
    pub impls: Vec<ImplIr>,
    pub http_endpoints: Vec<HttpEndpointIr>,
    pub http_clients: Vec<HttpClientIr>,
    pub config_reads: Vec<ConfigReadIr>,
    pub storage_facts: Vec<StorageFactIr>,
    pub path_helpers: Vec<PathHelperIr>,
    pub location_helpers: Vec<LocationHelperIr>,
    pub name_binds: Vec<NameBindIr>,
    pub disconnected_stubs: Vec<DisconnectedStubIr>,
}

/// Server route extracted from source. URL text is already scrubbed.
#[derive(Debug, Clone)]
pub struct HttpEndpointIr {
    pub method: String,
    pub path_template: String,
    pub handler: String,
    pub line: u32,
    pub in_test: bool,
}

/// Client call extracted from source. URL text is already scrubbed.
#[derive(Debug, Clone)]
pub struct HttpClientIr {
    pub method: String,
    pub url_expr: String,
    pub path_template: String,
    pub library: String,
    pub caller: String,
    pub line: u32,
    pub col: u32,
    pub in_test: bool,
    /// `submit`, `poll`, or empty when unpaired.
    pub job_role: String,
}

/// Process env or settings read. Values are already scrubbed.
#[derive(Debug, Clone)]
pub struct ConfigReadIr {
    pub key: String,
    pub kind: String,
    pub structural_value: String,
    pub line: u32,
    pub in_test: bool,
}

/// Local path, `file://`, or S3 structural fact from source.
#[derive(Debug, Clone)]
pub struct StorageFactIr {
    pub kind: String,
    pub name: String,
    pub structural_value: String,
    pub role: String,
    pub line: u32,
    pub in_test: bool,
}

/// Helper that returns a route path template, used to resolve concatenated client URLs.
#[derive(Debug, Clone)]
pub struct PathHelperIr {
    pub function: String,
    pub path_template: String,
    pub line: u32,
    pub in_test: bool,
}

/// Helper that returns a settings/env location key.
#[derive(Debug, Clone)]
pub struct LocationHelperIr {
    pub function: String,
    pub key: String,
    pub line: u32,
    pub in_test: bool,
}

/// Assignment `name = callee(...)` or `name = KEY` inside a function.
#[derive(Debug, Clone)]
pub struct NameBindIr {
    pub function: String,
    pub name: String,
    pub callee: String,
    pub line: u32,
    pub in_test: bool,
}

#[derive(Debug, Clone)]
pub struct SymbolIr {
    pub name: String,
    pub qualname: String,
    pub kind: SymbolKind,
    pub visibility: Visibility,
    pub parent_qualname: Option<String>,
    pub loc: u32,
    pub complexity: u32,
    pub start_line: u32,
    pub end_line: u32,
    pub in_test: bool,
    pub exact_hash: Option<String>,
    pub structural_hash: Option<String>,
}

/// Function whose body is a disconnected stub path, with no HTTP client call.
#[derive(Debug, Clone)]
pub struct DisconnectedStubIr {
    pub function: String,
    pub reason: String,
    pub line: u32,
    pub in_test: bool,
}

#[derive(Debug, Clone)]
pub struct CallIr {
    pub caller_qualname: String,
    pub callee: String,
}

#[derive(Debug, Clone)]
pub struct RefIr {
    pub source_qualname: String,
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct ImplIr {
    pub type_name: String,
    pub trait_name: Option<String>,
    pub file_module: String,
}

pub trait LanguageParser: Send + Sync {
    fn language(&self) -> &'static str;
    fn can_parse(&self, path: &str) -> bool;
    fn parse(&self, path: &str, source: &str) -> FileIr;
}

pub fn detect_language(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".rs") {
        "rust"
    } else if lower.ends_with(".py") {
        "python"
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        "typescript"
    } else if lower.ends_with(".js") || lower.ends_with(".jsx") {
        "javascript"
    } else if lower.ends_with(".go") {
        "go"
    } else {
        "unknown"
    }
}
