//! Cross-repo runtime linking over extracted HTTP, config, infra, and storage facts.

use crate::error::Result;
use crate::ids::{
    prefix_cfgbind, prefix_http_cl, prefix_http_ep, prefix_location_helper, prefix_name_bind,
    prefix_path_helper, prefix_resource, prefix_runtime, prefix_storage, prefix_storage_finding,
    prefix_stub, prefix_workload, runtime_edge_id, storage_finding_id, ACTOR, PREFIX_ALL_REPOS,
};
use crate::indexer::decode_obj;
use crate::model::{
    ConfigBindingRecord, HttpClientRecord, HttpEndpointRecord, LocationHelperRecord,
    NameBindRecord, PathHelperRecord, RepoRecord, ResourceRecord, RuntimeEdgeRecord,
    StorageContractRecord, StorageFindingRecord, StubRecord, WorkloadRecord,
};
use bindb::{BinderStore, Provenance, ProvenanceSource, Transaction};
use std::collections::{BTreeSet, HashSet};

pub fn link_runtime(store: &BinderStore) -> Result<u64> {
    let repos = list_repos(store)?;
    let mut clients = Vec::new();
    let mut endpoints = Vec::new();
    let mut bindings = Vec::new();
    let mut workloads = Vec::new();
    let mut storage = Vec::new();
    let mut helpers = Vec::new();
    let mut loc_helpers = Vec::new();
    let mut binds = Vec::new();
    for repo in &repos {
        clients.extend(load_clients(store, repo)?);
        endpoints.extend(load_endpoints(store, repo)?);
        bindings.extend(load_bindings(store, repo)?);
        workloads.extend(load_workloads(store, repo)?);
        storage.extend(load_storage(store, repo)?);
        helpers.extend(load_helpers(store, repo)?);
        loc_helpers.extend(load_loc_helpers(store, repo)?);
        binds.extend(load_binds(store, repo)?);
    }

    let contexts = overlay_contexts(&bindings, &workloads);
    let mut edges = Vec::new();
    for (repo, client) in &clients {
        if client.in_test {
            continue;
        }
        let resolved = resolve_call(repo, client, &helpers, &loc_helpers, &binds, &bindings);
        for context in &contexts {
            for path in &resolved.paths {
                edges.push(link_one(
                    repo, client, path, context, &resolved, &bindings, &workloads, &endpoints,
                    &repos,
                ));
            }
        }
    }

    apply_provider_priority(&mut edges, &bindings, &workloads, &repos);
    let findings = storage_findings(&edges, &clients, &endpoints, &storage, &contexts);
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

fn load_resources(store: &BinderStore, repo: &str) -> Result<Vec<(String, ResourceRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_resource(repo))? {
        if let Ok(rec) = decode_obj::<ResourceRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_stubs(store: &BinderStore, repo: &str) -> Result<Vec<(String, StubRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_stub(repo))? {
        if let Ok(rec) = decode_obj::<StubRecord>(&v) {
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

fn load_loc_helpers(
    store: &BinderStore,
    repo: &str,
) -> Result<Vec<(String, LocationHelperRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_location_helper(repo))? {
        if let Ok(rec) = decode_obj::<LocationHelperRecord>(&v) {
            out.push((repo.to_string(), rec));
        }
    }
    Ok(out)
}

fn load_binds(store: &BinderStore, repo: &str) -> Result<Vec<(String, NameBindRecord)>> {
    let mut out = Vec::new();
    for v in store.list(&prefix_name_bind(repo))? {
        if let Ok(rec) = decode_obj::<NameBindRecord>(&v) {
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

struct ResolvedCall {
    paths: Vec<String>,
    location_key: String,
    path_helpers: Vec<(String, String, String, u32, String)>,
    ambiguous: bool,
}

fn resolve_call(
    repo: &str,
    client: &HttpClientRecord,
    helpers: &[(String, PathHelperRecord)],
    loc_helpers: &[(String, LocationHelperRecord)],
    binds: &[(String, NameBindRecord)],
    bindings: &[(String, ConfigBindingRecord)],
) -> ResolvedCall {
    let caller = short_name(&client.caller);
    let class = class_of(&client.caller);
    let names = expand_names(
        repo,
        &caller,
        class.as_deref(),
        &client.file_path,
        client,
        binds,
    );
    let mut location_keys = Vec::new();
    let mut helper_hits: Vec<&PathHelperRecord> = Vec::new();

    if client.path_template.starts_with('/') {
        // Direct path on the call. Still resolve a location key from identifiers.
    }

    for name in &names {
        if looks_location_key(name) && repo_has_key(repo, name, bindings) {
            location_keys.push(name.clone());
        }
        for (r, h) in loc_helpers {
            if r == repo && !h.in_test && h.function == *name {
                location_keys.push(h.key.clone());
            }
        }
        for (r, h) in helpers {
            if r == repo && !h.in_test && helper_matches(&h.function, name) {
                helper_hits.push(h);
            }
        }
    }

    location_keys.sort();
    location_keys.dedup();
    helper_hits.sort_by(|a, b| a.function.cmp(&b.function).then(a.line.cmp(&b.line)));
    helper_hits.dedup_by(|a, b| a.function == b.function && a.path_template == b.path_template);

    let mut paths = Vec::new();
    if client.path_template.starts_with('/') {
        paths.push(client.path_template.clone());
    } else if !helper_hits.is_empty() {
        for helper in &helper_hits {
            if !paths.iter().any(|p| p == &helper.path_template) {
                paths.push(helper.path_template.clone());
            }
        }
    } else {
        paths.push(client.path_template.clone());
    }

    let path_helpers = helper_hits
        .iter()
        .map(|h| {
            (
                h.path_template.clone(),
                h.function.clone(),
                h.file_path.clone(),
                h.line,
                h.sha.clone(),
            )
        })
        .collect();
    ResolvedCall {
        paths,
        location_key: if location_keys.len() == 1 {
            location_keys[0].clone()
        } else {
            String::new()
        },
        path_helpers,
        ambiguous: location_keys.len() > 1,
    }
}

fn expand_names(
    repo: &str,
    caller: &str,
    class: Option<&str>,
    client_file: &str,
    client: &HttpClientRecord,
    binds: &[(String, NameBindRecord)],
) -> Vec<String> {
    let mut names = url_idents(&client.url_expr);
    let mut i = 0;
    while i < names.len() && names.len() < 32 {
        let ident = names[i].clone();
        i += 1;
        for callee in callees_for(repo, caller, class, client_file, &ident, binds) {
            if !names.iter().any(|n| n == &callee) {
                names.push(callee);
            }
        }
    }
    names
}

fn class_of(caller: &str) -> Option<String> {
    let parts: Vec<&str> = caller.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    let class = parts[parts.len() - 2];
    if class.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        Some(class.to_string())
    } else {
        None
    }
}

fn bind_name_matches(bind_name: &str, ident: &str) -> bool {
    bind_name == ident || bind_name.rsplit('.').next() == Some(ident)
}

fn callees_for(
    repo: &str,
    caller: &str,
    class: Option<&str>,
    client_file: &str,
    ident: &str,
    binds: &[(String, NameBindRecord)],
) -> Vec<String> {
    let mut out = Vec::new();
    for (r, b) in binds {
        if r != repo || b.in_test || !bind_name_matches(&b.name, ident) {
            continue;
        }
        let same_fn = caller.is_empty() || b.function == caller;
        let init_same_file = b.function == "__init__" && b.file_path == client_file;
        let ctor = class.is_some_and(|c| b.function == c);
        if same_fn || init_same_file || ctor {
            out.push(b.callee.clone());
        }
    }
    out.sort();
    out.dedup();
    out
}

fn helper_matches(function: &str, name: &str) -> bool {
    function == name || function == format!("{name}_path")
}

fn repo_has_key(repo: &str, key: &str, bindings: &[(String, ConfigBindingRecord)]) -> bool {
    bindings.iter().any(|(r, b)| {
        r == repo && b.key == key && (b.kind == "process_env" || b.kind == "settings")
    })
}

fn url_idents(expr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = expr;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('}') {
            let ident = rest[..end].trim();
            if !ident.is_empty()
                && ident
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            {
                let leaf = ident.rsplit('.').next().unwrap_or(ident);
                out.push(leaf.to_string());
            }
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    out
}

fn short_name(qual: &str) -> String {
    qual.rsplit('.').next().unwrap_or(qual).to_string()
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
    resolved: &ResolvedCall,
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
    endpoints: &[(String, HttpEndpointRecord)],
    repos: &[String],
) -> RuntimeEdgeRecord {
    let bound = bound_location(
        repo,
        context,
        &resolved.location_key,
        bindings,
        workloads,
        repos,
    );
    let location_value = if !bound.value.is_empty() {
        bound.value.clone()
    } else if client.url_expr.contains("://") {
        host_port_url(&client.url_expr)
    } else {
        "unknown".into()
    };
    let target = resolve_target(
        repo,
        context,
        &location_value,
        path,
        client,
        bindings,
        workloads,
        endpoints,
        repos,
    );
    let confidence = if client.in_test || resolved.ambiguous {
        "unresolved"
    } else if target.verified && !resolved.location_key.is_empty() && bound.complete {
        "verified_static"
    } else if target.repo.is_some() || path.starts_with('/') {
        "inferred_candidate"
    } else {
        "unresolved"
    };
    let helper = helper_for_path(resolved, path);
    RuntimeEdgeRecord {
        from_repo: repo.to_string(),
        to_repo: target.repo.clone().unwrap_or_default(),
        method: client.method.clone(),
        path_template: path.to_string(),
        location_key: resolved.location_key.clone(),
        location_value,
        confidence: confidence.into(),
        context: context.to_string(),
        alias_chart: target.chart,
        alias_image: target.image,
        evidence_path: client.file_path.clone(),
        evidence_line: client.line,
        evidence_col: client.col,
        evidence_sha: client.sha.clone(),
        config_repo: bound.repo,
        config_path: bound.path,
        config_line: bound.line,
        config_sha: bound.sha,
        helper_function: helper.0,
        helper_path: helper.1,
        helper_line: helper.2,
        helper_sha: helper.3,
        target_repo: target.repo.unwrap_or_default(),
        target_path: target.path,
        target_line: target.line,
        target_sha: target.sha,
    }
}

struct BoundLoc {
    value: String,
    complete: bool,
    repo: String,
    path: String,
    line: u32,
    sha: String,
}

fn bound_location(
    repo: &str,
    context: &str,
    location_key: &str,
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
    repos: &[String],
) -> BoundLoc {
    let empty = BoundLoc {
        value: "unknown".into(),
        complete: false,
        repo: String::new(),
        path: String::new(),
        line: 0,
        sha: String::new(),
    };
    if context == "source" || location_key.is_empty() {
        return empty;
    }
    let charts = caller_charts(repo, workloads, repos);
    if charts.is_empty() {
        return empty;
    }
    let mut env_hit: Option<&(String, ConfigBindingRecord)> = None;
    for item in bindings {
        let (_, b) = item;
        if b.kind != "helm_env" || b.key != location_key {
            continue;
        }
        if charts.iter().any(|c| c == &b.chart) {
            env_hit = Some(item);
            break;
        }
    }
    let Some((env_repo, env)) = env_hit else {
        return empty;
    };
    let mut values: Vec<&(String, ConfigBindingRecord)> = Vec::new();
    for item in bindings {
        let (_, b) = item;
        if b.context != context || b.chart != env.chart {
            continue;
        }
        let prop = if env.propagates_to.is_empty() {
            helm_key_matches(&b.key, location_key)
        } else {
            b.key == env.propagates_to || helm_key_matches(&b.key, &env.propagates_to)
        };
        if prop && is_bound_url(&b.structural_value) {
            values.push(item);
        }
    }
    if values.len() != 1 {
        return BoundLoc {
            repo: env_repo.clone(),
            path: env.file_path.clone(),
            line: env.line,
            sha: env.sha.clone(),
            ..empty
        };
    }
    let (vr, vb) = values[0];
    BoundLoc {
        value: vb.structural_value.clone(),
        complete: true,
        repo: vr.clone(),
        path: vb.file_path.clone(),
        line: vb.line,
        sha: vb.sha.clone(),
    }
}

fn caller_charts(
    repo: &str,
    workloads: &[(String, WorkloadRecord)],
    repos: &[String],
) -> Vec<String> {
    let mut charts = HashSet::new();
    for (_, w) in workloads {
        if workload_maps_to_repo(w, repo, repos) {
            charts.insert(w.chart.clone());
        }
    }
    let mut out: Vec<_> = charts.into_iter().collect();
    out.sort();
    out
}

fn workload_maps_to_repo(w: &WorkloadRecord, repo: &str, repos: &[String]) -> bool {
    workload_maps_to_repo_with(w, repo, repos, &[])
}

fn workload_maps_to_repo_with(
    w: &WorkloadRecord,
    repo: &str,
    repos: &[String],
    endpoints: &[(String, HttpEndpointRecord)],
) -> bool {
    if !repos.iter().any(|r| r == repo) {
        return false;
    }
    let leaf = chart_leaf(&w.chart);
    if leaf.eq_ignore_ascii_case(repo)
        || w.repo_alias.eq_ignore_ascii_case(repo)
        || image_leaf(&w.image).is_some_and(|i| i.eq_ignore_ascii_case(repo))
    {
        return true;
    }
    if w.module.is_empty() {
        return false;
    }
    endpoints.iter().any(|(r, ep)| {
        r == repo
            && ep
                .file_path
                .replace('\\', "/")
                .split('/')
                .next()
                .is_some_and(|pkg| pkg == w.module)
    })
}

fn chart_leaf(chart: &str) -> String {
    chart
        .rsplit('/')
        .next()
        .unwrap_or(chart)
        .to_ascii_lowercase()
}

fn image_leaf(image: &str) -> Option<String> {
    if image.is_empty() {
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

fn helm_key_matches(helm_key: &str, env_key: &str) -> bool {
    normalize_key(helm_key) == normalize_key(env_key)
}

fn normalize_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_bound_url(value: &str) -> bool {
    value.contains("://") || value.contains(".svc.")
}

fn host_port_url(expr: &str) -> String {
    if let Some(idx) = expr.find("://") {
        let rest = &expr[idx..];
        let end = rest.find('/').unwrap_or(rest.len());
        format!("{}{}", &expr[..idx], &rest[..end])
    } else {
        "unknown".into()
    }
}

struct TargetHit {
    repo: Option<String>,
    chart: String,
    image: String,
    verified: bool,
    path: String,
    line: u32,
    sha: String,
}

#[allow(clippy::too_many_arguments)]
fn helper_for_path(resolved: &ResolvedCall, path: &str) -> (String, String, u32, String) {
    resolved
        .path_helpers
        .iter()
        .find(|(p, _, _, _, _)| p == path)
        .map(|(_, function, file, line, sha)| (function.clone(), file.clone(), *line, sha.clone()))
        .unwrap_or_else(|| (String::new(), String::new(), 0, String::new()))
}

#[allow(clippy::too_many_arguments)]
fn resolve_target(
    from_repo: &str,
    context: &str,
    location_value: &str,
    path: &str,
    client: &HttpClientRecord,
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
    endpoints: &[(String, HttpEndpointRecord)],
    repos: &[String],
) -> TargetHit {
    let host = host_of(location_value);
    let port = port_of(location_value);
    let mut matched_repo = None;
    let mut chart = String::new();
    let mut image = String::new();
    let mut port_ok = port.is_none();
    if let Some(host) = host.as_deref() {
        for (_, w) in workloads {
            if w.kind != "Service" || !host_matches_workload(host, w, context) {
                continue;
            }
            let want_port = port.clone().or_else(|| default_port(location_value));
            if let Some(ref p) = want_port {
                let have_ports = resolved_service_ports(w, context, bindings);
                if have_ports.iter().any(|have| have == p) {
                    port_ok = true;
                } else {
                    continue;
                }
            } else {
                continue;
            }
            chart = w.chart.clone();
            image = w.image.clone();
            matched_repo = app_repo_for_workload(w, repos, endpoints, from_repo, workloads);
            if matched_repo.is_some() {
                break;
            }
        }
    }

    let endpoint_hits: Vec<&(String, HttpEndpointRecord)> = endpoints
        .iter()
        .filter(|(r, ep)| {
            r != from_repo
                && !ep.in_test
                && ep.method == client.method
                && paths_match(&ep.path_template, path)
        })
        .collect();

    if matched_repo.is_none() && endpoint_hits.len() == 1 && !is_bound_url(location_value) {
        let (r, ep) = endpoint_hits[0];
        return TargetHit {
            repo: Some(r.clone()),
            chart,
            image,
            verified: false,
            path: ep.file_path.clone(),
            line: ep.line,
            sha: ep.sha.clone(),
        };
    }

    let endpoint = matched_repo.as_ref().and_then(|repo| {
        endpoints.iter().find(|(r, ep)| {
            r == repo
                && !ep.in_test
                && ep.method == client.method
                && paths_match(&ep.path_template, path)
        })
    });
    let verified = matched_repo.is_some()
        && context != "source"
        && is_bound_url(location_value)
        && port_ok
        && endpoint.is_some();
    TargetHit {
        repo: matched_repo.or_else(|| endpoint_hits.first().map(|(r, _)| r.clone())),
        chart,
        image,
        verified,
        path: endpoint
            .map(|(_, ep)| ep.file_path.clone())
            .unwrap_or_default(),
        line: endpoint.map(|(_, ep)| ep.line).unwrap_or(0),
        sha: endpoint.map(|(_, ep)| ep.sha.clone()).unwrap_or_default(),
    }
}

fn resolved_service_ports(
    w: &WorkloadRecord,
    context: &str,
    bindings: &[(String, ConfigBindingRecord)],
) -> Vec<String> {
    let mut out = Vec::new();
    for port in &w.ports {
        if port.chars().all(|c| c.is_ascii_digit()) {
            if !out.iter().any(|p| p == port) {
                out.push(port.clone());
            }
            continue;
        }
        if let Some(key) = helm_values_key(port) {
            if let Some(value) = helm_overlay_value(&w.chart, &key, context, bindings) {
                if value.chars().all(|c| c.is_ascii_digit()) && !out.iter().any(|p| p == &value) {
                    out.push(value);
                }
            }
        }
    }
    out
}

fn helm_values_key(expr: &str) -> Option<String> {
    let start = expr.find(".Values.")?;
    let key: String = expr[start + 8..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_')
        .collect();
    if key.is_empty() {
        None
    } else {
        Some(key)
    }
}

fn helm_overlay_value(
    chart: &str,
    key: &str,
    context: &str,
    bindings: &[(String, ConfigBindingRecord)],
) -> Option<String> {
    let mut fallback = None;
    for (_, b) in bindings {
        if b.kind != "helm_value" || b.chart != chart || b.key != key {
            continue;
        }
        if b.context == context {
            return Some(b.structural_value.clone());
        }
        if b.context == "default" {
            fallback = Some(b.structural_value.clone());
        }
    }
    fallback
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let hostport = rest.split('/').next().unwrap_or(rest);
    let host = hostport.split(':').next().unwrap_or(hostport);
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn port_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let hostport = rest.split('/').next().unwrap_or(rest);
    hostport
        .rsplit_once(':')
        .map(|(_, p)| p.to_string())
        .filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn app_repo_for_workload(
    w: &WorkloadRecord,
    repos: &[String],
    endpoints: &[(String, HttpEndpointRecord)],
    from_repo: &str,
    workloads: &[(String, WorkloadRecord)],
) -> Option<String> {
    for repo in repos {
        if repo == from_repo {
            continue;
        }
        let has_endpoint = endpoints.iter().any(|(r, ep)| r == repo && !ep.in_test);
        if !has_endpoint {
            continue;
        }
        if workload_maps_to_repo_with(w, repo, repos, endpoints) {
            return Some(repo.clone());
        }
        if workloads.iter().any(|(_, other)| {
            other.chart == w.chart && workload_maps_to_repo_with(other, repo, repos, endpoints)
        }) {
            return Some(repo.clone());
        }
    }
    None
}

fn host_matches_workload(host: &str, w: &WorkloadRecord, context: &str) -> bool {
    let host = host.to_ascii_lowercase();
    dns_name_matches(&host, &w.name, context)
        || dns_name_matches(&host, &chart_leaf(&w.chart), context)
        || (!w.repo_alias.is_empty() && dns_name_matches(&host, &w.repo_alias, context))
}

fn dns_name_matches(host: &str, name: &str, context: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.is_empty() {
        return false;
    }
    if host == name || host == format!("{name}-service") {
        return true;
    }
    if context.is_empty() || context == "source" || context == "template" {
        return false;
    }
    let rest_ok = |rest: &str| {
        rest == format!("{context}.svc") || rest == format!("{context}.svc.cluster.local")
    };
    host.strip_prefix(&format!("{name}.")).is_some_and(rest_ok)
        || host
            .strip_prefix(&format!("{name}-service."))
            .is_some_and(rest_ok)
}

fn default_port(url: &str) -> Option<String> {
    if url.starts_with("https://") {
        Some("443".into())
    } else if url.starts_with("http://") {
        Some("80".into())
    } else {
        None
    }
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
    edges: &[RuntimeEdgeRecord],
    clients: &[(String, HttpClientRecord)],
    endpoints: &[(String, HttpEndpointRecord)],
    storage: &[(String, StorageContractRecord)],
    contexts: &[String],
) -> Vec<StorageFindingRecord> {
    let mut out = Vec::new();
    for edge in edges {
        if edge.to_repo.is_empty() || edge.from_repo == edge.to_repo {
            continue;
        }
        if edge.confidence == "unresolved" {
            continue;
        }
        let producer = &edge.to_repo;
        let consumer = &edge.from_repo;
        let endpoint = endpoints.iter().find_map(|(r, ep)| {
            if r == producer
                && !ep.in_test
                && ep.method == edge.method
                && paths_match(&ep.path_template, &edge.path_template)
            {
                Some(ep)
            } else {
                None
            }
        });
        let Some(endpoint) = endpoint else {
            continue;
        };
        let handler = short_name(&endpoint.handler);
        let mut assets: Vec<&(String, StorageContractRecord)> = storage
            .iter()
            .filter(|(r, s)| {
                r == producer
                    && !s.in_test
                    && s.kind == "file_url"
                    && s.role == "producer"
                    && s.file_path == endpoint.file_path
                    && handler == s.name
            })
            .collect();
        let forwarder = storage.iter().find(|(r, s)| {
            r == producer
                && !s.in_test
                && s.role == "forwarder"
                && s.name == handler
                && s.file_path == endpoint.file_path
        });
        if assets.is_empty() {
            if let Some((_, fwd)) = forwarder {
                assets.extend(reachable_as_uri(producer, &handler, storage));
                if assets.is_empty() {
                    for (cr, client) in clients {
                        if cr != producer || client.in_test || short_name(&client.caller) != handler
                        {
                            continue;
                        }
                        for next in edges {
                            if next.from_repo == *producer
                                && next.evidence_path == client.file_path
                                && next.evidence_line == client.line
                                && next.context == edge.context
                                && !next.to_repo.is_empty()
                                && next.to_repo != *producer
                            {
                                let down_handler = endpoints.iter().find_map(|(r, ep)| {
                                    if r == &next.to_repo
                                        && !ep.in_test
                                        && ep.method == next.method
                                        && paths_match(&ep.path_template, &next.path_template)
                                    {
                                        Some(short_name(&ep.handler))
                                    } else {
                                        None
                                    }
                                });
                                if let Some(down_handler) = down_handler {
                                    assets.extend(reachable_as_uri(
                                        &next.to_repo,
                                        &down_handler,
                                        storage,
                                    ));
                                }
                            }
                        }
                    }
                }
                let _ = fwd;
            }
        }
        if assets.is_empty() {
            continue;
        }
        let consumer_client = clients.iter().find(|(r, c)| {
            r == consumer
                && !c.in_test
                && c.file_path == edge.evidence_path
                && c.line == edge.evidence_line
        });
        for asset in assets {
            let (asset_repo, s) = asset;
            for context in contexts {
                if context != &edge.context && edge.context != "source" {
                    continue;
                }
                if shared_storage_covers(asset_repo, consumer, context, s, storage) {
                    continue;
                }
                out.push(StorageFindingRecord {
                    producer_repo: asset_repo.clone(),
                    consumer_repo: consumer.clone(),
                    kind: "incompatible_cross_container".into(),
                    detail: "producer file:// or local path is not visible to the consumer without a shared volume or S3 contract covering that asset".into(),
                    context: context.clone(),
                    confidence: if edge.confidence == "verified_static" {
                        "verified_static".into()
                    } else {
                        "inferred_candidate".into()
                    },
                    producer_path: s.file_path.clone(),
                    producer_line: s.line,
                    producer_sha: s.sha.clone(),
                    consumer_path: consumer_client
                        .map(|(_, c)| c.file_path.clone())
                        .unwrap_or_else(|| edge.evidence_path.clone()),
                    consumer_line: consumer_client.map(|(_, c)| c.line).unwrap_or(edge.evidence_line),
                    consumer_sha: consumer_client
                        .map(|(_, c)| c.sha.clone())
                        .unwrap_or_else(|| edge.evidence_sha.clone()),
                    asset: s.structural_value.clone(),
                    forwarder_repo: producer.clone(),
                    forwarder_path: forwarder
                        .map(|(_, f)| f.file_path.clone())
                        .unwrap_or_else(|| endpoint.file_path.clone()),
                    forwarder_line: forwarder.map(|(_, f)| f.line).unwrap_or(endpoint.line),
                    forwarder_sha: forwarder
                        .map(|(_, f)| f.sha.clone())
                        .unwrap_or_else(|| endpoint.sha.clone()),
                });
            }
        }
    }
    out.sort_by(|a, b| {
        (
            &a.producer_repo,
            &a.consumer_repo,
            &a.context,
            &a.producer_path,
            a.producer_line,
        )
            .cmp(&(
                &b.producer_repo,
                &b.consumer_repo,
                &b.context,
                &b.producer_path,
                b.producer_line,
            ))
    });
    out.dedup_by(|a, b| {
        a.producer_repo == b.producer_repo
            && a.consumer_repo == b.consumer_repo
            && a.context == b.context
            && a.producer_path == b.producer_path
            && a.producer_line == b.producer_line
    });
    out
}

fn reachable_as_uri<'a>(
    repo: &str,
    start: &str,
    storage: &'a [(String, StorageContractRecord)],
) -> Vec<&'a (String, StorageContractRecord)> {
    let mut seen = HashSet::new();
    let mut queue = vec![start.to_string()];
    let forwarded_field = storage.iter().find_map(|(r, s)| {
        if r == repo && !s.in_test && s.role == "forwarder" && s.name == start {
            Some(s.structural_value.clone())
        } else {
            None
        }
    });
    if let Some(field) = forwarded_field {
        for (r, s) in storage {
            if r == repo && !s.in_test && s.role == "assigns" && s.structural_value == field {
                queue.push(s.name.clone());
            }
        }
    }
    let mut i = 0;
    while i < queue.len() && queue.len() < 64 {
        let current = queue[i].clone();
        i += 1;
        if !seen.insert(current.clone()) {
            continue;
        }
        for (r, s) in storage {
            if r == repo && !s.in_test && s.role == "calls" && s.name == current {
                queue.push(s.structural_value.clone());
            }
        }
    }
    storage
        .iter()
        .filter(|(r, s)| {
            r == repo
                && !s.in_test
                && s.kind == "file_url"
                && s.role == "producer"
                && s.structural_value == "file://"
                && seen.contains(&s.name)
        })
        .collect()
}

fn shared_storage_covers(
    producer: &str,
    consumer: &str,
    context: &str,
    asset: &StorageContractRecord,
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
                && asset_under_mount(asset, &p.structural_value)
            {
                return true;
            }
            if p.kind == "s3"
                && c.kind == "s3"
                && p.name == c.name
                && p.structural_value == c.structural_value
                && p.structural_value != "unknown"
                && asset_in_s3(asset, &p.structural_value)
            {
                return true;
            }
        }
    }
    false
}

fn asset_under_mount(asset: &StorageContractRecord, mount: &str) -> bool {
    let value = asset.structural_value.trim_start_matches("file://");
    value.starts_with(mount)
}

fn asset_in_s3(asset: &StorageContractRecord, bucket_or_prefix: &str) -> bool {
    asset.kind == "s3"
        && (asset.structural_value.contains(bucket_or_prefix) || asset.name == bucket_or_prefix)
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
            &finding.producer_path,
            finding.producer_line,
        );
        crate::indexer::put_json(&mut tx, id, finding, Some(provenance.clone()))?;
    }
    if !tx.is_empty() {
        store.commit_buffered(tx, ACTOR, "runtime link")?;
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RepoFreshness {
    pub repo: String,
    pub indexed_sha: Option<String>,
    pub checkout_sha: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RuntimeIndexStatus {
    pub missing_required_repos: Vec<String>,
    pub freshness: Vec<RepoFreshness>,
}

/// Report missing required repos and checkout freshness without opening source files
/// beyond Git HEAD of recorded repo roots.
pub fn runtime_index_status(
    store: &BinderStore,
    required: &[String],
) -> Result<RuntimeIndexStatus> {
    let indexed = list_repos(store)?;
    let mut missing_required_repos: Vec<String> = required
        .iter()
        .filter(|r| !indexed.iter().any(|n| n == *r))
        .cloned()
        .collect();
    missing_required_repos.sort();
    let mut freshness = Vec::new();
    for repo in &indexed {
        let rec = store
            .get(&crate::ids::repo_id(repo))?
            .and_then(|v| decode_obj::<RepoRecord>(&v).ok());
        let indexed_sha = store
            .get(&crate::ids::sync_id(repo))?
            .and_then(|v| decode_obj::<crate::model::SyncBookmark>(&v).ok())
            .map(|b| b.sha);
        let checkout_sha = rec.as_ref().and_then(|r| {
            crate::git_sync::head(std::path::Path::new(&r.root))
                .ok()
                .map(|h| h.sha)
        });
        let status = match (&indexed_sha, &checkout_sha) {
            (Some(i), Some(c)) if i == c => "fresh",
            (Some(_), Some(_)) => "stale",
            _ => "freshness_unknown",
        };
        freshness.push(RepoFreshness {
            repo: repo.clone(),
            indexed_sha,
            checkout_sha,
            status: status.into(),
        });
    }
    Ok(RuntimeIndexStatus {
        missing_required_repos,
        freshness,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RuntimeServiceNode {
    pub repo: String,
    pub workload: String,
    pub kind: String,
    pub ports: Vec<String>,
    pub file_path: String,
    pub sha: String,
    pub container: String,
    pub line: u32,
    pub repo_alias: String,
    pub context: String,
    pub resources: Vec<ResourceRecord>,
    pub config: Vec<ConfigBindingRecord>,
    pub storage: Vec<StorageContractRecord>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProviderSelection {
    pub repo: String,
    pub function: String,
    pub context: String,
    pub priority: Vec<String>,
    pub selected: String,
    pub file_path: String,
    pub line: u32,
    pub sha: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UnresolvedClient {
    pub repo: String,
    pub file_path: String,
    pub method: String,
    pub path_template: String,
    pub line: u32,
    pub col: u32,
    pub context: String,
    pub sha: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DisconnectedStub {
    pub repo: String,
    pub file_path: String,
    pub function: String,
    pub reason: String,
    pub line: u32,
    pub sha: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RuntimeQuery {
    pub services: Vec<RuntimeServiceNode>,
    pub edges: Vec<RuntimeEdgeRecord>,
    pub unresolved_clients: Vec<UnresolvedClient>,
    pub incompatible_contracts: Vec<StorageFindingRecord>,
    pub disconnected_stubs: Vec<DisconnectedStub>,
    pub provider_selection: Vec<ProviderSelection>,
    pub configuration_contexts: Vec<String>,
    pub indexed_shas: Vec<RepoFreshness>,
    pub freshness: Vec<RepoFreshness>,
    pub missing_required_repos: Vec<String>,
    pub primary_source: &'static str,
    pub source_files_opened: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RuntimeEvidence {
    pub peer_repos: Vec<String>,
    pub evidence_paths: Vec<String>,
    pub confidence: Vec<String>,
    pub edges: Vec<RuntimeEdgeRecord>,
    pub findings: Vec<StorageFindingRecord>,
    pub bindings: Vec<ConfigBindingRecord>,
    pub storage: Vec<StorageContractRecord>,
    pub stubs: Vec<DisconnectedStub>,
}

/// Query the persisted runtime graph. Does not open application source files.
pub fn query_runtime(store: &BinderStore, required: &[String]) -> Result<RuntimeQuery> {
    let status = runtime_index_status(store, required)?;
    let repos = list_repos(store)?;
    let mut services = Vec::new();
    let mut clients = Vec::new();
    let mut contexts = BTreeSet::new();
    let mut stubs = Vec::new();
    let mut provider_rows: Vec<(String, ConfigBindingRecord)> = Vec::new();
    let mut all_bindings: Vec<(String, ConfigBindingRecord)> = Vec::new();
    let mut all_workloads: Vec<(String, WorkloadRecord)> = Vec::new();
    for repo in &repos {
        let resources = load_resources(store, repo)?;
        let bindings = load_bindings(store, repo)?;
        all_bindings.extend(bindings.iter().map(|(_, b)| (repo.clone(), b.clone())));
        provider_rows.extend(
            bindings
                .iter()
                .filter(|(_, b)| b.kind == "provider_priority")
                .map(|(_, b)| (repo.clone(), b.clone())),
        );
        let storage = load_storage(store, repo)?;
        let workloads = load_workloads(store, repo)?;
        all_workloads.extend(workloads.iter().cloned());
        for (_, workload) in &workloads {
            for context in service_contexts(workload, &bindings, &resources, &storage) {
                contexts.insert(context.clone());
                let node_resources: Vec<ResourceRecord> = resources
                    .iter()
                    .filter(|(_, r)| resource_joins(workload, r, &context))
                    .map(|(_, r)| r.clone())
                    .collect();
                let node_config: Vec<ConfigBindingRecord> = bindings
                    .iter()
                    .filter(|(_, b)| config_joins(workload, b, &context))
                    .map(|(_, b)| b.clone())
                    .collect();
                let node_storage: Vec<StorageContractRecord> = storage
                    .iter()
                    .filter(|(_, s)| storage_joins(workload, s, &context))
                    .map(|(_, s)| s.clone())
                    .collect();
                services.push(RuntimeServiceNode {
                    repo: repo.clone(),
                    workload: workload.name.clone(),
                    kind: workload.kind.clone(),
                    ports: workload.ports.clone(),
                    file_path: workload.file_path.clone(),
                    sha: workload.sha.clone(),
                    container: workload.container.clone(),
                    line: workload.line,
                    repo_alias: workload.repo_alias.clone(),
                    context,
                    resources: node_resources,
                    config: node_config,
                    storage: node_storage,
                });
            }
        }
        clients.extend(load_clients(store, repo)?);
        for (_, stub) in load_stubs(store, repo)? {
            if stub.in_test {
                continue;
            }
            stubs.push(DisconnectedStub {
                repo: repo.clone(),
                file_path: stub.file_path,
                function: stub.function,
                reason: stub.reason,
                line: stub.line,
                sha: stub.sha,
            });
        }
        for (_, binding) in &bindings {
            if !binding.context.is_empty() {
                contexts.insert(binding.context.clone());
            }
        }
    }
    let mut edges = Vec::new();
    for v in store.list(&prefix_runtime())? {
        if let Ok(rec) = decode_obj::<RuntimeEdgeRecord>(&v) {
            if !rec.context.is_empty() {
                contexts.insert(rec.context.clone());
            }
            edges.push(rec);
        }
    }
    let mut findings = Vec::new();
    for v in store.list(&prefix_storage_finding())? {
        if let Ok(rec) = decode_obj::<StorageFindingRecord>(&v) {
            findings.push(rec);
        }
    }
    let verified: HashSet<(String, String, u32, u32, String, String)> = edges
        .iter()
        .filter(|e| e.confidence == "verified_static")
        .map(|e| {
            (
                e.from_repo.clone(),
                e.evidence_path.clone(),
                e.evidence_line,
                e.evidence_col,
                e.method.clone(),
                e.context.clone(),
            )
        })
        .collect();
    let mut unresolved_clients = Vec::new();
    for (repo, client) in clients {
        if client.in_test {
            continue;
        }
        let relevant = caller_contexts(store, &repo)?;
        let mut client_contexts: BTreeSet<String> = edges
            .iter()
            .filter(|e| {
                e.from_repo == repo
                    && e.evidence_path == client.file_path
                    && e.evidence_line == client.line
                    && e.evidence_col == client.col
                    && e.method == client.method
                    && (relevant.contains(&e.context) || e.context == "source")
            })
            .map(|e| e.context.clone())
            .collect();
        if client_contexts.is_empty() {
            client_contexts.insert("source".into());
        }
        for context in client_contexts {
            if !verified.contains(&(
                repo.clone(),
                client.file_path.clone(),
                client.line,
                client.col,
                client.method.clone(),
                context.clone(),
            )) {
                unresolved_clients.push(UnresolvedClient {
                    repo: repo.clone(),
                    file_path: client.file_path.clone(),
                    method: client.method.clone(),
                    path_template: client.path_template.clone(),
                    line: client.line,
                    col: client.col,
                    context,
                    sha: client.sha.clone(),
                });
            }
        }
    }
    Ok(RuntimeQuery {
        services,
        edges,
        unresolved_clients,
        incompatible_contracts: findings,
        disconnected_stubs: stubs,
        provider_selection: provider_selection_rows(
            &provider_rows,
            &all_bindings,
            &all_workloads,
            &repos,
            &contexts,
        ),
        configuration_contexts: contexts.into_iter().collect(),
        indexed_shas: status.freshness.clone(),
        freshness: status.freshness,
        missing_required_repos: status.missing_required_repos,
        primary_source: "bindb",
        source_files_opened: 0,
    })
}

fn provider_selection_rows(
    rows: &[(String, ConfigBindingRecord)],
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
    repos: &[String],
    contexts: &BTreeSet<String>,
) -> Vec<ProviderSelection> {
    type PriorityItem = (u32, String, u32, String);
    type PriorityGroup = (String, String, String, Vec<PriorityItem>);
    let mut grouped: Vec<PriorityGroup> = Vec::new();
    for (repo, row) in rows {
        let function = row
            .structural_value
            .split(':')
            .next()
            .unwrap_or("")
            .to_string();
        if let Some(existing) = grouped
            .iter_mut()
            .find(|(r, f, p, _)| r == repo && f == &function && p == &row.file_path)
        {
            existing.3.push((
                row.structural_value
                    .rsplit(':')
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0),
                row.key.clone(),
                row.line,
                row.sha.clone(),
            ));
        } else {
            grouped.push((
                repo.clone(),
                function,
                row.file_path.clone(),
                vec![(
                    row.structural_value
                        .rsplit(':')
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                    row.key.clone(),
                    row.line,
                    row.sha.clone(),
                )],
            ));
        }
    }
    let mut out = Vec::new();
    for (repo, function, file_path, mut items) in grouped {
        items.sort_by_key(|i| i.0);
        let priority: Vec<String> = items.iter().map(|i| i.1.clone()).collect();
        let line = items.first().map(|i| i.2).unwrap_or(0);
        let sha = items.first().map(|i| i.3.clone()).unwrap_or_default();
        let charts = caller_charts(&repo, workloads, repos);
        for context in contexts {
            let selected = priority
                .iter()
                .find(|key| key_bound_in_context(key, context, &charts, bindings))
                .cloned()
                .unwrap_or_else(|| "demo".into());
            out.push(ProviderSelection {
                repo: repo.clone(),
                function: function.clone(),
                context: context.clone(),
                priority: priority.clone(),
                selected,
                file_path: file_path.clone(),
                line,
                sha: sha.clone(),
            });
        }
    }
    out
}

fn apply_provider_priority(
    edges: &mut [RuntimeEdgeRecord],
    bindings: &[(String, ConfigBindingRecord)],
    workloads: &[(String, WorkloadRecord)],
    repos: &[String],
) {
    let mut priorities: Vec<(String, Vec<String>)> = Vec::new();
    for (repo, binding) in bindings {
        if binding.kind != "provider_priority" {
            continue;
        }
        if let Some((_, keys)) = priorities.iter_mut().find(|(r, _)| r == repo) {
            if !keys.iter().any(|k| k == &binding.key) {
                keys.push(binding.key.clone());
            }
        } else {
            priorities.push((repo.clone(), vec![binding.key.clone()]));
        }
    }
    for (repo, keys) in &mut priorities {
        let mut ordered: Vec<(u32, String)> = bindings
            .iter()
            .filter(|(r, b)| r == repo && b.kind == "provider_priority")
            .map(|(_, b)| {
                (
                    b.structural_value
                        .rsplit(':')
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                    b.key.clone(),
                )
            })
            .collect();
        ordered.sort_by_key(|i| i.0);
        *keys = ordered.into_iter().map(|i| i.1).collect();
        keys.dedup();
    }
    for edge in edges.iter_mut() {
        let Some((_, keys)) = priorities.iter().find(|(r, _)| r == &edge.from_repo) else {
            continue;
        };
        if !keys.iter().any(|k| k == &edge.location_key) {
            continue;
        }
        let charts = caller_charts(&edge.from_repo, workloads, repos);
        let selected = keys
            .iter()
            .find(|key| key_bound_in_context(key, &edge.context, &charts, bindings))
            .cloned()
            .unwrap_or_else(|| "demo".into());
        if selected != edge.location_key && edge.confidence == "verified_static" {
            edge.confidence = "inferred_candidate".into();
        }
    }
}

fn key_bound_in_context(
    key: &str,
    context: &str,
    charts: &[String],
    bindings: &[(String, ConfigBindingRecord)],
) -> bool {
    if context == "source" || charts.is_empty() {
        return false;
    }
    bindings.iter().any(|(_, b)| {
        b.kind == "helm_value"
            && charts.iter().any(|c| c == &b.chart)
            && (b.context == context || b.context == "default")
            && (b.key == key || helm_key_matches(&b.key, key))
            && is_bound_url(&b.structural_value)
    })
}

pub fn runtime_evidence_for(store: &BinderStore, needle: &str) -> Result<RuntimeEvidence> {
    let query = query_runtime(store, &[])?;
    let repos = list_repos(store)?;
    let selector = parse_repo_path(needle, &repos);
    let tokens = exact_tokens(needle);
    let mut bindings = Vec::new();
    let mut storage = Vec::new();
    for repo in &repos {
        bindings.extend(
            load_bindings(store, repo)?
                .into_iter()
                .map(|(_, b)| (repo.clone(), b)),
        );
        storage.extend(
            load_storage(store, repo)?
                .into_iter()
                .map(|(_, s)| (repo.clone(), s)),
        );
    }

    let path_hit = |repo: &str, path: &str| {
        selector
            .as_ref()
            .is_some_and(|(r, p)| r == repo && p == path)
    };
    let token_eq = |text: &str| tokens.iter().any(|t| t.eq_ignore_ascii_case(text));
    let route_hit = |route: &str| {
        tokens
            .iter()
            .any(|t| t == route || format!("/{t}") == route)
    };

    let mut edges = Vec::new();
    for edge in query.edges {
        let hit = if selector.is_some() {
            path_hit(&edge.from_repo, &edge.evidence_path)
                || path_hit(&edge.config_repo, &edge.config_path)
                || path_hit(&edge.from_repo, &edge.helper_path)
                || path_hit(&edge.target_repo, &edge.target_path)
        } else {
            token_eq(&edge.from_repo)
                || token_eq(&edge.to_repo)
                || token_eq(&edge.location_key)
                || route_hit(&edge.path_template)
                || tokens.contains(&edge.evidence_path)
        };
        if hit {
            edges.push(edge);
        }
    }
    let mut findings = Vec::new();
    for finding in query.incompatible_contracts {
        let hit = if selector.is_some() {
            path_hit(&finding.producer_repo, &finding.producer_path)
                || path_hit(&finding.consumer_repo, &finding.consumer_path)
        } else {
            token_eq(&finding.producer_repo)
                || token_eq(&finding.consumer_repo)
                || token_eq(&finding.asset)
                || tokens
                    .iter()
                    .any(|t| finding.producer_path == *t || finding.consumer_path == *t)
        };
        if hit {
            findings.push(finding);
        }
    }
    let mut matched_bindings = Vec::new();
    for (repo, binding) in bindings {
        let hit = if selector.is_some() {
            path_hit(&repo, &binding.file_path)
        } else {
            token_eq(&binding.key) || token_eq(&repo)
        };
        if hit {
            matched_bindings.push(binding);
        }
    }
    let mut matched_storage = Vec::new();
    for (repo, contract) in storage {
        let hit = if selector.is_some() {
            path_hit(&repo, &contract.file_path)
        } else {
            token_eq(&contract.name)
                || token_eq(&contract.structural_value)
                || tokens.contains(&contract.file_path)
                || needle.contains(&contract.structural_value)
                    && !contract.structural_value.is_empty()
        };
        if hit {
            matched_storage.push(contract);
        }
    }
    let mut matched_stubs = Vec::new();
    for stub in query.disconnected_stubs {
        let hit = if selector.is_some() {
            path_hit(&stub.repo, &stub.file_path)
        } else {
            token_eq(&stub.repo) || token_eq(&stub.function)
        };
        if hit {
            matched_stubs.push(stub);
        }
    }

    let mut peer_repos = BTreeSet::new();
    let mut evidence_paths = BTreeSet::new();
    let mut confidence = BTreeSet::new();
    for edge in &edges {
        peer_repos.insert(edge.from_repo.clone());
        if !edge.to_repo.is_empty() {
            peer_repos.insert(edge.to_repo.clone());
        }
        evidence_paths.insert(format!("{}:{}", edge.from_repo, edge.evidence_path));
        if !edge.config_path.is_empty() {
            evidence_paths.insert(format!("{}:{}", edge.config_repo, edge.config_path));
        }
        if !edge.helper_path.is_empty() {
            evidence_paths.insert(format!("{}:{}", edge.from_repo, edge.helper_path));
        }
        if !edge.target_path.is_empty() {
            evidence_paths.insert(format!("{}:{}", edge.target_repo, edge.target_path));
        }
        confidence.insert(edge.confidence.clone());
    }
    for finding in &findings {
        peer_repos.insert(finding.producer_repo.clone());
        peer_repos.insert(finding.consumer_repo.clone());
        if !finding.producer_path.is_empty() {
            evidence_paths.insert(format!(
                "{}:{}",
                finding.producer_repo, finding.producer_path
            ));
        }
        if !finding.consumer_path.is_empty() {
            evidence_paths.insert(format!(
                "{}:{}",
                finding.consumer_repo, finding.consumer_path
            ));
        }
        if !finding.confidence.is_empty() {
            confidence.insert(finding.confidence.clone());
        }
    }
    for binding in &matched_bindings {
        evidence_paths.insert(format!("config:{}", binding.key));
    }
    for contract in &matched_storage {
        evidence_paths.insert(format!("storage:{}", contract.file_path));
    }
    for stub in &matched_stubs {
        peer_repos.insert(stub.repo.clone());
        evidence_paths.insert(format!("{}:{}", stub.repo, stub.file_path));
    }
    Ok(RuntimeEvidence {
        peer_repos: peer_repos.into_iter().collect(),
        evidence_paths: evidence_paths.into_iter().collect(),
        confidence: confidence.into_iter().collect(),
        edges,
        findings,
        bindings: matched_bindings,
        storage: matched_storage,
        stubs: matched_stubs,
    })
}

fn caller_contexts(store: &BinderStore, repo: &str) -> Result<BTreeSet<String>> {
    let mut set = BTreeSet::new();
    set.insert("source".into());
    for (_, b) in load_bindings(store, repo)? {
        if !b.context.is_empty() && b.context != "template" {
            set.insert(b.context);
        }
    }
    for (_, w) in load_workloads(store, repo)? {
        if !w.context.is_empty() && w.context != "template" {
            set.insert(w.context);
        }
    }
    Ok(set)
}

fn service_contexts(
    workload: &WorkloadRecord,
    bindings: &[(String, ConfigBindingRecord)],
    resources: &[(String, ResourceRecord)],
    storage: &[(String, StorageContractRecord)],
) -> Vec<String> {
    let mut set = BTreeSet::new();
    for (_, b) in bindings {
        if b.chart == workload.chart && !b.context.is_empty() && b.context != "template" {
            set.insert(b.context.clone());
        }
    }
    for (_, r) in resources {
        if resource_owns(workload, r) && !r.context.is_empty() && r.context != "template" {
            set.insert(r.context.clone());
        }
    }
    for (_, s) in storage {
        if storage_owns(workload, s) && !s.context.is_empty() && s.context != "template" {
            set.insert(s.context.clone());
        }
    }
    if set.is_empty() {
        set.insert(if workload.context.is_empty() {
            "template".into()
        } else {
            workload.context.clone()
        });
    }
    set.into_iter().collect()
}

fn chart_of(path: &str) -> String {
    crate::config_keys::helm_chart_dir(path).unwrap_or_default()
}

fn resource_owns(workload: &WorkloadRecord, resource: &ResourceRecord) -> bool {
    let chart = chart_of(&resource.file_path);
    (!chart.is_empty() && chart == workload.chart)
        || resource.workload == workload.name
        || resource.file_path == workload.file_path
}

fn storage_owns(workload: &WorkloadRecord, storage: &StorageContractRecord) -> bool {
    let chart = chart_of(&storage.file_path);
    let same_chart = !chart.is_empty() && chart == workload.chart;
    let same_file = storage.file_path == workload.file_path;
    if !(same_chart || same_file) {
        return false;
    }
    if workload.container.is_empty() {
        return true;
    }
    storage.name.ends_with(&format!("@{}", workload.container)) || !storage.name.contains('@')
}

fn overlay_compatible(fact_context: &str, node_context: &str) -> bool {
    fact_context.is_empty()
        || fact_context == "template"
        || node_context == "template"
        || fact_context == node_context
}

fn resource_joins(workload: &WorkloadRecord, resource: &ResourceRecord, context: &str) -> bool {
    resource_owns(workload, resource) && overlay_compatible(&resource.context, context)
}

fn storage_joins(
    workload: &WorkloadRecord,
    storage: &StorageContractRecord,
    context: &str,
) -> bool {
    storage_owns(workload, storage) && overlay_compatible(&storage.context, context)
}

fn config_joins(workload: &WorkloadRecord, binding: &ConfigBindingRecord, context: &str) -> bool {
    let owns = binding.chart == workload.chart
        || binding.file_path == workload.file_path
        || (!workload.repo_alias.is_empty() && binding.propagates_to == workload.repo_alias);
    owns && overlay_compatible(&binding.context, context)
}

fn parse_repo_path(needle: &str, repos: &[String]) -> Option<(String, String)> {
    let needle = needle.trim();
    if let Some((repo, path)) = needle.split_once(':') {
        if repos.iter().any(|r| r == repo) && !path.is_empty() && !path.contains(' ') {
            return Some((repo.to_string(), path.to_string()));
        }
    }
    if let Some((repo, path)) = needle.split_once('/') {
        if repos.iter().any(|r| r == repo) && path.contains('.') {
            return Some((repo.to_string(), path.to_string()));
        }
    }
    None
}

fn exact_tokens(needle: &str) -> Vec<String> {
    needle
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|t| {
            t.trim_matches(|c: char| {
                !c.is_ascii_alphanumeric()
                    && c != '_'
                    && c != '-'
                    && c != '/'
                    && c != '.'
                    && c != ':'
            })
        })
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}
