//! Extract storage contracts from Helm values, templates, and manifests.

use crate::config_keys::{
    extract_helm_value_bindings, helm_values_context, is_helm_values_file, scrub_structural_value,
};
use crate::model::StorageContractRecord;
use crate::redact::scrub_http_text;

pub fn extract_helm_storage(path: &str, text: &str) -> Vec<StorageContractRecord> {
    let mut out = Vec::new();
    if is_helm_values_file(path) {
        let context = helm_values_context(path);
        for bind in extract_helm_value_bindings(path, text) {
            if bind.structural_value == "unknown" && !is_storage_key(&bind.key) {
                continue;
            }
            if let Some(kind) = storage_kind_for_key(&bind.key) {
                if bind.structural_value == "unknown" || is_storage_value(&bind.structural_value) {
                    out.push(StorageContractRecord {
                        file_path: path.to_string(),
                        kind: kind.into(),
                        name: bind.key.clone(),
                        structural_value: bind.structural_value,
                        role: "declared".into(),
                        in_test: false,
                        context: context.clone(),
                        line: bind.line,
                        sha: String::new(),
                    });
                }
            }
        }
    }
    let p = path.replace('\\', "/");
    if p.contains("/templates/") || p.ends_with(".yaml") || p.ends_with(".yml") {
        out.extend(extract_volume_mounts(path, text));
    }
    out
}

fn is_storage_key(key: &str) -> bool {
    storage_kind_for_key(key).is_some()
}

fn is_storage_value(value: &str) -> bool {
    value == "unknown"
        || value.starts_with('/')
        || value.starts_with("./")
        || value.ends_with('/')
        || value.contains("://")
        || value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

fn storage_kind_for_key(key: &str) -> Option<&'static str> {
    let last = key.rsplit('.').next().unwrap_or(key).to_ascii_lowercase();
    if last.contains("s3")
        || last.ends_with("bucket")
        || last.contains("endpointurl")
        || last.ends_with("prefix")
    {
        Some("s3")
    } else if last.contains("outdir") || last.contains("hfhome") || last.ends_with("dir") {
        Some("local_path")
    } else {
        None
    }
}

fn extract_volume_mounts(path: &str, text: &str) -> Vec<StorageContractRecord> {
    let context = if is_helm_values_file(path) {
        helm_values_context(path)
    } else {
        "template".into()
    };
    let mut out = Vec::new();
    let mut container = String::new();
    let mut in_containers = false;
    let mut containers_indent = 0usize;
    let lines: Vec<&str> = text.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if trimmed == "containers:" {
            in_containers = true;
            containers_indent = indent;
            continue;
        }
        if in_containers && !trimmed.is_empty() && indent <= containers_indent {
            in_containers = false;
        }
        let bare = trimmed.trim_start_matches('-').trim();
        if in_containers
            && trimmed.starts_with("- name:")
            && indent >= containers_indent
            && indent <= containers_indent + 2
        {
            if let Some(rest) = bare.strip_prefix("name:") {
                let candidate = rest.trim().trim_matches('"');
                if looks_container_name(candidate) {
                    container = candidate.to_string();
                }
            }
        }
        if let Some(rest) = bare.strip_prefix("mountPath:") {
            let mount = rest.trim().trim_matches('"');
            let vol = previous_name(&lines, idx).unwrap_or_else(|| "volume".into());
            let name = if container.is_empty() {
                vol
            } else {
                format!("{vol}@{container}")
            };
            let structural = if mount.contains("{{") {
                values_ref_or_unknown(mount)
            } else {
                scrub_structural_value("mountPath", mount)
            };
            out.push(StorageContractRecord {
                file_path: path.to_string(),
                kind: "volume".into(),
                name,
                structural_value: structural,
                role: "mount".into(),
                in_test: false,
                context: context.clone(),
                line: (idx as u32) + 1,
                sha: String::new(),
            });
        }
        if bare.starts_with("emptyDir:") || bare.starts_with("persistentVolumeClaim:") {
            let vol = previous_name(&lines, idx).unwrap_or_else(|| "volume".into());
            let kind = if bare.starts_with("emptyDir:") {
                "emptyDir"
            } else {
                "pvc"
            };
            out.push(StorageContractRecord {
                file_path: path.to_string(),
                kind: "volume".into(),
                name: vol,
                structural_value: kind.into(),
                role: "declared".into(),
                in_test: false,
                context: context.clone(),
                line: (idx as u32) + 1,
                sha: String::new(),
            });
        }
        if let Some(uri) = file_uri_in_line(trimmed) {
            out.push(StorageContractRecord {
                file_path: path.to_string(),
                kind: "file_url".into(),
                name: "file://".into(),
                structural_value: scrub_http_text(&uri),
                role: "producer".into(),
                in_test: path.contains("/tests/"),
                context: context.clone(),
                line: (idx as u32) + 1,
                sha: String::new(),
            });
        }
    }
    out
}

fn looks_container_name(name: &str) -> bool {
    !name.contains("{{") && name.chars().any(|c| c.is_ascii_lowercase())
}

fn values_ref_or_unknown(expr: &str) -> String {
    if let Some(start) = expr.find(".Values.") {
        expr[start + 8..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_')
            .collect()
    } else {
        "unknown".into()
    }
}

fn file_uri_in_line(line: &str) -> Option<String> {
    let start = line.find("file://")?;
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

fn previous_name(lines: &[&str], idx: usize) -> Option<String> {
    for line in lines[..idx].iter().rev().take(6) {
        let t = line.trim();
        if let Some(rest) = t
            .strip_prefix("- name:")
            .or_else(|| t.strip_prefix("name:"))
        {
            return Some(rest.trim().trim_matches('"').to_string());
        }
    }
    None
}
