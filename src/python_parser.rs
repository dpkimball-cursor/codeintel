use crate::model::{SymbolKind, Visibility};
use crate::parser::{FileIr, HttpClientIr, HttpEndpointIr, LanguageParser, SymbolIr};
use crate::redact::scrub_http_text;
use tree_sitter::{Node, Parser};

pub struct PythonParser {
    /// Module path derived from file path relative to repo root.
    pub module_path: String,
    /// Crate/package name (falls back to repo name for files without Cargo.toml).
    pub crate_name: String,
}

impl LanguageParser for PythonParser {
    fn language(&self) -> &'static str {
        "python"
    }

    fn can_parse(&self, path: &str) -> bool {
        path.ends_with(".py")
    }

    fn parse(&self, path: &str, source: &str) -> FileIr {
        let loc = source.lines().count() as u32;
        let in_test_file = is_test_path(path);
        let mut parser = Parser::new();
        if parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .is_err()
        {
            return FileIr {
                language: "python".into(),
                parse_error: Some("python language".into()),
                loc,
                ..FileIr::default()
            };
        }
        let Some(tree) = parser.parse(source, None) else {
            return FileIr {
                language: "python".into(),
                parse_error: Some("parse failed".into()),
                loc,
                ..FileIr::default()
            };
        };
        let root = tree.root_node();
        let bytes = source.as_bytes();
        let mut symbols = Vec::new();
        let mut endpoints = Vec::new();
        let mut clients = Vec::new();
        walk(
            root,
            bytes,
            &self.module_path,
            None,
            in_test_file,
            &mut symbols,
            &mut endpoints,
            &mut clients,
        );
        pair_submit_poll(&mut clients);
        FileIr {
            language: "python".into(),
            module: Some(self.module_path.clone()),
            crate_name: Some(self.crate_name.clone()),
            loc,
            symbols,
            http_endpoints: endpoints,
            http_clients: clients,
            parse_error: if root.has_error() {
                Some("python parse error".into())
            } else {
                None
            },
            ..FileIr::default()
        }
    }
}

fn is_test_path(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p.contains("/tests/")
        || p.starts_with("tests/")
        || p.rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("test_") || n.ends_with("_test.py"))
}

#[allow(clippy::too_many_arguments)]
fn walk(
    node: Node,
    src: &[u8],
    module: &str,
    class_name: Option<&str>,
    in_test_file: bool,
    symbols: &mut Vec<SymbolIr>,
    endpoints: &mut Vec<HttpEndpointIr>,
    clients: &mut Vec<HttpClientIr>,
) {
    match node.kind() {
        "class_definition" => {
            if let Some(name) = field_text(node, "name", src) {
                let qualname = format!("{module}.{name}");
                let line = node.start_position().row as u32 + 1;
                symbols.push(symbol(
                    &name,
                    &qualname,
                    SymbolKind::Struct,
                    None,
                    line,
                    in_test_file || name.starts_with("Test"),
                ));
                if let Some(body) = node.child_by_field_name("body") {
                    let mut c = body.walk();
                    for child in body.children(&mut c) {
                        walk(
                            child,
                            src,
                            module,
                            Some(&name),
                            in_test_file,
                            symbols,
                            endpoints,
                            clients,
                        );
                    }
                }
                return;
            }
        }
        "function_definition" => {
            if let Some(name) = field_text(node, "name", src) {
                let parent = class_name.map(|cn| format!("{module}.{cn}"));
                let qualname = if let Some(ref p) = parent {
                    format!("{p}.{name}")
                } else {
                    format!("{module}.{name}")
                };
                let line = node.start_position().row as u32 + 1;
                let in_test = in_test_file || name.starts_with("test_");
                symbols.push(symbol(
                    &name,
                    &qualname,
                    SymbolKind::Function,
                    parent,
                    line,
                    in_test,
                ));
                collect_decorators(node, src, &qualname, in_test, endpoints);
                if let Some(body) = node.child_by_field_name("body") {
                    collect_clients(body, src, &qualname, in_test, clients);
                }
                return;
            }
        }
        "decorated_definition" => {
            let mut c = node.walk();
            for child in node.children(&mut c) {
                walk(
                    child,
                    src,
                    module,
                    class_name,
                    in_test_file,
                    symbols,
                    endpoints,
                    clients,
                );
            }
            return;
        }
        _ => {}
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        walk(
            child,
            src,
            module,
            class_name,
            in_test_file,
            symbols,
            endpoints,
            clients,
        );
    }
}

fn collect_decorators(
    func: Node,
    src: &[u8],
    handler: &str,
    in_test: bool,
    endpoints: &mut Vec<HttpEndpointIr>,
) {
    let Some(parent) = func.parent() else {
        return;
    };
    if parent.kind() != "decorated_definition" {
        return;
    }
    let mut c = parent.walk();
    for child in parent.children(&mut c) {
        if child.kind() != "decorator" {
            continue;
        }
        if let Some(ep) = endpoint_from_decorator(child, src, handler, in_test) {
            endpoints.push(ep);
        }
    }
}

fn endpoint_from_decorator(
    decorator: Node,
    src: &[u8],
    handler: &str,
    in_test: bool,
) -> Option<HttpEndpointIr> {
    let call = decorator
        .named_child(0)
        .filter(|n| n.kind() == "call")
        .or_else(|| find_kind(decorator, "call"))?;
    let func = call.child_by_field_name("function")?;
    let method = http_method_from_callee(&node_text(func, src))?;
    let args = call.child_by_field_name("arguments")?;
    let path = first_arg_path(args, src)?;
    Some(HttpEndpointIr {
        method,
        path_template: scrub_http_text(&path),
        handler: handler.to_string(),
        line: decorator.start_position().row as u32 + 1,
        in_test,
    })
}

fn collect_clients(
    node: Node,
    src: &[u8],
    caller: &str,
    in_test: bool,
    clients: &mut Vec<HttpClientIr>,
) {
    if node.kind() == "call" {
        if let Some(cl) = client_from_call(node, src, caller, in_test) {
            clients.push(cl);
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_clients(child, src, caller, in_test, clients);
    }
}

fn client_from_call(call: Node, src: &[u8], caller: &str, in_test: bool) -> Option<HttpClientIr> {
    let func = call.child_by_field_name("function")?;
    let callee = node_text(func, src);
    if callee.contains("TestClient") {
        return None;
    }
    let (library, method) = client_library_method(&callee)?;
    let args = call.child_by_field_name("arguments")?;
    let url_expr = first_arg_raw(args, src).unwrap_or_default();
    let path_template = path_from_url_expr(&url_expr);
    let scrubbed_url = scrub_http_text(&url_expr);
    let scrubbed_path = scrub_http_text(&path_template);
    Some(HttpClientIr {
        method,
        url_expr: scrubbed_url,
        path_template: scrubbed_path,
        library,
        caller: caller.to_string(),
        line: call.start_position().row as u32 + 1,
        in_test,
        job_role: String::new(),
    })
}

fn client_library_method(callee: &str) -> Option<(String, String)> {
    let lower = callee.to_ascii_lowercase();
    let method = http_method_from_callee(callee)?;
    if lower.starts_with("httpx.") || lower.contains(".httpx.") {
        return Some(("httpx".into(), method));
    }
    if lower.starts_with("requests.") || lower.contains(".requests.") {
        return Some(("requests".into(), method));
    }
    // Instance clients: `client.post(...)`, `self._client.get(...)`.
    if lower.ends_with(&format!(
        ".{method_lower}",
        method_lower = method.to_ascii_lowercase()
    )) && (lower.contains("client") || lower.contains("session") || lower.contains("http"))
    {
        return Some(("http".into(), method));
    }
    None
}

fn http_method_from_callee(callee: &str) -> Option<String> {
    let last = callee.rsplit('.').next().unwrap_or(callee);
    match last.to_ascii_lowercase().as_str() {
        "get" => Some("GET".into()),
        "post" => Some("POST".into()),
        "put" => Some("PUT".into()),
        "patch" => Some("PATCH".into()),
        "delete" => Some("DELETE".into()),
        "head" => Some("HEAD".into()),
        "options" => Some("OPTIONS".into()),
        "request" => Some("REQUEST".into()),
        _ => None,
    }
}

fn first_arg_path(args: Node, src: &[u8]) -> Option<String> {
    let raw = first_arg_raw(args, src)?;
    Some(path_from_url_expr(&raw))
}

fn first_arg_raw(args: Node, src: &[u8]) -> Option<String> {
    let mut c = args.walk();
    for child in args.named_children(&mut c) {
        if child.kind() == "keyword_argument" {
            continue;
        }
        return Some(expr_text(child, src));
    }
    None
}

fn expr_text(node: Node, src: &[u8]) -> String {
    match node.kind() {
        "string" | "concatenated_string" => string_literal_value(node, src),
        "interpolation" => format!("{{{}}}", node_text(node, src)),
        _ => node_text(node, src),
    }
}

fn string_literal_value(node: Node, src: &[u8]) -> String {
    if node.kind() == "string" {
        let mut out = String::new();
        let mut c = node.walk();
        for child in node.children(&mut c) {
            match child.kind() {
                "string_content" => out.push_str(&node_text(child, src)),
                "interpolation" => {
                    let inner = child
                        .named_child(0)
                        .map(|n| node_text(n, src))
                        .unwrap_or_else(|| node_text(child, src));
                    out.push('{');
                    out.push_str(&inner);
                    out.push('}');
                }
                _ => {}
            }
        }
        if out.is_empty() {
            let raw = node_text(node, src);
            return raw
                .trim_start_matches(['f', 'F', 'r', 'R', 'b', 'B'])
                .trim_matches(|c| c == '"' || c == '\'')
                .to_string();
        }
        return out;
    }
    node_text(node, src)
}

fn path_from_url_expr(expr: &str) -> String {
    let trimmed = expr.trim().trim_matches(|c| c == '"' || c == '\'');
    if let Some(idx) = trimmed.find("}/") {
        return trimmed[idx + 1..].to_string();
    }
    if let Some(scheme) = trimmed.find("://") {
        let rest = &trimmed[scheme + 3..];
        if let Some(slash) = rest.find('/') {
            return rest[slash..].to_string();
        }
        return "/".into();
    }
    if trimmed.starts_with('/') {
        return trimmed.to_string();
    }
    trimmed.to_string()
}

fn pair_submit_poll(clients: &mut [HttpClientIr]) {
    let posts: Vec<(usize, String, String)> = clients
        .iter()
        .enumerate()
        .filter(|(_, c)| c.method == "POST" && looks_job_submit(&c.path_template))
        .map(|(i, c)| (i, c.caller.clone(), job_collection(&c.path_template)))
        .collect();
    for (i, caller, coll) in posts {
        let has_poll = clients.iter().any(|c| {
            c.method == "GET"
                && job_collection(&c.path_template) == coll
                && (c.caller == caller || same_type_prefix(&c.caller, &caller))
        });
        if has_poll {
            clients[i].job_role = "submit".into();
        }
    }
    for c in clients.iter_mut() {
        if c.method == "GET" && looks_job_poll(&c.path_template) {
            c.job_role = "poll".into();
        }
    }
}

fn looks_job_submit(path: &str) -> bool {
    path.ends_with("/jobs") || path.ends_with("/video/jobs") || path.contains("/jobs")
}

fn looks_job_poll(path: &str) -> bool {
    path.contains("/jobs/") || path.contains("/jobs{")
}

fn job_collection(path: &str) -> String {
    if let Some(i) = path.find("/jobs") {
        return path[..=i + 4].to_string();
    }
    path.to_string()
}

fn same_type_prefix(a: &str, b: &str) -> bool {
    let ap: Vec<&str> = a.split('.').collect();
    let bp: Vec<&str> = b.split('.').collect();
    ap.len() >= 2 && bp.len() >= 2 && ap[..ap.len() - 1] == bp[..bp.len() - 1]
}

fn find_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    if node.kind() == kind {
        return Some(node);
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        if let Some(found) = find_kind(child, kind) {
            return Some(found);
        }
    }
    None
}

fn field_text(node: Node, field: &str, src: &[u8]) -> Option<String> {
    node.child_by_field_name(field)
        .map(|n| node_text(n, src))
        .filter(|s| is_valid_identifier(s))
}

fn node_text(node: Node, src: &[u8]) -> String {
    node.utf8_text(src).unwrap_or("").to_string()
}

fn symbol(
    name: &str,
    qualname: &str,
    kind: SymbolKind,
    parent: Option<String>,
    line: u32,
    in_test: bool,
) -> SymbolIr {
    SymbolIr {
        name: name.to_string(),
        qualname: qualname.to_string(),
        kind,
        visibility: if name.starts_with('_') {
            Visibility::Private
        } else {
            Visibility::Public
        },
        parent_qualname: parent,
        loc: 1,
        complexity: 1,
        start_line: line,
        end_line: line,
        in_test,
        exact_hash: None,
        structural_hash: None,
    }
}

fn is_valid_identifier(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Derive a Python module path from a file path relative to repo root.
/// `src/utils/__init__.py` → `src.utils`
/// `src/utils/helpers.py` → `src.utils.helpers`
pub fn python_module_path(file_path: &str) -> String {
    let path = file_path.trim_end_matches(".py");
    let path = if let Some(stripped) = path.strip_suffix("/__init__") {
        stripped
    } else {
        path
    };
    path.replace('/', ".")
}
