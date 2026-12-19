//! Cross-repo runtime linking over extracted HTTP, config, infra, and storage facts.

use crate::error::Result;
use crate::ids::{
    prefix_cfgbind, prefix_http_cl, prefix_http_ep, prefix_path_helper, prefix_runtime,
    prefix_storage, prefix_storage_finding, prefix_workload, runtime_edge_id, storage_finding_id,
    ACTOR, PREFIX_ALL_REPOS,
};
use crate::indexer::decode_obj;
use crate::model::{
    ConfigBindingRecord, HttpClientRecord, HttpEndpointRecord, PathHelperRecord, RepoRecord,
    RuntimeEdgeRecord, StorageContractRecord, StorageFindingRecord, WorkloadRecord,
};
use bindb::{BinderStore, Provenance, ProvenanceSource, Transaction};
use std::collections::HashSet;

pub fn link_runtime(store: &BinderStore) -> Result<u64> {
    let repos = list_repos(store)?;
    let mut clients = Vec::new();
    let mut endpoints = Vec::new();
    let mut bindings = Vec::new();
    let mut workloads = Vec::new();
    let mut storage = Vec::new();
    let mut helpers = Vec::new();
    for repo in &repos {
        clients.extend(load_clients(store, repo)?);
        endpoints.extend(load_endpoints(store, repo)?);
        bindings.extend(load_bindings(store, repo)?);
        workloads.extend(load_workloads(store, repo)?);
        storage.extend(load_storage(store, repo)?);
        helpers.extend(load_helpers(store, repo)?);
    }

    let contexts = overlay_contexts(&bindings, &workloads);
    let mut edges = Vec::new();
    for (repo, client) in &clients {
        if client.in_test {
            continue;
        }
        let paths = resolve_paths(client, repo, &helpers);
        let location_keys = location_keys_for(repo, client, &bindings);
        for context in &contexts {
            for path in &paths {
                edges.push(link_one(
                    repo,
                    client,
                    path,
                    context,
                    &location_keys,
                    &bindings,
                    &workloads,
                    &endpoints,
                    &repos,
                ));
            }
        }
    }

    let findings = storage_findings(&repos, &clients, &storage, &contexts);
    persist_runtime(store, &edges, &findings)?;
    Ok(edges.len() as u64)
}

fn list_repos(store: &BinderStore) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for v in store.list(PREFIX_ALL_REPOS)? {
        if let Ok(rec) = decode_obj::<RepoRecord>(&v) {
            names.push(rec.name);
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

fn load_clients(store: &BinderStore, repo: &str) -> Result<Vec<(String, HttpClientRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_http_cl(repo))? {
        if let Ok(rec) = decode_obj::<HttpClientRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_endpoints(store: &BinderStore, repo: &str) -> Result<Vec<(String, HttpEndpointRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_http_ep(repo))? {
        if let Ok(rec) = decode_obj::<HttpEndpointRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_bindings(store: &BinderStore, repo: &str) -> Result<Vec<(String, ConfigBindingRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_cfgbind(repo))? {
        if let Ok(rec) = decode_obj::<ConfigBindingRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_workloads(store: &BinderStore, repo: &str) -> Result<Vec<(String, WorkloadRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_workload(repo))? {
        if let Ok(rec) = decode_obj::<WorkloadRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_storage(store: &BinderStore, repo: &str) -> Result<Vec<(String, StorageContractRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_storage(repo))? {
        if let Ok(rec) = decode_obj::<StorageContractRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_helpers(store: &BinderStore, repo: &str) -> Result<Vec<(String, PathHelperRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_path_helper(repo))? {
        if let Ok(rec) = decode_obj::<PathHelperRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn overlay_contexts(
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
) -> Vec<String> {
    let mut set = HashSet::new();
    set.insert("source".into());
    for (_, b) in bindings {
        if !b.context.is_empty() && b.context != "template" {
            set.insert(b.context.clone());
        }
    }
    for (_, w) in workloads {
        if !w.context.is_empty() && w.context != "template" {
            set.insert(w.context.clone());
        }
    }
    let mut out: Vec<_> = set.into_iter().collect();
    out.sort();
    out
}

fn resolve_paths(
    client: &HttpClientRecord,
    repo: &str,
    helpers: &[(String, PathHelperRecord)],
) -> Vec<String> {
    if client.path_template.starts_with('/') {
        return vec![client.path_template.clone()];
    }
    let mut paths: Vec<String> = helpers
        .iter()
        .filter(|(r, h)| r == repo && !h.in_test && h.path_template.starts_with('/'))
        .map(|(_, h)| h.path_template.clone())
        .collect();
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        vec![client.path_template.clone()]
    } else {
        paths
    }
}

fn location_keys_for(
    repo: &str,
    client: &HttpClientRecord,
    bindings: &[(String, ConfigBindingRecord)],
) -> Vec<String> {
    let mut keys = Vec::new();
    for (_, b) in bindings {
        if b.file_path == client.file_path
            && (b.kind == "process_env" || b.kind == "settings")
            && looks_location_key(&b.key)
        {
            keys.push(b.key.clone());
        }
    }
    if keys.is_empty() {
        for (r, b) in bindings {
            if r == repo
                && (b.kind == "process_env" || b.kind == "settings")
                && looks_location_key(&b.key)
                && (b.file_path.contains("config") || b.key.contains("URL"))
            {
                keys.push(b.key.clone());
            }
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

fn looks_location_key(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    k.ends_with("_URL") || k.ends_with("_HOST") || k.contains("INFERENCE")
}

#[allow(clippy::too_many_arguments)]
fn link_one(
    repo: &str,
    client: &HttpClientRecord,
    path: &str,
    context: &str,
    location_keys: &[String],
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
    endpoints: &[(String, HttpEndpointRecord)],
    repos: &[String],
) -> RuntimeEdgeRecord {
    let (location_key, location_value) = bound_location(repo, context, location_keys, bindings);
    let target = resolve_target(
        repo,
        context,
        &location_value,
        path,
        client,
        workloads,
        endpoints,
        repos,
    );
    let confidence = if client.in_test {
        "unresolved"
    } else if target.verified {
        "verified_static"
    } else if target.repo.is_some() || path.starts_with('/') {
        "inferred_candidate"
    } else {
        "unresolved"
    };
    RuntimeEdgeRecord {
        from_repo: repo.to_string(),
        to_repo: target.repo.unwrap_or_default(),
        method: client.method.clone(),
        path_template: path.to_string(),
        location_key,
        location_value,
        confidence: confidence.into(),
        context: context.to_string(),
        alias_chart: target.chart,
        alias_image: target.image,
        evidence_path: client.file_path.clone(),
        evidence_line: client.line,
        evidence_sha: client.sha.clone(),
    }
}

fn bound_location(
    repo: &str,
    context: &str,
    location_keys: &[String],
    bindings: &[(String, ConfigBindingRecord)],
) -> (String, String) {
    if context == "source" {
        return (String::new(), "unknown".into());
    }
    for key in location_keys {
        // Helm values in the infra repo, scoped by overlay context.
        for (_, b) in bindings {
            if b.context != context {
                continue;
            }
            if !b.propagates_to.is_empty()
                && b.propagates_to == *key
                && is_bound_url(&b.structural_value)
            {
                return (key.clone(), b.structural_value.clone());
            }
            if helm_key_matches(&b.key, key) && is_bound_url(&b.structural_value) {
                return (key.clone(), b.structural_value.clone());
            }
        }
        // Process default is not a deployment binding.
        let _ = repo;
    }
    (
        location_keys.first().cloned().unwrap_or_default(),
        "unknown".into(),
    )
}

fn helm_key_matches(helm_key: &str, env_key: &str) -> bool {
    let h = helm_key.replace('.', "").to_ascii_lowercase();
    let e = env_key.replace('_', "").to_ascii_lowercase();
    h == e || h.ends_with(&e) || e.ends_with(&h)
}

fn is_bound_url(value: &str) -> bool {
    value.contains("://") || value.contains(".svc.")
}

struct TargetHit {
    repo: Option<String>,
    chart: String,
    image: String,
    verified: bool,
}

#[allow(clippy::too_many_arguments)]
fn resolve_target(
    from_repo: &str,
    context: &str,
    location_value: &str,
    path: &str,
    client: &HttpClientRecord,
    workloads: &[(String, WorkloadRecord)],
    endpoints: &[(String, HttpEndpointRecord)],
    repos: &[String],
) -> TargetHit {
    let host = host_of(location_value);
    let mut matched_repo = None;
    let mut chart = String::new();
    let mut image = String::new();
    if let Some(host) = host.as_deref() {
        for (repo, w) in workloads {
            if host_matches_workload(host, repo, w) {
                chart = w.chart.clone();
                image = w.image.clone();
                matched_repo =
                    app_repo_for_workload(w, repos, endpoints, from_repo).or_else(|| {
                        if repo != from_repo
                            && endpoints.iter().any(|(r, ep)| r == repo && !ep.in_test)
                        {
                            Some(repo.clone())
                        } else {
                            None
                        }
                    });
                if matched_repo.is_some() {
                    break;
                }
            }
        }
        if matched_repo.is_none() {
            for repo in repos {
                if repo != from_repo && host.contains(repo) {
                    matched_repo = Some(repo.clone());
                    break;
                }
            }
        }
    }

    let endpoint_repos: Vec<String> = endpoints
        .iter()
        .filter(|(_, ep)| {
            !ep.in_test && ep.method == client.method && paths_match(&ep.path_template, path)
        })
        .map(|(r, _)| r.clone())
        .filter(|r| r != from_repo)
        .collect();

    if matched_repo.is_none() && endpoint_repos.len() == 1 && !is_bound_url(location_value) {
        // Path-only match stays inferred; do not treat it as a verified target bind.
        return TargetHit {
            repo: Some(endpoint_repos[0].clone()),
            chart,
            image,
            verified: false,
        };
    }

    let verified = matched_repo.as_ref().is_some_and(|repo| {
        context != "source"
            && is_bound_url(location_value)
            && endpoints.iter().any(|(r, ep)| {
                r == repo
                    && !ep.in_test
                    && ep.method == client.method
                    && paths_match(&ep.path_template, path)
            })
    });
    TargetHit {
        repo: matched_repo.or_else(|| endpoint_repos.first().cloned()),
        chart,
        image,
        verified,
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let host = rest.split('/').next().unwrap_or(rest);
    let host = host.split(':').next().unwrap_or(host);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn app_repo_for_workload(
    w: &WorkloadRecord,
    repos: &[String],
    endpoints: &[(String, HttpEndpointRecord)],
    from_repo: &str,
) -> Option<String> {
    let chart_leaf = w
        .chart
        .rsplit('/')
        .next()
        .unwrap_or(&w.chart)
        .to_ascii_lowercase();
    for repo in repos {
        if repo == from_repo {
            continue;
        }
        let repo_l = repo.to_ascii_lowercase();
        let chart_hit = !chart_leaf.is_empty() && (chart_leaf == repo_l || w.chart.contains(repo));
        let image_hit = !w.image.is_empty() && w.image.to_ascii_lowercase().contains(&repo_l);
        let alias_hit = !w.repo_alias.is_empty() && w.repo_alias.eq_ignore_ascii_case(repo);
        let has_endpoint = endpoints.iter().any(|(r, ep)| r == repo && !ep.in_test);
        if has_endpoint && (chart_hit || image_hit || alias_hit) {
            return Some(repo.clone());
        }
    }
    None
}

fn host_matches_workload(host: &str, repo: &str, w: &WorkloadRecord) -> bool {
    let host = host.to_ascii_lowercase();
    let chart_leaf = w
        .chart
        .rsplit('/')
        .next()
        .unwrap_or(&w.chart)
        .to_ascii_lowercase();
    host.contains(&repo.to_ascii_lowercase())
        || (!chart_leaf.is_empty() && host.contains(&chart_leaf))
        || (!w.name.is_empty() && host.contains(&w.name.to_ascii_lowercase()))
        || (!w.repo_alias.is_empty() && host.contains(&w.repo_alias.to_ascii_lowercase()))
}

fn paths_match(endpoint: &str, client: &str) -> bool {
    normalize_path(endpoint) == normalize_path(client)
}

fn normalize_path(path: &str) -> String {
    path.split('/')
        .map(|seg| {
            if seg.starts_with('{') && seg.ends_with('}') {
                "{}"
            } else {
                seg
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn storage_findings(
    repos: &[String],
    clients: &[(String, HttpClientRecord)],
    storage: &[(String, StorageContractRecord)],
    contexts: &[String],
) -> Vec<StorageFindingRecord> {
    let mut out = Vec::new();
    for producer in repos {
        let produces_file = storage.iter().any(|(r, s)| {
            r == producer && !s.in_test && (s.kind == "file_url" || s.kind == "local_path")
        });
        if !produces_file {
            continue;
        }
        for consumer in repos {
            if consumer == producer {
                continue;
            }
            let consumes = clients.iter().any(|(r, c)| r == consumer && !c.in_test);
            if !consumes {
                continue;
            }
            for context in contexts {
                if shared_storage_contract(producer, consumer, context, storage) {
                    continue;
                }
                out.push(StorageFindingRecord {
                    producer_repo: producer.clone(),
                    consumer_repo: consumer.clone(),
                    kind: "incompatible_cross_container".into(),
                    detail: "producer file:// or local path is not visible to the consumer without a shared volume or S3 contract".into(),
                    context: context.clone(),
                });
            }
        }
    }
    out
}

fn shared_storage_contract(
    producer: &str,
    consumer: &str,
    context: &str,
    storage: &[(String, StorageContractRecord)],
) -> bool {
    let prod: Vec<_> = storage
        .iter()
        .filter(|(r, s)| r == producer && !s.in_test && context_ok(&s.context, context))
        .collect();
    let cons: Vec<_> = storage
        .iter()
        .filter(|(r, s)| r == consumer && !s.in_test && context_ok(&s.context, context))
        .collect();
    for (_, p) in &prod {
        for (_, c) in &cons {
            if p.kind == "volume"
                && c.kind == "volume"
                && p.structural_value == c.structural_value
                && p.structural_value.starts_with('/')
            {
                return true;
            }
            if p.kind == "s3"
                && c.kind == "s3"
                && p.name == c.name
                && p.structural_value == c.structural_value
                && p.structural_value != "unknown"
            {
                return true;
            }
        }
    }
    false
}

fn context_ok(fact_context: &str, context: &str) -> bool {
    fact_context.is_empty() || fact_context == "template" || fact_context == context
}

fn persist_runtime(
    store: &BinderStore,
    edges: &[RuntimeEdgeRecord],
    findings: &[StorageFindingRecord],
) -> Result<()> {
    let mut tx = Transaction::new();
    for v in store.list(&prefix_runtime())? {
        tx.delete_object(v.object_id.clone());
    }
    for v in store.list(&prefix_storage_finding())? {
        tx.delete_object(v.object_id.clone());
    }
    let provenance = Provenance {
        source: ProvenanceSource::Import("runtime-link".into()),
        source_ref: "runtime-link".into(),
        imported_at_ms: 0,
        ..Default::default()
    };
    for edge in edges {
        let id = runtime_edge_id(
            &edge.from_repo,
            &edge.evidence_path,
            edge.evidence_line,
            &edge.context,
            &edge.to_repo,
            &edge.path_template,
        );
        crate::indexer::put_json(&mut tx, id, edge, Some(provenance.clone()))?;
    }
    for finding in findings {
        let id = storage_finding_id(
            &finding.producer_repo,
            &finding.consumer_repo,
            &finding.context,
        );
        crate::indexer::put_json(&mut tx, id, finding, Some(provenance.clone()))?;
    }
    if !tx.is_empty() {
        store.commit_buffered(tx, ACTOR, "runtime link")?;
    }
    Ok(())
}
