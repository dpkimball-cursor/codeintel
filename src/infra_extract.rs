//! Extract Kubernetes workloads, Services, and declared resources from Git Helm.

use crate::config_keys::{helm_chart_dir, helm_values_context, is_helm_values_file};
use crate::model::{ResourceRecord, WorkloadRecord};

pub fn extract_workloads(path: &str, text: &str) -> Vec<WorkloadRecord> {
    if !is_k8s_manifest(path, text) {
        return Vec::new();
    }
    let kind = yaml_kind(text).unwrap_or_default();
    if kind != "Deployment" && kind != "Service" && kind != "StatefulSet" {
        return Vec::new();
    }
    let chart = helm_chart_dir(path).unwrap_or_else(|| chart_from_path(path));
    let name = metadata_name(text).unwrap_or_else(|| chart_leaf(&chart));
    let image = container_image(text);
    let ports = collect_ports(text);
    let repo_alias = repo_alias(&chart, &image);
    let line = kind_line(text);
    vec![WorkloadRecord {
        file_path: path.to_string(),
        kind,
        name,
        chart,
        image,
        ports,
        repo_alias,
        context: "template".into(),
        line,
        sha: String::new(),
    }]
}

pub fn extract_resources(path: &str, text: &str) -> Vec<ResourceRecord> {
    if !is_helm_values_file(path) && !is_k8s_manifest(path, text) {
        return Vec::new();
    }
    let context = if is_helm_values_file(path) {
        helm_values_context(path)
    } else {
        "template".into()
    };
    let workload = helm_chart_dir(path)
        .map(|c| chart_leaf(&c))
        .unwrap_or_else(|| chart_from_path(path));
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        for key in ["nvidia.com/gpu", "cpu", "memory"] {
            if let Some(qty) = resource_quantity(trimmed, key) {
                out.push(ResourceRecord {
                    file_path: path.to_string(),
                    workload: workload.clone(),
                    resource: key.to_string(),
                    quantity: qty,
                    context: context.clone(),
                    line: (idx as u32) + 1,
                    sha: String::new(),
                });
            }
        }
    }
    out
}

pub fn is_k8s_manifest(path: &str, text: &str) -> bool {
    let p = path.replace('\\', "/").to_ascii_lowercase();
    let yaml = p.ends_with(".yaml") || p.ends_with(".yml") || p.ends_with(".tpl");
    yaml && (text.contains("kind: Deployment")
        || text.contains("kind: Service")
        || text.contains("kind: StatefulSet")
        || p.contains("/templates/"))
}

fn yaml_kind(text: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("kind:") {
            return Some(rest.trim().to_string());
        }
    }
    None
}

fn metadata_name(text: &str) -> Option<String> {
    let mut in_meta = false;
    for line in text.lines() {
        let t = line.trim();
        if t == "metadata:" {
            in_meta = true;
            continue;
        }
        if in_meta {
            if let Some(rest) = t.strip_prefix("name:") {
                let name = rest.trim().trim_matches('"');
                if name.contains("{{") {
                    return None;
                }
                return Some(name.to_string());
            }
            if !line.starts_with(' ') && !line.starts_with('\t') && !t.is_empty() {
                break;
            }
        }
    }
    None
}

fn container_image(text: &str) -> String {
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("image:") {
            let img = rest.trim().trim_matches('"');
            if img.contains(".Values.image.repository") {
                return "values.image.repository".into();
            }
            if !img.is_empty() {
                return img.to_string();
            }
        }
    }
    String::new()
}

fn collect_ports(text: &str) -> Vec<String> {
    let mut ports = Vec::new();
    for line in text.lines() {
        let t = line.trim().trim_start_matches('-').trim();
        for prefix in ["containerPort:", "targetPort:", "port:"] {
            if let Some(rest) = t.strip_prefix(prefix) {
                let p = rest.trim().trim_matches('"');
                if !p.is_empty() && !ports.iter().any(|x| x == p) {
                    ports.push(p.to_string());
                }
            }
        }
    }
    ports
}

fn kind_line(text: &str) -> u32 {
    for (i, line) in text.lines().enumerate() {
        if line.trim().starts_with("kind:") {
            return (i as u32) + 1;
        }
    }
    1
}

fn resource_quantity(trimmed: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    let rest = trimmed.strip_prefix(&prefix)?;
    let qty = rest.trim().trim_matches('"');
    if qty.is_empty() {
        None
    } else {
        Some(qty.to_string())
    }
}

pub fn repo_alias(chart: &str, image: &str) -> String {
    let hay = format!("{chart} {image}").to_ascii_lowercase();
    if hay.contains("keepsake-sd-api") || hay.contains("image-sd") {
        "image-sd".into()
    } else if hay.contains("keepsake-media") {
        "keepsake-media".into()
    } else if hay.contains("foreman") {
        "foreman".into()
    } else {
        chart_leaf(chart)
    }
}

fn chart_leaf(chart: &str) -> String {
    chart
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(chart)
        .to_string()
}

fn chart_from_path(path: &str) -> String {
    let p = path.replace('\\', "/");
    p.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or(p)
}
