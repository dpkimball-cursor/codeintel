use crate::model::{SymbolKind, Visibility};
use crate::parser::{
    ConfigReadIr, DisconnectedStubIr, FileIr, HttpClientIr, HttpEndpointIr, LanguageParser,
    LocationHelperIr, NameBindIr, PathHelperIr, StorageFactIr, SymbolIr,
};
use crate::redact::scrub_http_text;
use std::collections::HashSet;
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
        let ctx = collect_http_context(root, bytes);
        let mut symbols = Vec::new();
        let mut endpoints = Vec::new();
        let mut clients = Vec::new();
        walk(
            root,
            bytes,
            &self.module_path,
            None,
            in_test_file,
            &ctx,
            &mut symbols,
            &mut endpoints,
            &mut clients,
        );
        pair_submit_poll(&mut clients);
        let mut config_reads = Vec::new();
        let mut storage_facts = Vec::new();
        let mut path_helpers = Vec::new();
        let mut location_helpers = Vec::new();
        let mut name_binds = Vec::new();
        let mut runtime = RuntimeCollect {
            config_reads: &mut config_reads,
            storage_facts: &mut storage_facts,
            path_helpers: &mut path_helpers,
            location_helpers: &mut location_helpers,
            name_binds: &mut name_binds,
        };
        collect_python_runtime(root, bytes, in_test_file, "", &mut runtime);
        let disconnected_stubs =
            collect_disconnected_stubs(root, bytes, &self.module_path, in_test_file, &clients);
        FileIr {
            language: "python".into(),
            module: Some(self.module_path.clone()),
            crate_name: Some(self.crate_name.clone()),
            loc,
            symbols,
            http_endpoints: endpoints,
            http_clients: clients,
            config_reads,
            storage_facts,
            path_helpers,
            location_helpers,
            name_binds,
            disconnected_stubs,
            parse_error: if root.has_error() {
                Some("python parse error".into())
            } else {
                None
            },
            ..FileIr::default()
        }
    }
}

#[derive(Default)]
struct HttpContext {
    fastapi_names: HashSet<String>,
    http_clients: HashSet<String>,
    sql_sessions: HashSet<String>,
    imported_fastapi: bool,
    imported_httpx: bool,
    imported_requests: bool,
    imported_sqlmodel_session: bool,
}

struct RuntimeCollect<'a> {
    config_reads: &'a mut Vec<ConfigReadIr>,
    storage_facts: &'a mut Vec<StorageFactIr>,
    path_helpers: &'a mut Vec<PathHelperIr>,
    location_helpers: &'a mut Vec<LocationHelperIr>,
    name_binds: &'a mut Vec<NameBindIr>,
}

fn collect_python_runtime(
    node: Node,
    src: &[u8],
    in_test_file: bool,
    current_fn: &str,
    out: &mut RuntimeCollect<'_>,
) {
    match node.kind() {
        "call" => {
            if let Some(read) = getenv_read(node, src, in_test_file) {
                out.config_reads.push(read);
            }
            if let Some(fact) = as_uri_fact(node, src, current_fn, in_test_file) {
                out.storage_facts.push(fact);
            }
            out.storage_facts
                .extend(call_facts(node, src, current_fn, in_test_file));
            out.config_reads
                .extend(config_use_reads(node, src, current_fn, in_test_file, out));
            out.name_binds
                .extend(constructor_param_binds(node, src, current_fn, in_test_file));
        }
        "assignment" => {
            if let Some(read) = settings_assignment(node, src, in_test_file) {
                out.config_reads.push(read);
            }
            if let Some(fact) = media_assign_fact(node, src, current_fn, in_test_file) {
                out.storage_facts.push(fact);
            }
            if let Some(fact) = path_assignment(node, src, in_test_file) {
                out.storage_facts.push(fact);
            }
            if let Some(bind) = name_bind_from_assignment(node, src, current_fn, in_test_file) {
                out.name_binds.push(bind);
            }
            if let Some(bind) = getenv_alias_bind(node, src, current_fn, in_test_file) {
                out.name_binds.push(bind);
            }
        }
        "function_definition" => {
            out.path_helpers
                .extend(path_helpers_from_fn(node, src, in_test_file));
            out.location_helpers
                .extend(location_helpers_from_fn(node, src, in_test_file));
            if let Some(name) = field_text(node, "name", src) {
                if let Some(body) = node.child_by_field_name("body") {
                    if let Some(fact) = media_forward_fact(body, src, &name, in_test_file) {
                        out.storage_facts.push(fact);
                    }
                    out.config_reads.extend(provider_priority_reads(
                        body,
                        src,
                        &name,
                        in_test_file,
                    ));
                    collect_python_runtime(body, src, in_test_file, &name, out);
                }
                return;
            }
        }
        "string" => {
            let value = string_literal_value(node, src);
            if value.contains("file://") {
                out.storage_facts.push(StorageFactIr {
                    kind: "file_url".into(),
                    name: if current_fn.is_empty() {
                        "file://".into()
                    } else {
                        current_fn.to_string()
                    },
                    structural_value: crate::redact::scrub_http_text(&value),
                    role: "producer".into(),
                    line: node.start_position().row as u32 + 1,
                    in_test: in_test_file,
                });
            } else if value.starts_with("s3://") {
                out.storage_facts.push(StorageFactIr {
                    kind: "s3".into(),
                    name: "s3".into(),
                    structural_value: crate::redact::scrub_http_text(&value),
                    role: "producer".into(),
                    line: node.start_position().row as u32 + 1,
                    in_test: in_test_file,
                });
            }
        }
        _ => {}
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_python_runtime(child, src, in_test_file, current_fn, out);
    }
}

fn collect_disconnected_stubs(
    node: Node,
    src: &[u8],
    module: &str,
    in_test_file: bool,
    clients: &[HttpClientIr],
) -> Vec<DisconnectedStubIr> {
    let mut out = Vec::new();
    collect_disconnected_stubs_walk(node, src, module, None, in_test_file, clients, &mut out);
    out
}

fn collect_disconnected_stubs_walk(
    node: Node,
    src: &[u8],
    module: &str,
    class_name: Option<&str>,
    in_test_file: bool,
    clients: &[HttpClientIr],
    out: &mut Vec<DisconnectedStubIr>,
) {
    if node.kind() == "class_definition" {
        if let Some(name) = field_text(node, "name", src) {
            let mut c = node.walk();
            for child in node.children(&mut c) {
                collect_disconnected_stubs_walk(
                    child,
                    src,
                    module,
                    Some(&name),
                    in_test_file,
                    clients,
                    out,
                );
            }
            return;
        }
    }
    if node.kind() == "function_definition" {
        if let Some(name) = field_text(node, "name", src) {
            let qualname = if let Some(class_name) = class_name {
                format!("{module}.{class_name}.{name}")
            } else {
                format!("{module}.{name}")
            };
            let has_http = clients.iter().any(|c| c.caller == qualname);
            if !has_http {
                if let Some(body) = node.child_by_field_name("body") {
                    if unimplemented_with_no_productive_path(body, src) {
                        out.push(DisconnectedStubIr {
                            function: qualname,
                            reason: "unimplemented_operation".into(),
                            line: node.start_position().row as u32 + 1,
                            in_test: in_test_file,
                        });
                    }
                }
            }
            return;
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_disconnected_stubs_walk(child, src, module, class_name, in_test_file, clients, out);
    }
}

fn unimplemented_with_no_productive_path(body: Node, src: &[u8]) -> bool {
    let mut evidence = UnimplementedEvidence::default();
    let mut first = true;
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if child.kind() == "comment" {
            continue;
        }
        if first && is_docstring_statement(child, src) {
            first = false;
            continue;
        }
        first = false;
        collect_unimplemented_evidence(child, src, false, &mut evidence);
    }
    evidence.unimplemented && !evidence.productive
}

#[derive(Default)]
struct UnimplementedEvidence {
    unimplemented: bool,
    productive: bool,
}

fn is_docstring_statement(node: Node, src: &[u8]) -> bool {
    if node.kind() != "expression_statement" {
        return false;
    }
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    children.len() == 1 && children[0].kind() == "string" && !node_text(children[0], src).is_empty()
}

fn collect_unimplemented_evidence(
    node: Node,
    src: &[u8],
    in_except: bool,
    evidence: &mut UnimplementedEvidence,
) {
    match node.kind() {
        "comment" => return,
        "except_clause" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_unimplemented_evidence(child, src, true, evidence);
            }
            return;
        }
        "string" => {
            let value = string_literal_value(node, src).to_ascii_lowercase();
            if value.contains("not_implemented")
                || value.contains("unimplemented")
                || value.contains("stub_not_implemented")
            {
                evidence.unimplemented = true;
            }
        }
        "raise_statement" | "raise" => {
            let text = node_text(node, src);
            if !in_except && text.contains("NotImplementedError") {
                evidence.unimplemented = true;
            } else if !text.contains("NotImplementedError") {
                evidence.productive = true;
            }
        }
        "call" => {
            if let Some(func) = node.child_by_field_name("function") {
                let callee = node_text(func, src);
                let leaf = callee.rsplit('.').next().unwrap_or(&callee);
                if !matches!(leaf, "fail_job" | "fail" | "abort") {
                    evidence.productive = true;
                }
            }
        }
        "return_statement" => {
            let text = node_text(node, src);
            if text.contains("fail_job") || text.trim() == "return" || text.contains("return None")
            {
                // failure/placeholder return is not a productive path by itself
            } else if text.trim() != "return" {
                evidence.productive = true;
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_unimplemented_evidence(child, src, in_except, evidence);
    }
}

fn getenv_read(call: Node, src: &[u8], in_test: bool) -> Option<ConfigReadIr> {
    let func = call.child_by_field_name("function")?;
    let callee = node_text(func, src);
    let lower = callee.to_ascii_lowercase();
    if !(lower == "os.getenv"
        || lower.ends_with(".getenv")
        || lower == "os.environ.get"
        || lower.ends_with("environ.get"))
    {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let key = first_positional(args).and_then(|n| string_or_ident(n, src))?;
    if !is_env_key(&key) {
        return None;
    }
    let default = positional_args(args)
        .get(1)
        .copied()
        .map(|n| structural_url(n, src))
        .unwrap_or_else(|| "unknown".into());
    Some(ConfigReadIr {
        key,
        kind: "process_env".into(),
        structural_value: crate::config_keys::scrub_structural_value("env", &default),
        line: call.start_position().row as u32 + 1,
        in_test,
    })
}

fn settings_assignment(node: Node, src: &[u8], in_test: bool) -> Option<ConfigReadIr> {
    let left = node.child_by_field_name("left")?;
    let name = binding_name(left, src)?;
    if !is_env_key(&name) {
        return None;
    }
    let right = node.child_by_field_name("right")?;
    let value = match right.kind() {
        "string" => string_literal_value(right, src),
        "call" => getenv_read(right, src, in_test)
            .map(|r| r.structural_value)
            .unwrap_or_else(|| "unknown".into()),
        _ => "unknown".into(),
    };
    Some(ConfigReadIr {
        key: name,
        kind: "settings".into(),
        structural_value: crate::config_keys::scrub_structural_value("settings", &value),
        line: node.start_position().row as u32 + 1,
        in_test,
    })
}

fn path_assignment(node: Node, src: &[u8], in_test: bool) -> Option<StorageFactIr> {
    let text = node_text(node, src);
    if !(text.contains("Path(") || text.contains("OUT_DIR") || text.contains("sd_out")) {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    let name = binding_name(left, src).unwrap_or_else(|| "path".into());
    Some(StorageFactIr {
        kind: "local_path".into(),
        name,
        structural_value: "unknown".into(),
        role: "producer".into(),
        line: node.start_position().row as u32 + 1,
        in_test,
    })
}

fn location_helpers_from_fn(func: Node, src: &[u8], in_test: bool) -> Vec<LocationHelperIr> {
    let Some(name) = field_text(func, "name", src) else {
        return Vec::new();
    };
    let Some(body) = func.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_return_keys(body, src, &name, in_test, &mut out);
    out
}

fn collect_return_keys(
    node: Node,
    src: &[u8],
    function: &str,
    in_test: bool,
    out: &mut Vec<LocationHelperIr>,
) {
    if node.kind() == "return_statement" {
        if let Some(expr) = node.named_child(0) {
            if let Some(key) = location_key_from_expr(expr, src) {
                out.push(LocationHelperIr {
                    function: function.to_string(),
                    key,
                    line: node.start_position().row as u32 + 1,
                    in_test,
                });
            }
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_return_keys(child, src, function, in_test, out);
    }
}

fn location_key_from_expr(node: Node, src: &[u8]) -> Option<String> {
    match node.kind() {
        "identifier" => {
            let name = node_text(node, src);
            if is_env_key(&name) {
                Some(name)
            } else {
                None
            }
        }
        "attribute" => {
            let text = node_text(node, src);
            let leaf = text.rsplit('.').next().unwrap_or("");
            if is_env_key(leaf) {
                Some(leaf.to_string())
            } else {
                None
            }
        }
        "parenthesized_expression" => node
            .named_child(0)
            .and_then(|n| location_key_from_expr(n, src)),
        "boolean_operator" | "conditional_expression" => {
            let mut c = node.walk();
            for child in node.named_children(&mut c) {
                if let Some(key) = location_key_from_expr(child, src) {
                    return Some(key);
                }
            }
            None
        }
        _ => None,
    }
}

fn name_bind_from_assignment(
    node: Node,
    src: &[u8],
    current_fn: &str,
    in_test: bool,
) -> Option<NameBindIr> {
    if current_fn.is_empty() {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    let name = binding_name(left, src)?;
    let right = node.child_by_field_name("right")?;
    let callee = callee_leaf(right, src)?;
    Some(NameBindIr {
        function: current_fn.to_string(),
        name,
        callee,
        line: node.start_position().row as u32 + 1,
        in_test,
    })
}

fn callee_leaf(node: Node, src: &[u8]) -> Option<String> {
    match node.kind() {
        "identifier" => {
            let name = node_text(node, src);
            if is_valid_identifier(&name) {
                Some(name)
            } else {
                None
            }
        }
        "attribute" => {
            let text = node_text(node, src);
            let leaf = text.rsplit('.').next().unwrap_or("");
            if is_valid_identifier(leaf) {
                Some(leaf.to_string())
            } else {
                None
            }
        }
        "call" => {
            if let Some(recv) = string_method_receiver(node, src) {
                Some(recv)
            } else {
                node.child_by_field_name("function")
                    .and_then(|f| callee_leaf(f, src))
            }
        }
        "await" => node.named_child(0).and_then(|n| callee_leaf(n, src)),
        "parenthesized_expression" => node.named_child(0).and_then(|n| callee_leaf(n, src)),
        _ => None,
    }
}

fn path_helpers_from_fn(func: Node, src: &[u8], in_test: bool) -> Vec<PathHelperIr> {
    let Some(name) = field_text(func, "name", src) else {
        return Vec::new();
    };
    let Some(body) = func.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_return_paths(body, src, &name, in_test, &mut out);
    out
}

fn collect_return_paths(
    node: Node,
    src: &[u8],
    function: &str,
    in_test: bool,
    out: &mut Vec<PathHelperIr>,
) {
    if node.kind() == "return_statement" {
        if let Some(expr) = node.named_child(0) {
            let value = structural_url(expr, src);
            let path = if value.starts_with('/') {
                value
            } else if value.starts_with('{') {
                // f-string path such as `/v1/video/jobs/{id}` stored structurally.
                let raw = string_literal_value(expr, src);
                if raw.starts_with('/') {
                    raw
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            if path.starts_with('/') {
                out.push(PathHelperIr {
                    function: function.to_string(),
                    path_template: path,
                    line: node.start_position().row as u32 + 1,
                    in_test,
                });
            }
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_return_paths(child, src, function, in_test, out);
    }
}

fn string_method_receiver(call: Node, src: &[u8]) -> Option<String> {
    let func = call.child_by_field_name("function")?;
    if func.kind() != "attribute" {
        return None;
    }
    let method = func
        .child_by_field_name("attribute")
        .map(|n| node_text(n, src))?;
    if !matches!(
        method.as_str(),
        "rstrip" | "lstrip" | "strip" | "lower" | "upper"
    ) {
        return None;
    }
    let object = func.child_by_field_name("object")?;
    match object.kind() {
        "identifier" => {
            let name = node_text(object, src);
            if is_valid_identifier(&name) {
                Some(name)
            } else {
                None
            }
        }
        "attribute" => {
            let text = node_text(object, src);
            if is_safe_attr_path(&text) {
                Some(text.rsplit('.').next().unwrap_or(&text).to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn subscript_key(node: Node, src: &[u8]) -> Option<String> {
    let slice = node.child_by_field_name("subscript")?;
    if slice.kind() != "string" {
        return None;
    }
    let key = string_literal_value(slice, src);
    if is_valid_identifier(&key) {
        Some(key)
    } else {
        None
    }
}

fn as_uri_fact(call: Node, src: &[u8], current_fn: &str, in_test: bool) -> Option<StorageFactIr> {
    if current_fn.is_empty() {
        return None;
    }
    let func = call.child_by_field_name("function")?;
    if func.kind() != "attribute" {
        return None;
    }
    let method = func
        .child_by_field_name("attribute")
        .map(|n| node_text(n, src))?;
    if method != "as_uri" {
        return None;
    }
    Some(StorageFactIr {
        kind: "file_url".into(),
        name: current_fn.to_string(),
        structural_value: "file://".into(),
        role: "producer".into(),
        line: call.start_position().row as u32 + 1,
        in_test,
    })
}

fn constructor_param_binds(
    call: Node,
    src: &[u8],
    current_fn: &str,
    in_test: bool,
) -> Vec<NameBindIr> {
    if current_fn.is_empty() {
        return Vec::new();
    }
    let Some(func) = call.child_by_field_name("function") else {
        return Vec::new();
    };
    let class = match func.kind() {
        "identifier" => node_text(func, src),
        "attribute" => {
            let text = node_text(func, src);
            text.rsplit('.').next().unwrap_or("").to_string()
        }
        _ => return Vec::new(),
    };
    if class.is_empty() || !class.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        return Vec::new();
    }
    let Some(args) = call.child_by_field_name("arguments") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut c = args.walk();
    for child in args.named_children(&mut c) {
        if child.kind() != "keyword_argument" {
            continue;
        }
        let Some(key_node) = child.child_by_field_name("name") else {
            continue;
        };
        let key = node_text(key_node, src);
        if key != "base_url" && !key.ends_with("_url") {
            continue;
        }
        let Some(value) = child.child_by_field_name("value") else {
            continue;
        };
        let Some(callee) = location_key_from_expr(value, src).or_else(|| callee_leaf(value, src))
        else {
            continue;
        };
        out.push(NameBindIr {
            function: class.clone(),
            name: key,
            callee,
            line: call.start_position().row as u32 + 1,
            in_test,
        });
    }
    out
}

fn media_forward_fact(
    body: Node,
    src: &[u8],
    function: &str,
    in_test: bool,
) -> Option<StorageFactIr> {
    let returns_media = body_has_media_url(body, src);
    let forwards_json = body_has_get_json(body, src);
    if !returns_media && !forwards_json {
        return None;
    }
    Some(StorageFactIr {
        kind: "file_url".into(),
        name: function.to_string(),
        structural_value: "media_url".into(),
        role: "forwarder".into(),
        line: body.start_position().row as u32 + 1,
        in_test,
    })
}

fn body_has_media_url(node: Node, src: &[u8]) -> bool {
    if node.kind() == "keyword_argument" {
        if let Some(name) = node.child_by_field_name("name") {
            if node_text(name, src) == "media_url" {
                return true;
            }
        }
    }
    if node.kind() == "attribute" {
        let text = node_text(node, src);
        if text == "media_url" || text.ends_with(".media_url") {
            return true;
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        if body_has_media_url(child, src) {
            return true;
        }
    }
    false
}

fn body_has_get_json(node: Node, src: &[u8]) -> bool {
    let mut has_get = false;
    let mut has_json = false;
    scan_get_json(node, src, &mut has_get, &mut has_json);
    has_get && has_json
}

fn scan_get_json(node: Node, src: &[u8], has_get: &mut bool, has_json: &mut bool) {
    if node.kind() == "call" {
        if let Some(func) = node.child_by_field_name("function") {
            let callee = node_text(func, src);
            let leaf = callee.rsplit('.').next().unwrap_or(&callee);
            if leaf == "get" && call_looks_http_get(node, src) {
                *has_get = true;
            }
            if leaf == "json" {
                *has_json = true;
            }
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        scan_get_json(child, src, has_get, has_json);
    }
}

fn getenv_alias_bind(
    node: Node,
    src: &[u8],
    current_fn: &str,
    in_test: bool,
) -> Option<NameBindIr> {
    let left = node.child_by_field_name("left")?;
    let name = binding_name(left, src)?;
    let right = node.child_by_field_name("right")?;
    let key = if right.kind() == "call" {
        getenv_read(right, src, in_test).map(|r| r.key)
    } else if right.kind() == "boolean_operator" {
        let mut found = None;
        let mut c = right.walk();
        for child in right.named_children(&mut c) {
            if child.kind() == "call" {
                found = getenv_read(child, src, in_test).map(|r| r.key);
                if found.is_some() {
                    break;
                }
            }
        }
        found
    } else {
        None
    }?;
    Some(NameBindIr {
        function: if current_fn.is_empty() {
            "<module>".into()
        } else {
            current_fn.to_string()
        },
        name,
        callee: key,
        line: node.start_position().row as u32 + 1,
        in_test,
    })
}

fn call_facts(call: Node, src: &[u8], current_fn: &str, in_test: bool) -> Vec<StorageFactIr> {
    if current_fn.is_empty() {
        return Vec::new();
    }
    let Some(func) = call.child_by_field_name("function") else {
        return Vec::new();
    };
    let callee = match func.kind() {
        "identifier" => node_text(func, src),
        "attribute" => {
            let text = node_text(func, src);
            text.rsplit('.').next().unwrap_or("").to_string()
        }
        _ => return Vec::new(),
    };
    if callee.is_empty() || !is_valid_identifier(&callee) {
        return Vec::new();
    }
    let line = call.start_position().row as u32 + 1;
    let mut out = vec![StorageFactIr {
        kind: "call".into(),
        name: current_fn.to_string(),
        structural_value: callee.clone(),
        role: "calls".into(),
        line,
        in_test,
    }];
    if callee == "to_thread" || callee == "run_in_executor" {
        if let Some(args) = call.child_by_field_name("arguments") {
            let mut c = args.walk();
            for child in args.named_children(&mut c) {
                if child.kind() == "keyword_argument" {
                    continue;
                }
                let ident = match child.kind() {
                    "identifier" => node_text(child, src),
                    "attribute" => {
                        let text = node_text(child, src);
                        text.rsplit('.').next().unwrap_or("").to_string()
                    }
                    _ => continue,
                };
                if ident.is_empty() || !is_valid_identifier(&ident) || ident == callee {
                    continue;
                }
                out.push(StorageFactIr {
                    kind: "call".into(),
                    name: current_fn.to_string(),
                    structural_value: ident,
                    role: "calls".into(),
                    line,
                    in_test,
                });
                break;
            }
        }
    }
    out
}

fn media_assign_fact(
    node: Node,
    src: &[u8],
    current_fn: &str,
    in_test: bool,
) -> Option<StorageFactIr> {
    if current_fn.is_empty() {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    let text = node_text(left, src);
    if text != "media_url" && !text.ends_with(".media_url") && !text.contains("[\"media_url\"]") {
        return None;
    }
    Some(StorageFactIr {
        kind: "file_url".into(),
        name: current_fn.to_string(),
        structural_value: "media_url".into(),
        role: "assigns".into(),
        line: node.start_position().row as u32 + 1,
        in_test,
    })
}

fn config_use_reads(
    call: Node,
    src: &[u8],
    current_fn: &str,
    in_test: bool,
    collected: &RuntimeCollect<'_>,
) -> Vec<ConfigReadIr> {
    let Some(args) = call.child_by_field_name("arguments") else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut c = args.walk();
    for child in args.named_children(&mut c) {
        let value = if child.kind() == "keyword_argument" {
            child.child_by_field_name("value")
        } else {
            Some(child)
        };
        let Some(value) = value else {
            continue;
        };
        match value.kind() {
            "identifier" => names.push(node_text(value, src)),
            "attribute" => {
                let text = node_text(value, src);
                names.push(text.rsplit('.').next().unwrap_or(&text).to_string());
            }
            "boolean_operator" => {
                let mut w = value.walk();
                for part in value.named_children(&mut w) {
                    if part.kind() == "identifier" {
                        names.push(node_text(part, src));
                    } else if part.kind() == "attribute" {
                        let text = node_text(part, src);
                        names.push(text.rsplit('.').next().unwrap_or(&text).to_string());
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for name in names {
        let key = collected.name_binds.iter().find_map(|b| {
            let leaf = b.name.rsplit('.').next().unwrap_or(&b.name);
            if (b.name == name || leaf == name) && is_env_key(&b.callee) {
                Some(b.callee.clone())
            } else {
                None
            }
        });
        let Some(key) = key else {
            continue;
        };
        if !is_env_key(&key) {
            continue;
        }
        out.push(ConfigReadIr {
            key,
            kind: "config_use".into(),
            structural_value: if current_fn.is_empty() {
                "call".into()
            } else {
                current_fn.to_string()
            },
            line: call.start_position().row as u32 + 1,
            in_test,
        });
    }
    out
}

fn provider_priority_reads(
    body: Node,
    src: &[u8],
    function: &str,
    in_test: bool,
) -> Vec<ConfigReadIr> {
    let mut keys = Vec::new();
    collect_provider_guards(body, src, &mut keys);
    if keys.len() < 2 {
        return Vec::new();
    }
    keys.into_iter()
        .enumerate()
        .map(|(idx, (key, line))| ConfigReadIr {
            key,
            kind: "provider_priority".into(),
            structural_value: format!("{function}:{idx}"),
            line,
            in_test,
        })
        .collect()
}

fn collect_provider_guards(node: Node, src: &[u8], keys: &mut Vec<(String, u32)>) {
    if node.kind() == "if_statement" {
        if let Some(cond) = node.child_by_field_name("condition") {
            if let Some(key) = guard_location_key(cond, src) {
                if if_returns_constructor(node, src) {
                    keys.push((key, node.start_position().row as u32 + 1));
                }
            }
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_provider_guards(child, src, keys);
    }
}

fn guard_location_key(node: Node, src: &[u8]) -> Option<String> {
    match node.kind() {
        "identifier" => {
            let name = node_text(node, src);
            if looks_url_key(&name) {
                Some(name)
            } else {
                None
            }
        }
        "attribute" => {
            let text = node_text(node, src);
            let leaf = text.rsplit('.').next().unwrap_or("");
            if looks_url_key(leaf) {
                Some(leaf.to_string())
            } else {
                None
            }
        }
        _ => {
            let mut c = node.walk();
            for child in node.named_children(&mut c) {
                if let Some(key) = guard_location_key(child, src) {
                    return Some(key);
                }
            }
            None
        }
    }
}

fn looks_url_key(name: &str) -> bool {
    is_env_key(name)
        && (name.ends_with("_URL") || name.ends_with("_HOST") || name.contains("INFERENCE"))
}

fn if_returns_constructor(node: Node, src: &[u8]) -> bool {
    let Some(body) = node.child_by_field_name("consequence") else {
        return false;
    };
    body_returns_constructor(body, src)
}

fn body_returns_constructor(node: Node, src: &[u8]) -> bool {
    if node.kind() == "return_statement" {
        if let Some(expr) = node.named_child(0) {
            if expr.kind() == "call" {
                if let Some(func) = expr.child_by_field_name("function") {
                    let name = node_text(func, src);
                    let leaf = name.rsplit('.').next().unwrap_or(&name);
                    if leaf.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                        return true;
                    }
                }
            }
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        if body_returns_constructor(child, src) {
            return true;
        }
    }
    false
}

fn call_looks_http_get(call: Node, src: &[u8]) -> bool {
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let Some(first) = positional_args(args).into_iter().next() else {
        return keyword_arg(args, src, "url").is_some();
    };
    match first.kind() {
        "string" | "concatenated_string" => {
            let value = string_literal_value(first, src);
            value.contains("://") || value.starts_with('/') || value.contains('{')
        }
        "identifier" | "attribute" | "binary_operator" => true,
        _ => false,
    }
}

fn is_env_key(name: &str) -> bool {
    name.len() >= 2
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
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
    ctx: &HttpContext,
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
                            ctx,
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
                collect_decorators(node, src, &qualname, in_test, ctx, endpoints);
                if let Some(body) = node.child_by_field_name("body") {
                    collect_clients(body, src, &qualname, in_test, ctx, clients);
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
                    ctx,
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
            ctx,
            symbols,
            endpoints,
            clients,
        );
    }
}

fn collect_http_context(root: Node, src: &[u8]) -> HttpContext {
    let mut ctx = HttpContext::default();
    collect_http_context_node(root, src, &mut ctx);
    ctx
}

fn collect_http_context_node(node: Node, src: &[u8], ctx: &mut HttpContext) {
    match node.kind() {
        "import_statement" | "import_from_statement" => note_imports(node, src, ctx),
        "assignment" | "augmented_assignment" => note_assignment(node, src, ctx),
        "with_statement" => note_with(node, src, ctx),
        "typed_parameter" | "typed_default_parameter" => note_typed_param(node, src, ctx),
        _ => {}
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_http_context_node(child, src, ctx);
    }
}

fn note_imports(node: Node, src: &[u8], ctx: &mut HttpContext) {
    let text = node_text(node, src);
    let lower = text.to_ascii_lowercase();
    if lower.contains("fastapi") {
        ctx.imported_fastapi = true;
    }
    if lower.contains("httpx") {
        ctx.imported_httpx = true;
    }
    if lower.contains("requests") {
        ctx.imported_requests = true;
    }
    if lower.contains("sqlmodel") && lower.contains("session") {
        ctx.imported_sqlmodel_session = true;
    }
}

fn note_assignment(node: Node, src: &[u8], ctx: &mut HttpContext) {
    let Some(left) = node.child_by_field_name("left") else {
        return;
    };
    let Some(right) = node.child_by_field_name("right") else {
        return;
    };
    let Some(name) = binding_name(left, src) else {
        return;
    };
    classify_binding(&name, right, src, ctx);
}

fn note_with(node: Node, src: &[u8], ctx: &mut HttpContext) {
    let mut c = node.walk();
    for child in node.children(&mut c) {
        if child.kind() != "with_clause" && child.kind() != "with_item" {
            continue;
        }
        note_with_items(child, src, ctx);
    }
}

fn note_with_items(node: Node, src: &[u8], ctx: &mut HttpContext) {
    if node.kind() == "as_pattern" {
        let value = node
            .child_by_field_name("value")
            .or_else(|| node.named_child(0));
        let alias = node
            .child_by_field_name("alias")
            .or_else(|| node.named_child(1));
        if let (Some(value), Some(alias)) = (value, alias) {
            if let Some(name) = binding_name(alias, src) {
                classify_binding(&name, value, src, ctx);
            }
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        note_with_items(child, src, ctx);
    }
}

fn note_typed_param(node: Node, src: &[u8], ctx: &mut HttpContext) {
    let name = node
        .child_by_field_name("name")
        .or_else(|| node.named_child(0))
        .and_then(|n| binding_name(n, src));
    let ty = node
        .child_by_field_name("type")
        .map(|n| node_text(n, src).to_ascii_lowercase());
    let (Some(name), Some(ty)) = (name, ty) else {
        return;
    };
    if is_http_client_type(&ty) {
        ctx.http_clients.insert(name);
    } else if is_sql_session_type(&ty) {
        ctx.sql_sessions.insert(name);
    }
}

fn classify_binding(name: &str, value: Node, src: &[u8], ctx: &mut HttpContext) {
    let expr = constructor_text(value, src);
    let lower = expr.to_ascii_lowercase();
    if is_fastapi_constructor(&lower) {
        ctx.fastapi_names.insert(name.to_string());
        return;
    }
    if is_http_client_constructor(&lower) {
        ctx.http_clients.insert(name.to_string());
        return;
    }
    if is_sql_session_constructor(&lower, ctx) {
        ctx.sql_sessions.insert(name.to_string());
    }
}

fn constructor_text(node: Node, src: &[u8]) -> String {
    if node.kind() == "call" {
        if let Some(func) = node.child_by_field_name("function") {
            return node_text(func, src);
        }
    }
    node_text(node, src)
}

fn is_fastapi_constructor(lower: &str) -> bool {
    lower == "fastapi"
        || lower == "apirouter"
        || lower.ends_with(".fastapi")
        || lower.ends_with(".apirouter")
}

fn is_http_client_constructor(lower: &str) -> bool {
    lower == "httpx.client"
        || lower == "httpx.asyncclient"
        || lower == "requests.session"
        || lower.ends_with(".httpx.client")
        || lower.ends_with(".httpx.asyncclient")
        || lower.ends_with(".requests.session")
}

fn is_http_client_type(lower: &str) -> bool {
    lower.contains("httpx.client")
        || lower.contains("httpx.asyncclient")
        || lower.contains("requests.session")
}

fn is_sql_session_type(lower: &str) -> bool {
    lower.contains("sqlmodel") || lower == "session" || lower.ends_with(".session")
}

fn is_sql_session_constructor(lower: &str, ctx: &HttpContext) -> bool {
    if lower.contains("sqlmodel") {
        return true;
    }
    if lower == "session" || lower.ends_with(".session") {
        return ctx.imported_sqlmodel_session && !lower.contains("requests");
    }
    false
}

fn binding_name(node: Node, src: &[u8]) -> Option<String> {
    match node.kind() {
        "identifier" => Some(node_text(node, src)),
        "attribute" => {
            let text = node_text(node, src);
            if is_safe_attr_path(&text) {
                Some(text)
            } else {
                None
            }
        }
        "as_pattern_target" | "pattern_list" => {
            node.named_child(0).and_then(|n| binding_name(n, src))
        }
        _ => None,
    }
}

fn collect_decorators(
    func: Node,
    src: &[u8],
    handler: &str,
    in_test: bool,
    ctx: &HttpContext,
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
        if let Some(ep) = endpoint_from_decorator(child, src, handler, in_test, ctx) {
            endpoints.push(ep);
        }
    }
}

fn endpoint_from_decorator(
    decorator: Node,
    src: &[u8],
    handler: &str,
    in_test: bool,
    ctx: &HttpContext,
) -> Option<HttpEndpointIr> {
    let call = decorator
        .named_child(0)
        .filter(|n| n.kind() == "call")
        .or_else(|| find_kind(decorator, "call"))?;
    let func = call.child_by_field_name("function")?;
    if !is_proven_fastapi_decorator(func, src, ctx) {
        return None;
    }
    let method = http_method_from_callee(&node_text(func, src))?;
    if method == "REQUEST" {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let path = structural_url_from_args(args, src, false)?;
    Some(HttpEndpointIr {
        method,
        path_template: scrub_http_text(&path_from_url_expr(&path)),
        handler: handler.to_string(),
        line: decorator.start_position().row as u32 + 1,
        in_test,
    })
}

fn is_proven_fastapi_decorator(func: Node, src: &[u8], ctx: &HttpContext) -> bool {
    if func.kind() != "attribute" {
        return false;
    }
    let Some(object) = func.child_by_field_name("object") else {
        return false;
    };
    let Some(receiver) = binding_name(object, src) else {
        return false;
    };
    if ctx.fastapi_names.contains(&receiver) {
        return true;
    }
    ctx.imported_fastapi && matches!(receiver.as_str(), "app" | "router" | "api")
}

fn collect_clients(
    node: Node,
    src: &[u8],
    caller: &str,
    in_test: bool,
    ctx: &HttpContext,
    clients: &mut Vec<HttpClientIr>,
) {
    if node.kind() == "call" {
        if let Some(cl) = client_from_call(node, src, caller, in_test, ctx) {
            clients.push(cl);
        }
    }
    let mut c = node.walk();
    for child in node.children(&mut c) {
        collect_clients(child, src, caller, in_test, ctx, clients);
    }
}

fn client_from_call(
    call: Node,
    src: &[u8],
    caller: &str,
    in_test: bool,
    ctx: &HttpContext,
) -> Option<HttpClientIr> {
    let func = call.child_by_field_name("function")?;
    let callee = node_text(func, src);
    if callee.contains("TestClient") {
        return None;
    }
    let (library, mut method) = proven_client_library_method(func, src, ctx)?;
    let args = call.child_by_field_name("arguments")?;
    let request_style = method == "REQUEST";
    if request_style {
        method = request_method_from_args(args, src).unwrap_or_else(|| "REQUEST".into());
    }
    let url_expr =
        structural_url_from_args(args, src, request_style).unwrap_or_else(|| "unknown".into());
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
        col: call.start_position().column as u32 + 1,
        in_test,
        job_role: String::new(),
    })
}

fn proven_client_library_method(
    func: Node,
    src: &[u8],
    ctx: &HttpContext,
) -> Option<(String, String)> {
    let callee = node_text(func, src);
    let method = http_method_from_callee(&callee)?;
    let lower = callee.to_ascii_lowercase();
    if lower.starts_with("httpx.") || lower.contains(".httpx.") {
        return Some(("httpx".into(), method));
    }
    if lower.starts_with("requests.") || lower.contains(".requests.") {
        return Some(("requests".into(), method));
    }
    if func.kind() != "attribute" {
        return None;
    }
    let object = func.child_by_field_name("object")?;
    let receiver = binding_name(object, src)?;
    if ctx.sql_sessions.contains(&receiver) {
        return None;
    }
    if ctx.http_clients.contains(&receiver) {
        let library = if ctx.imported_httpx {
            "httpx"
        } else if ctx.imported_requests {
            "requests"
        } else {
            "http"
        };
        return Some((library.into(), method));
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

fn request_method_from_args(args: Node, src: &[u8]) -> Option<String> {
    if let Some(kw) = keyword_arg(args, src, "method") {
        return string_or_ident(kw, src).map(|s| s.to_ascii_uppercase());
    }
    first_positional(args).and_then(|n| string_or_ident(n, src).map(|s| s.to_ascii_uppercase()))
}

fn structural_url_from_args(args: Node, src: &[u8], request_style: bool) -> Option<String> {
    if let Some(kw) = keyword_arg(args, src, "url") {
        return Some(structural_url(kw, src));
    }
    let positional: Vec<Node> = positional_args(args);
    let node = if request_style {
        positional.get(1).copied()
    } else {
        positional.first().copied()
    }?;
    Some(structural_url(node, src))
}

fn positional_args<'a>(args: Node<'a>) -> Vec<Node<'a>> {
    let mut out = Vec::new();
    let mut c = args.walk();
    for child in args.named_children(&mut c) {
        if child.kind() != "keyword_argument" {
            out.push(child);
        }
    }
    out
}

fn first_positional<'a>(args: Node<'a>) -> Option<Node<'a>> {
    positional_args(args).into_iter().next()
}

fn keyword_arg<'a>(args: Node<'a>, src: &[u8], name: &str) -> Option<Node<'a>> {
    let mut c = args.walk();
    for child in args.named_children(&mut c) {
        if child.kind() != "keyword_argument" {
            continue;
        }
        let key = child
            .child_by_field_name("name")
            .map(|n| node_text(n, src))
            .unwrap_or_default();
        if key == name {
            return child.child_by_field_name("value");
        }
    }
    None
}

fn string_or_ident(node: Node, src: &[u8]) -> Option<String> {
    match node.kind() {
        "string" | "concatenated_string" => Some(string_literal_value(node, src)),
        "identifier" => Some(node_text(node, src)),
        _ => None,
    }
}

fn structural_url(node: Node, src: &[u8]) -> String {
    match node.kind() {
        "string" | "concatenated_string" => {
            let value = string_literal_value(node, src);
            if value.is_empty() {
                "unknown".into()
            } else {
                value
            }
        }
        "identifier" => {
            let name = node_text(node, src);
            if is_valid_identifier(&name) {
                name
            } else {
                "unknown".into()
            }
        }
        "attribute" => {
            let text = node_text(node, src);
            if is_safe_attr_path(&text) {
                text
            } else {
                "unknown".into()
            }
        }
        "parenthesized_expression" => node
            .named_child(0)
            .map(|n| structural_url(n, src))
            .unwrap_or_else(|| "unknown".into()),
        _ => "unknown".into(),
    }
}

fn string_literal_value(node: Node, src: &[u8]) -> String {
    if node.kind() == "concatenated_string" {
        let mut out = String::new();
        let mut c = node.walk();
        for child in node.named_children(&mut c) {
            out.push_str(&string_literal_value(child, src));
        }
        return out;
    }
    if node.kind() == "string" {
        let mut out = String::new();
        let mut c = node.walk();
        for child in node.children(&mut c) {
            match child.kind() {
                "string_content" => out.push_str(&node_text(child, src)),
                "interpolation" => {
                    out.push('{');
                    out.push_str(&safe_interpolation(child, src));
                    out.push('}');
                }
                _ => {}
            }
        }
        if out.is_empty() {
            return "unknown".into();
        }
        return out;
    }
    "unknown".into()
}

fn safe_interpolation(node: Node, src: &[u8]) -> String {
    let inner = node.named_child(0).unwrap_or(node);
    match inner.kind() {
        "identifier" => {
            let name = node_text(inner, src);
            if is_valid_identifier(&name) {
                name
            } else {
                "unknown".into()
            }
        }
        "attribute" => {
            let text = node_text(inner, src);
            if is_safe_attr_path(&text) {
                text
            } else {
                "unknown".into()
            }
        }
        "call" => string_method_receiver(inner, src).unwrap_or_else(|| "unknown".into()),
        "subscript" => subscript_key(inner, src).unwrap_or_else(|| "unknown".into()),
        _ => "unknown".into(),
    }
}

fn path_from_url_expr(expr: &str) -> String {
    let trimmed = expr.trim().trim_matches(|c| c == '"' || c == '\'');
    if trimmed.is_empty() || trimmed == "unknown" {
        return "unknown".into();
    }
    // Leading base interpolation only: `{self._base}/v1/jobs` → `/v1/jobs`.
    // Mid-path placeholders such as `/jobs/{id}/status` stay intact.
    if trimmed.starts_with('{') {
        if let Some(end) = trimmed.find('}') {
            let rest = &trimmed[end + 1..];
            if rest.starts_with('/') {
                return rest.to_string();
            }
            if rest.is_empty() {
                return "unknown".into();
            }
        }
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
    if is_valid_identifier(trimmed) || is_safe_attr_path(trimmed) {
        return "unknown".into();
    }
    "unknown".into()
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

fn is_safe_attr_path(s: &str) -> bool {
    !s.is_empty()
        && s.split('.').all(|part| {
            let p = part.strip_prefix('_').unwrap_or(part);
            is_valid_identifier(part)
                || (!p.is_empty() && is_valid_identifier(p) && part.starts_with('_'))
        })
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
