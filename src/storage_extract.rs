//! Extract storage contracts from Helm values, templates, and manifests.

use crate::config_keys::{
    extract_helm_value_bindings, helm_chart_dir, helm_values_context, is_helm_values_file,
    scrub_structural_value,
};
use crate::model::StorageContractRecord;
use crate::redact::scrub_http_text;

pub fn extract_helm_storage(path: &str, text: &str) -> Vec<StorageContractRecord> {
    let mut out = Vec::new();
    if is_helm_values_file(path) {
        let context = helm_values_context(path);
        for bind in extract_helm_value_bindings(path, text) {
            if let Some(kind) = storage_kind_for_key(&bind.key) {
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
    let p = path.replace('\\', "/");
    if p.contains("/templates/") || p.ends_with(".yaml") || p.ends_with(".yml") {
        out.extend(extract_volume_mounts(path, text));
    }
    out
}

fn storage_kind_for_key(key: &str) -> Option<&'static str> {
    let k = key.to_ascii_lowercase();
    if k.contains("s3") || k.ends_with("bucket") || k.contains("endpointurl") {
        Some("s3")
    } else if k.contains("outdir") || k.contains("hfhome") || k.ends_with("dir") {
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
    let lines: Vec<&str> = text.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("mountPath:") {
            let mount = rest.trim().trim_matches('"');
            let name = previous_name(&lines, idx).unwrap_or_else(|| "volume".into());
            out.push(StorageContractRecord {
                file_path: path.to_string(),
                kind: "volume".into(),
                name,
                structural_value: scrub_structural_value("mountPath", mount),
                role: "mount".into(),
                in_test: false,
                context: context.clone(),
                line: (idx as u32) + 1,
                sha: String::new(),
            });
        }
        if trimmed.starts_with("emptyDir:") || trimmed.starts_with("persistentVolumeClaim:") {
            let name = previous_name(&lines, idx).unwrap_or_else(|| "volume".into());
            let kind = if trimmed.starts_with("emptyDir:") {
                "emptyDir"
            } else {
                "pvc"
            };
            out.push(StorageContractRecord {
                file_path: path.to_string(),
                kind: "volume".into(),
                name,
                structural_value: kind.into(),
                role: "declared".into(),
                in_test: false,
                context: context.clone(),
                line: (idx as u32) + 1,
                sha: String::new(),
            });
        }
        if trimmed.contains("file://") {
            out.push(StorageContractRecord {
                file_path: path.to_string(),
                kind: "file_url".into(),
                name: "file://".into(),
                structural_value: scrub_http_text(trimmed),
                role: "producer".into(),
                in_test: path.contains("/tests/"),
                context: context.clone(),
                line: (idx as u32) + 1,
                sha: String::new(),
            });
        }
    }
    let _ = helm_chart_dir(path);
    out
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
