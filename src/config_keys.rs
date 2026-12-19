//! Extract architectural config keys from manifests into bindb.
//!
//! Payloads are dotted keys plus identifier tokens (env names, Docker flags).
//! Full extra_args strings and URLs are not stored.
//! Structural Helm/settings values are extracted separately and scrubbed.

use crate::model::{ConfigBindingRecord, ConfigKeyRecord};
use crate::redact::scrub_http_text;

pub fn is_dpk_toml(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p == "dpk.toml" || p.ends_with("/dpk.toml")
}

pub fn is_env_manifest(path: &str, text: &str) -> bool {
    let p = path.replace('\\', "/").to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or("");
    if name == "dockerfile" {
        return true;
    }
    let yaml = p.ends_with(".yaml") || p.ends_with(".yml") || p.ends_with(".tpl");
    if !yaml {
        return false;
    }
    name.starts_with("values")
        || p.contains("/templates/")
        || p.contains("/charts/")
        || text.contains("OLLAMA_HOST")
}

/// Helm values/templates and Dockerfiles: env names as keys, not blobs.
pub fn extract_env_manifest(path: &str, text: &str) -> Vec<ConfigKeyRecord> {
    if !is_env_manifest(path, text) {
        return Vec::new();
    }
    let mut tokens = env_tokens(text);
    if text.contains("OLLAMA_HOST") && !tokens.iter().any(|t| t == "OLLAMA_HOST") {
        tokens.push("OLLAMA_HOST".into());
    }
    // values-dev.yaml has `ollama.host` but not the env name string.
    if is_helm_values_file(path)
        && yaml_key_present(text, "ollama")
        && !tokens.iter().any(|t| t == "OLLAMA_HOST")
    {
        tokens.push("OLLAMA_HOST".into());
    }
    tokens.sort();
    tokens.dedup();
    tokens
        .into_iter()
        .filter(|t| t.len() >= 8)
        .map(|t| ConfigKeyRecord {
            file_path: path.to_string(),
            key: format!("env.{t}"),
            value_tokens: vec![t],
        })
        .collect()
}

pub fn is_helm_values_file(path: &str) -> bool {
    let name = path
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    name == "values.yaml"
        || name == "values.yml"
        || (name.starts_with("values-") && (name.ends_with(".yaml") || name.ends_with(".yml")))
}

/// Chart directory for a template or values file (`charts/foo` from `charts/foo/templates/x`).
pub fn helm_chart_dir(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    if let Some(i) = p.find("/templates/") {
        return Some(p[..i].to_string());
    }
    if is_helm_values_file(&p) {
        return Some(
            p.rsplit_once('/')
                .map(|(d, _)| d.to_string())
                .unwrap_or_default(),
        );
    }
    None
}

fn yaml_key_present(text: &str, key: &str) -> bool {
    let prefix = format!("{key}:");
    text.lines().any(|line| {
        let t = line.trim();
        !t.starts_with('#') && (t == prefix.as_str() || t.starts_with(&prefix))
    })
}

pub fn extract_dpk_toml(path: &str, text: &str) -> Vec<ConfigKeyRecord> {
    let Ok(value) = text.parse::<toml::Value>() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    flatten(path, "", &value, &mut out);
    out
}

fn flatten(file_path: &str, prefix: &str, value: &toml::Value, out: &mut Vec<ConfigKeyRecord>) {
    match value {
        toml::Value::Table(table) => {
            for (k, child) in table {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(file_path, &next, child, out);
            }
        }
        toml::Value::Array(items) => {
            let mut tokens = Vec::new();
            for item in items {
                match item {
                    toml::Value::String(s) => tokens.extend(tokens_from_str(s)),
                    other => flatten(file_path, prefix, other, out),
                }
            }
            tokens.sort();
            tokens.dedup();
            if !prefix.is_empty() {
                out.push(ConfigKeyRecord {
                    file_path: file_path.to_string(),
                    key: prefix.to_string(),
                    value_tokens: tokens,
                });
            }
        }
        toml::Value::String(s) => {
            if prefix.is_empty() {
                return;
            }
            out.push(ConfigKeyRecord {
                file_path: file_path.to_string(),
                key: prefix.to_string(),
                value_tokens: tokens_from_str(s),
            });
        }
        _ => {
            if !prefix.is_empty() {
                out.push(ConfigKeyRecord {
                    file_path: file_path.to_string(),
                    key: prefix.to_string(),
                    value_tokens: Vec::new(),
                });
            }
        }
    }
}

fn tokens_from_str(s: &str) -> Vec<String> {
    let mut tokens = env_tokens(s);
    for word in s.split_whitespace() {
        let word = word.trim_matches(|c: char| c == ',' || c == '"' || c == '\'');
        if word.starts_with("--") && word.len() >= 8 {
            tokens.push(word.to_string());
        }
    }
    tokens.sort();
    tokens.dedup();
    tokens
}

fn env_tokens(s: &str) -> Vec<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_uppercase() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_uppercase() || bytes[i].is_ascii_digit() || bytes[i] == b'_')
            {
                i += 1;
            }
            if i - start >= 8 {
                out.push(s[start..i].to_string());
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Overlay context from a values filename: default, dev, qa, or the suffix.
pub fn helm_values_context(path: &str) -> String {
    let name = path
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if name == "values.yaml" || name == "values.yml" {
        return "default".into();
    }
    if let Some(rest) = name.strip_prefix("values-") {
        return rest
            .trim_end_matches(".yaml")
            .trim_end_matches(".yml")
            .to_string();
    }
    String::new()
}

pub fn extract_helm_value_bindings(path: &str, text: &str) -> Vec<ConfigBindingRecord> {
    if !is_helm_values_file(path) {
        return Vec::new();
    }
    let context = helm_values_context(path);
    let chart = helm_chart_dir(path).unwrap_or_default();
    flatten_yaml_bindings(path, text, &context, &chart)
}

pub fn extract_helm_template_bindings(path: &str, text: &str) -> Vec<ConfigBindingRecord> {
    let p = path.replace('\\', "/");
    if !(p.contains("/templates/") || p.ends_with(".tpl")) {
        return Vec::new();
    }
    let chart = helm_chart_dir(path).unwrap_or_default();
    let mut out = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(name) = env_name_from_line(trimmed) {
            let mut value_expr = String::new();
            let mut values_ref = String::new();
            if i + 1 < lines.len() {
                let next = lines[i + 1].trim();
                if let Some(v) = next.strip_prefix("value:") {
                    value_expr = v.trim().to_string();
                    values_ref = values_ref_from_expr(&value_expr);
                }
            }
            let structural = if !values_ref.is_empty() {
                values_ref.clone()
            } else if value_expr.is_empty() {
                "unknown".into()
            } else {
                scrub_structural_value(&name, &strip_helm_quotes(&value_expr))
            };
            out.push(ConfigBindingRecord {
                file_path: path.to_string(),
                key: name.clone(),
                kind: "helm_env".into(),
                structural_value: structural,
                context: "template".into(),
                chart: chart.clone(),
                propagates_to: values_ref,
                line: (i as u32) + 1,
                sha: String::new(),
            });
        }
        i += 1;
    }
    out
}

fn flatten_yaml_bindings(
    path: &str,
    text: &str,
    context: &str,
    chart: &str,
) -> Vec<ConfigBindingRecord> {
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if trimmed.starts_with('-') {
            continue;
        }
        let Some((raw_key, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().trim_matches('"');
        if key.is_empty() {
            continue;
        }
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        let dotted = if let Some((_, parent)) = stack.last() {
            format!("{parent}.{key}")
        } else {
            key.to_string()
        };
        let val = raw_val.trim();
        if val.is_empty() {
            stack.push((indent, dotted));
            continue;
        }
        let structural = scrub_structural_value(&dotted, &unquote(val));
        out.push(ConfigBindingRecord {
            file_path: path.to_string(),
            key: dotted,
            kind: "helm_value".into(),
            structural_value: structural,
            context: context.to_string(),
            chart: chart.to_string(),
            propagates_to: String::new(),
            line: (idx as u32) + 1,
            sha: String::new(),
        });
    }
    out
}

fn env_name_from_line(trimmed: &str) -> Option<String> {
    let rest = trimmed.strip_prefix("- name:")?.trim();
    let name = unquote(rest);
    if name
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && name.len() >= 2
    {
        Some(name)
    } else {
        None
    }
}

fn values_ref_from_expr(expr: &str) -> String {
    let Some(start) = expr.find(".Values.") else {
        return String::new();
    };
    let rest = &expr[start + 8..];
    rest.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_')
        .collect()
}

fn strip_helm_quotes(expr: &str) -> String {
    expr.replace("{{", "")
        .replace("}}", "")
        .replace("| quote", "")
        .trim()
        .to_string()
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').trim_matches('\'').to_string()
}

pub fn scrub_structural_value(key: &str, value: &str) -> String {
    if value.is_empty() {
        return "unknown".into();
    }
    if is_secret_key(key) {
        return "redacted".into();
    }
    let scrubbed = scrub_http_text(value);
    if is_validated_structural(key, &scrubbed) {
        scrubbed
    } else {
        "unknown".into()
    }
}

fn is_secret_key(key: &str) -> bool {
    key.split('.')
        .any(|segment| is_secret_segment(&segment.to_ascii_lowercase()))
}

fn is_secret_segment(lower: &str) -> bool {
    if is_safe_storage_prefix_key(lower) {
        return false;
    }
    lower == "auth"
        || lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("credential")
        || lower.contains("apikey")
        || lower.ends_with("api_key")
}

fn is_safe_storage_prefix_key(lower: &str) -> bool {
    lower == "keyprefix" || lower == "prefix" || lower.ends_with("keyprefix")
}

fn is_validated_structural(key: &str, value: &str) -> bool {
    if value == "unknown" || value == "redacted" {
        return true;
    }
    let last = key.rsplit('.').next().unwrap_or(key).to_ascii_lowercase();
    if value == "true" || value == "false" {
        return is_flag_key(&last);
    }
    if value.chars().all(|c| c.is_ascii_digit()) {
        return is_numeric_key(&last);
    }
    if is_resource_quantity(value) {
        return last == "cpu" || last == "memory" || last.contains("gpu");
    }
    if looks_url(value) {
        return is_url_key(&last) || last.contains("endpoint");
    }
    if looks_fs_path(value) {
        return is_path_key(&last) || is_safe_storage_prefix_key(&last);
    }
    if looks_model_id(value) {
        return last.ends_with("modelid") || last == "repository" || last == "tag";
    }
    if looks_identifier(value) {
        return is_identifier_key(&last);
    }
    false
}

fn is_flag_key(last: &str) -> bool {
    last.starts_with("use")
        || last.starts_with("enable")
        || last.ends_with("enabled")
        || last.contains("s3")
}

fn is_numeric_key(last: &str) -> bool {
    last.contains("port")
        || last.contains("replica")
        || last.contains("gpu")
        || last == "cpu"
        || last == "memory"
}

fn is_resource_quantity(value: &str) -> bool {
    (value.ends_with('m') || value.ends_with("Gi") || value.ends_with("Mi"))
        && value
            .trim_end_matches(|c: char| c.is_ascii_alphabetic())
            .chars()
            .all(|c| c.is_ascii_digit())
}

fn looks_url(value: &str) -> bool {
    value.contains("://") || value.contains(".svc.")
}

fn looks_fs_path(value: &str) -> bool {
    value.starts_with('/')
        || value.starts_with("./")
        || (value.ends_with('/')
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')))
}

fn looks_model_id(value: &str) -> bool {
    value.contains('/')
        && !value.contains(' ')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
}

fn looks_identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
}

fn is_url_key(last: &str) -> bool {
    last.ends_with("url") || last.ends_with("host") || last.contains("endpoint")
}

fn is_path_key(last: &str) -> bool {
    last.ends_with("dir")
        || last.ends_with("path")
        || last.contains("outdir")
        || last.contains("hfhome")
}

fn is_identifier_key(last: &str) -> bool {
    last.ends_with("bucket")
        || last.ends_with("backend")
        || last == "repository"
        || last == "tag"
        || last.ends_with("modelid")
        || is_safe_storage_prefix_key(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_docker_extra_args_tokens() {
        let text = r#"
[project]
name = "binder-server"
[docker]
image_name = "binder-server"
extra_args = "--build-arg CARGO_REGISTRIES_DPK_INDEX=sparse+http://host.docker.internal:31127/api/v1/crates/"
"#;
        let keys = extract_dpk_toml("dpk.toml", text);
        let extra = keys.iter().find(|k| k.key == "docker.extra_args").unwrap();
        assert!(extra
            .value_tokens
            .iter()
            .any(|t| t == "CARGO_REGISTRIES_DPK_INDEX"));
        assert!(extra.value_tokens.iter().any(|t| t == "--build-arg"));
        assert!(!extra
            .value_tokens
            .iter()
            .any(|t| t.contains("http://") || t == "binder-server"));
    }

    #[test]
    fn extracts_ollama_host_from_helm_template() {
        let text = "- name: OLLAMA_HOST\n  value: {{ .host | quote }}\n";
        let keys = extract_env_manifest("charts/templates/_helpers.tpl", text);
        assert!(keys.iter().any(|k| k.key == "env.OLLAMA_HOST"));
        assert!(!is_env_manifest("README.md", text));
        assert!(extract_env_manifest("README.md", text).is_empty());
    }

    #[test]
    fn values_overlay_without_env_string_still_gets_ollama_host() {
        let text = "ollama:\n  host: \"http://dev-proxies-ollama.dev.svc.cluster.local:11434\"\n";
        let keys = extract_env_manifest("charts/app/values-dev.yaml", text);
        assert!(keys.iter().any(|k| k.key == "env.OLLAMA_HOST"));
    }
}
