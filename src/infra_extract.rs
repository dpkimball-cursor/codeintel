//! Extract Kubernetes workloads, Services, and declared resources from Git Helm.

use crate::config_keys::{helm_chart_dir, helm_values_context, is_helm_values_file};
use crate::model::{ResourceRecord, WorkloadRecord};

pub fn extract_workloads(path: &str, text: &str) -> Vec<WorkloadRecord> {
    if !is_k8s_manifest(path, text) {
        return Vec::new();
    }
    let chart = helm_chart_dir(path).unwrap_or_else(|| chart_from_path(path));
    let mut out = Vec::new();
    let mut line_base = 0u32;
    for doc in split_documents(text) {
        let kind = yaml_kind(doc.text).unwrap_or_default();
        if kind != "Deployment" && kind != "Service" && kind != "StatefulSet" {
            line_base += doc.line_count;
            continue;
        }
        let name = metadata_name(doc.text).unwrap_or_else(|| chart_leaf(&chart));
        let kind_line = line_base + kind_line(doc.text);
        if kind == "Service" {
            out.push(WorkloadRecord {
                file_path: path.to_string(),
                kind: kind.clone(),
                name: name.clone(),
                chart: chart.clone(),
                image: String::new(),
                ports: collect_ports(doc.text),
                repo_alias: evidence_alias(&chart, ""),
                module: String::new(),
                container: String::new(),
                context: "template".into(),
                line: kind_line,
                sha: String::new(),
            });
        } else {
            let containers = extract_containers(doc.text);
            if containers.is_empty() {
                out.push(WorkloadRecord {
                    file_path: path.to_string(),
                    kind: kind.clone(),
                    name: name.clone(),
                    chart: chart.clone(),
                    image: String::new(),
                    ports: Vec::new(),
                    repo_alias: evidence_alias(&chart, ""),
                    module: String::new(),
                    container: String::new(),
                    context: "template".into(),
                    line: kind_line,
                    sha: String::new(),
                });
            }
            for c in containers {
                out.push(WorkloadRecord {
                    file_path: path.to_string(),
                    kind: kind.clone(),
                    name: name.clone(),
                    chart: chart.clone(),
                    image: c.image.clone(),
                    ports: c.ports,
                    repo_alias: evidence_alias(&chart, &c.image),
                    module: c.module.clone(),
                    container: c.name,
                    context: "template".into(),
                    line: line_base + c.line,
                    sha: String::new(),
                });
            }
        }
        line_base += doc.line_count;
    }
    out
}

struct DocSlice<'a> {
    text: &'a str,
    line_count: u32,
}

struct ContainerFact {
    name: String,
    image: String,
    ports: Vec<String>,
    module: String,
    line: u32,
}

fn split_documents(text: &str) -> Vec<DocSlice<'_>> {
    let mut docs = Vec::new();
    let mut start = 0usize;
    let mut line_count = 0u32;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let line_start = i;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        let line = &text[line_start..i];
        if i < bytes.len() {
            i += 1;
        }
        if line.trim() == "---" && line_count > 0 {
            docs.push(DocSlice {
                text: &text[start..line_start],
                line_count,
            });
            start = i;
            line_count = 1;
            continue;
        }
        line_count += 1;
    }
    if start < text.len() || docs.is_empty() {
        docs.push(DocSlice {
            text: &text[start..],
            line_count: line_count.max(1),
        });
    }
    docs
}

fn extract_containers(text: &str) -> Vec<ContainerFact> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed == "containers:" {
            let base_indent = lines[i].len() - lines[i].trim_start().len();
            i += 1;
            while i < lines.len() {
                let line = lines[i];
                if line.trim().is_empty() {
                    i += 1;
                    continue;
                }
                let indent = line.len() - line.trim_start().len();
                let trimmed = line.trim();
                // kubectl-style YAML may align the sequence dash with `containers:`.
                if indent < base_indent || (indent == base_indent && !trimmed.starts_with('-')) {
                    break;
                }
                if trimmed.starts_with("- ") || trimmed == "-" {
                    let start = i;
                    let item_indent = indent;
                    i += 1;
                    while i < lines.len() {
                        let next = lines[i];
                        if next.trim().is_empty() {
                            i += 1;
                            continue;
                        }
                        let nindent = next.len() - next.trim_start().len();
                        if nindent <= item_indent {
                            break;
                        }
                        i += 1;
                    }
                    out.push(parse_container(&lines[start..i], (start as u32) + 1));
                    continue;
                }
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

fn parse_container(lines: &[&str], line: u32) -> ContainerFact {
    let mut name = String::new();
    let mut image = String::new();
    let mut ports = Vec::new();
    let mut module = String::new();
    for raw in lines {
        let t = raw.trim().trim_start_matches('-').trim();
        if name.is_empty() {
            if let Some(rest) = t.strip_prefix("name:") {
                name = rest.trim().trim_matches('"').to_string();
            }
        }
        if let Some(rest) = t.strip_prefix("image:") {
            image = normalize_image(rest.trim().trim_matches('"'));
        }
        if module.is_empty() {
            if let Some(found) = command_module(t) {
                module = found;
            }
        }
        if let Some(rest) = t.strip_prefix("containerPort:") {
            let p = rest.trim().trim_matches('"');
            if !p.is_empty() {
                ports.push(p.to_string());
            }
        }
    }
    if name.is_empty() {
        name = "container".into();
    }
    ContainerFact {
        name,
        image,
        ports,
        module,
        line,
    }
}

fn command_module(line: &str) -> Option<String> {
    let rest = line.strip_prefix("command:")?;
    for token in
        rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.' && c != ':')
    {
        if let Some((pkg, _)) = token.split_once(':') {
            if pkg.contains('.') && pkg.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
                return Some(pkg.split('.').next().unwrap_or(pkg).to_string());
            }
        }
    }
    None
}

fn normalize_image(img: &str) -> String {
    if img.contains(".Values.image.repository") {
        "values.image.repository".into()
    } else {
        img.to_string()
    }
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

/// Evidence-backed identity: image repository leaf, otherwise the chart leaf.
/// Does not map chart names onto corpus repository names.
pub fn evidence_alias(chart: &str, image: &str) -> String {
    if let Some(leaf) = image_repository_leaf(image) {
        return leaf;
    }
    chart_leaf(chart)
}

fn image_repository_leaf(image: &str) -> Option<String> {
    if image.is_empty() || image == "values.image.repository" {
        return None;
    }
    let no_tag = image.split('@').next().unwrap_or(image);
    let no_tag = no_tag.rsplit_once(':').map(|(a, _)| a).unwrap_or(no_tag);
    let leaf = no_tag.rsplit('/').next().unwrap_or(no_tag);
    if leaf.is_empty() {
        None
    } else {
        Some(leaf.to_string())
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
