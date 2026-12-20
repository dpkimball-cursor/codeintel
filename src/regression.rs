//! Compare architecture findings across two Git revisions.
//!
//! `Architecture::cycles` and runtime queries read the live graph. Capture the
//! first snapshot before indexing the second SHA. Both sides keep the same
//! repository name and the same peer SHAs. Each run uses a fresh store so
//! leftover peers cannot leak into the comparison.

use crate::doctrine::{Doctrine, Finding, Severity};
use crate::drift::{self, DriftReport};
use crate::error::{CodeintelError, Result};
use crate::git_sync;
use crate::indexer::{index_into, open_store};
use crate::model::{RuntimeEdgeRecord, StorageFindingRecord};
use crate::query::QueryEngine;
use crate::runtime::query_runtime;
use bindb::BinderStore;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegressionMode {
    Report,
    Enforce,
}

#[derive(Debug, Clone)]
pub struct PeerCheckout {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct RegressionRequest {
    pub repo: PathBuf,
    pub name: String,
    pub store: PathBuf,
    pub from_sha: String,
    pub to_sha: String,
    pub peers: Vec<PeerCheckout>,
    pub profile: String,
    pub mode: RegressionMode,
    pub baseline: BaselineRequest,
}

#[derive(Debug, Clone, Default)]
pub struct BaselineRequest {
    pub dir: Option<PathBuf>,
    pub event: String,
    pub event_sha: Option<String>,
    pub event_ref: Option<String>,
    pub default_branch: String,
    pub fresh_tip: Option<String>,
    pub analyzer_provenance: String,
    pub sha_override: bool,
    pub workflow_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineObject {
    pub repository: String,
    pub default_branch: String,
    pub to_sha: String,
    pub analyzer_version: String,
    pub analyzer_provenance: String,
    pub workflow_source: String,
    pub event: String,
    pub live_coverage: String,
    pub findings: Vec<RegressionFinding>,
    pub promoted_unix_nanos: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegressionFinding {
    pub class: String,
    pub identity: String,
    pub severity: String,
    pub blocking: bool,
    pub path: Option<String>,
    pub line: Option<u32>,
    pub remediation: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerPin {
    pub name: String,
    pub sha: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegressionReport {
    pub repository: String,
    pub from_sha: String,
    pub to_sha: String,
    pub analyzer_version: String,
    pub analyzer_provenance: String,
    pub comparison_target: String,
    pub doctrine_profile: String,
    pub mode: RegressionMode,
    pub peers: Vec<PeerPin>,
    pub live_coverage: String,
    pub live_coverage_reasons: Vec<String>,
    pub baseline_warnings: Vec<String>,
    pub selected_baseline_sha: Option<String>,
    pub promotion: String,
    pub promotion_reasons: Vec<String>,
    pub new: Vec<RegressionFinding>,
    pub existing: Vec<RegressionFinding>,
    pub resolved: Vec<RegressionFinding>,
    pub unsupported_checks: Vec<String>,
    pub source_files_opened_after_index: usize,
}

impl RegressionReport {
    pub fn enforce_failed(&self) -> bool {
        if self.mode != RegressionMode::Enforce {
            return false;
        }
        if self.live_coverage != "complete" {
            return true;
        }
        self.new.iter().any(|f| f.blocking)
    }
}

struct WorktreeGuard {
    repo: PathBuf,
    paths: Vec<PathBuf>,
}

impl Drop for WorktreeGuard {
    fn drop(&mut self) {
        for dest in &self.paths {
            let _ = remove_worktree(&self.repo, dest);
            let _ = fs::remove_dir_all(dest);
        }
        let _ = git(&self.repo, &["worktree", "prune"]);
    }
}

pub fn run_regression(req: &RegressionRequest) -> Result<RegressionReport> {
    let mut reasons = Vec::new();

    let from_sha = match resolve_sha(&req.repo, &req.from_sha) {
        Ok(s) => s,
        Err(_) => {
            reasons.push("missing_history".into());
            req.from_sha.clone()
        }
    };
    let to_sha = match resolve_sha(&req.repo, &req.to_sha) {
        Ok(s) => s,
        Err(_) => {
            reasons.push("missing_history".into());
            req.to_sha.clone()
        }
    };

    let mut peer_pins = Vec::new();
    let mut missing_peer = false;
    for peer in &req.peers {
        if peer.name == req.name {
            reasons.push("index_failed".into());
            missing_peer = true;
            continue;
        }
        if !peer.path.exists() || git_sync::require_git_repo(&peer.path).is_err() {
            missing_peer = true;
            reasons.push("missing_peer".into());
            continue;
        }
        match git_sync::head(&peer.path) {
            Ok(head) => peer_pins.push(PeerPin {
                name: peer.name.clone(),
                sha: head.sha,
            }),
            Err(_) => {
                missing_peer = true;
                reasons.push("missing_peer".into());
            }
        }
    }

    let history_ok = !reasons.iter().any(|r| r == "missing_history");
    let mut from_findings = Vec::new();
    let mut to_findings = Vec::new();
    let mut drift = None;
    let mut snapshots_ok = false;

    if history_ok {
        let stamp = unique_stamp();
        let from_tree = std::env::temp_dir().join(format!("codeintel-reg-from-{stamp}"));
        let to_tree = std::env::temp_dir().join(format!("codeintel-reg-to-{stamp}"));
        let guard = WorktreeGuard {
            repo: req.repo.clone(),
            paths: vec![from_tree.clone(), to_tree.clone()],
        };

        match compare_snapshots(
            req,
            SnapshotPair {
                from_sha: &from_sha,
                to_sha: &to_sha,
                from_tree: &from_tree,
                to_tree: &to_tree,
            },
            &peer_pins,
            missing_peer,
            &mut reasons,
        ) {
            Ok((from, to, drift_report)) => {
                from_findings = from;
                to_findings = to;
                drift = drift_report;
                snapshots_ok = !reasons
                    .iter()
                    .any(|r| r == "stale_index" || r == "index_failed");
            }
            Err(err) => {
                reasons.push(reason_for(&err).into());
            }
        }
        drop(guard);
    }

    reasons.sort();
    reasons.dedup();
    let live_complete = reasons.is_empty();

    let (mut new, existing, mut resolved) = classify(&from_findings, &to_findings, live_complete);
    if !snapshots_ok || !live_complete {
        resolved.clear();
    } else if let Some(report) = drift {
        let (added, removed) = drift_findings(&report);
        new.extend(added);
        resolved.extend(removed);
    }

    let live_coverage = if live_complete {
        "complete".to_string()
    } else {
        "incomplete".to_string()
    };
    let analyzer_version = analyzer_version();
    let mut report = RegressionReport {
        repository: req.name.clone(),
        from_sha,
        to_sha: to_sha.clone(),
        analyzer_version: analyzer_version.clone(),
        analyzer_provenance: req.baseline.analyzer_provenance.clone(),
        comparison_target: String::new(),
        doctrine_profile: req.profile.clone(),
        mode: req.mode,
        peers: peer_pins,
        live_coverage,
        live_coverage_reasons: reasons,
        baseline_warnings: Vec::new(),
        selected_baseline_sha: None,
        promotion: "skipped".into(),
        promotion_reasons: Vec::new(),
        new,
        existing,
        resolved,
        unsupported_checks: vec![
            "file_or_function_size".into(),
            "duplicate_responsibilities".into(),
        ],
        source_files_opened_after_index: 0,
    };
    apply_baseline(req, &mut report)?;
    Ok(report)
}

fn apply_baseline(req: &RegressionRequest, report: &mut RegressionReport) -> Result<()> {
    let Some(dir) = req.baseline.dir.as_ref() else {
        report.baseline_warnings.push("missing_baseline".into());
        return Ok(());
    };
    fs::create_dir_all(dir)?;

    let remote = lookup_remote_default_tip(&req.repo);
    let (remote_branch, fresh_tip) = match &remote {
        Ok((branch, tip)) => (branch.clone(), tip.clone()),
        Err(_) => (String::new(), String::new()),
    };
    let selection_branch = if req.baseline.default_branch.is_empty() {
        remote_branch.as_str()
    } else {
        req.baseline.default_branch.as_str()
    };
    if let Some(selected) = select_baseline(dir, &req.name, selection_branch, &fresh_tip)? {
        report.selected_baseline_sha = Some(selected.to_sha.clone());
        if selected.analyzer_version != report.analyzer_version {
            report
                .baseline_warnings
                .push("analyzer_version_changed".into());
        }
    } else {
        report.baseline_warnings.push("missing_baseline".into());
    }

    let reasons = promotion_rejections(req, report, remote.as_ref().ok());
    if reasons.is_empty() {
        write_baseline(dir, req, report)?;
        report.promotion = "promoted".into();
    } else {
        report.promotion = "rejected".into();
        report.promotion_reasons = reasons;
    }
    report.baseline_warnings.sort();
    report.baseline_warnings.dedup();
    Ok(())
}

fn promotion_rejections(
    req: &RegressionRequest,
    report: &RegressionReport,
    remote: Option<&(String, String)>,
) -> Vec<String> {
    let mut reasons = Vec::new();
    let event_sha = req.baseline.event_sha.as_deref().unwrap_or("");
    let event_ref = req.baseline.event_ref.as_deref().unwrap_or("");
    if req.baseline.event.is_empty()
        || event_sha.is_empty()
        || event_ref.is_empty()
        || req.baseline.default_branch.is_empty()
        || req.baseline.analyzer_provenance.is_empty()
        || req.baseline.workflow_source.is_empty()
    {
        reasons.push("missing_event_context".into());
    }
    if req.baseline.event != "push" {
        reasons.push("not_default_branch_push".into());
    }
    if req.baseline.sha_override {
        reasons.push("sha_override".into());
    }
    if req.baseline.analyzer_provenance != "trusted_default_branch" {
        reasons.push("untrusted_analyzer".into());
    }
    if req.baseline.workflow_source != "trusted_default_branch" {
        reasons.push("untrusted_workflow_source".into());
    }
    if report.live_coverage != "complete" {
        reasons.push("incomplete_coverage".into());
    }
    if event_sha.is_empty() || report.to_sha != event_sha {
        reasons.push("event_sha_mismatch".into());
    }
    match remote {
        None => reasons.push("remote_tip_unavailable".into()),
        Some((branch, tip)) => {
            if !req.baseline.default_branch.is_empty() && req.baseline.default_branch != *branch {
                reasons.push("default_branch_mismatch".into());
            }
            let expected_ref = format!("refs/heads/{branch}");
            if !event_ref.is_empty() && event_ref != expected_ref {
                reasons.push("event_ref_mismatch".into());
            }
            if tip.is_empty() || report.to_sha != *tip {
                reasons.push("not_fresh_tip".into());
            }
        }
    }
    reasons
}

fn write_baseline(dir: &Path, req: &RegressionRequest, report: &RegressionReport) -> Result<()> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let object = BaselineObject {
        repository: report.repository.clone(),
        default_branch: req.baseline.default_branch.clone(),
        to_sha: report.to_sha.clone(),
        analyzer_version: report.analyzer_version.clone(),
        analyzer_provenance: req.baseline.analyzer_provenance.clone(),
        workflow_source: req.baseline.workflow_source.clone(),
        event: req.baseline.event.clone(),
        live_coverage: report.live_coverage.clone(),
        findings: report
            .new
            .iter()
            .chain(report.existing.iter())
            .cloned()
            .collect(),
        promoted_unix_nanos: nanos,
    };
    let name = format!(
        "{}__{}__{}__{}__{nanos}.json",
        sanitize(&object.repository),
        sanitize(&object.default_branch),
        sanitize(&object.to_sha),
        sanitize(&object.analyzer_version)
    );
    fs::write(dir.join(name), serde_json::to_vec_pretty(&object)?)?;
    Ok(())
}

pub fn select_baseline(
    dir: &Path,
    repository: &str,
    default_branch: &str,
    tip_sha: &str,
) -> Result<Option<BaselineObject>> {
    if !dir.exists() {
        return Ok(None);
    }
    let mut best: Option<BaselineObject> = None;
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let object: BaselineObject = serde_json::from_slice(&fs::read(&path)?)?;
        if object.repository != repository
            || object.default_branch != default_branch
            || object.to_sha != tip_sha
            || object.live_coverage != "complete"
            || object.analyzer_provenance != "trusted_default_branch"
            || object.workflow_source != "trusted_default_branch"
            || object.event != "push"
        {
            continue;
        }
        match &best {
            Some(current) if current.promoted_unix_nanos >= object.promoted_unix_nanos => {}
            _ => best = Some(object),
        }
    }
    Ok(best)
}

fn lookup_remote_default_tip(repo: &Path) -> Result<(String, String)> {
    let symref = git(repo, &["ls-remote", "--symref", "origin", "HEAD"])?;
    let mut branch = String::new();
    for line in symref.lines() {
        if let Some(rest) = line.strip_prefix("ref: refs/heads/") {
            branch = rest.split_whitespace().next().unwrap_or("").to_string();
        }
    }
    if branch.is_empty() {
        return Err(CodeintelError::Other(
            "remote_tip_unavailable: origin HEAD symref missing".into(),
        ));
    }
    let listed = git(
        repo,
        &["ls-remote", "origin", &format!("refs/heads/{branch}")],
    )?;
    let tip = listed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if tip.is_empty() {
        return Err(CodeintelError::Other(
            "remote_tip_unavailable: origin default branch tip missing".into(),
        ));
    }
    Ok((branch, tip))
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

struct SnapshotPair<'a> {
    from_sha: &'a str,
    to_sha: &'a str,
    from_tree: &'a Path,
    to_tree: &'a Path,
}

fn compare_snapshots(
    req: &RegressionRequest,
    pair: SnapshotPair<'_>,
    peer_pins: &[PeerPin],
    missing_peer: bool,
    reasons: &mut Vec<String>,
) -> Result<(
    Vec<RegressionFinding>,
    Vec<RegressionFinding>,
    Option<DriftReport>,
)> {
    add_worktree(&req.repo, pair.from_sha, pair.from_tree)?;
    add_worktree(&req.repo, pair.to_sha, pair.to_tree)?;

    if req.store.exists() && req.store.is_file() {
        return Err(CodeintelError::Other(
            "index_failed: store is a file".into(),
        ));
    }
    let run_store = req.store.join(format!("run-{}", unique_stamp()));
    fs::create_dir_all(&run_store)?;

    let store = open_store(&run_store)?;
    if let Err(err) = index_peers(&store, req, peer_pins) {
        let _ = store.close();
        return Err(err);
    }

    if let Err(err) = index_into(&store, pair.from_tree, &req.name) {
        let _ = store.close();
        return Err(err);
    }
    if snapshot_stale(&store, &req.name, pair.from_sha)? {
        reasons.push("stale_index".into());
    }
    let from_findings = collect_findings(&store, &req.name, &req.profile, missing_peer)?;

    if let Err(err) = index_into(&store, pair.to_tree, &req.name) {
        let _ = store.close();
        return Err(err);
    }
    if snapshot_stale(&store, &req.name, pair.to_sha)? {
        reasons.push("stale_index".into());
    }
    let to_findings = collect_findings(&store, &req.name, &req.profile, missing_peer)?;
    let drift = drift::analyze(&store, &req.name, pair.from_sha, pair.to_sha).ok();
    store.close()?;
    Ok((from_findings, to_findings, drift))
}

fn drift_findings(report: &DriftReport) -> (Vec<RegressionFinding>, Vec<RegressionFinding>) {
    let mut new = Vec::new();
    let mut resolved = Vec::new();
    for crate_name in &report.crates_added {
        new.push(drift_finding("crate_added", crate_name));
    }
    for crate_name in &report.crates_removed {
        resolved.push(drift_finding("crate_removed", crate_name));
    }
    for path in &report.files_added {
        new.push(drift_finding("file_added", path));
    }
    for path in &report.files_removed {
        resolved.push(drift_finding("file_removed", path));
    }
    for (from, to) in &report.deps_added {
        new.push(drift_finding("dep_added", &format!("{from}->{to}")));
    }
    for (from, to) in &report.deps_removed {
        resolved.push(drift_finding("dep_removed", &format!("{from}->{to}")));
    }
    for symbol in &report.symbols_added {
        new.push(drift_finding("symbol_added", symbol));
    }
    for symbol in &report.symbols_removed {
        resolved.push(drift_finding("symbol_removed", symbol));
    }
    (new, resolved)
}

fn drift_finding(kind: &str, id: &str) -> RegressionFinding {
    RegressionFinding {
        class: "drift".into(),
        identity: format!("drift:{kind}:{id}"),
        severity: "warning".into(),
        blocking: false,
        path: None,
        line: None,
        remediation: "Advisory architectural drift; not an enforcement class.".into(),
        detail: format!("{kind} {id}"),
    }
}

/// Snapshot the live graph for `name` if the indexed SHA matches `expected_sha`.
pub fn snapshot_stale(store: &BinderStore, name: &str, expected_sha: &str) -> Result<bool> {
    let q = QueryEngine::open(store, name);
    match q.bookmark()? {
        Some(b) => Ok(!(b.sha == expected_sha
            || b.sha.starts_with(expected_sha)
            || expected_sha.starts_with(&b.sha))),
        None => Ok(true),
    }
}

pub fn collect_findings(
    store: &BinderStore,
    name: &str,
    profile: &str,
    missing_peer: bool,
) -> Result<Vec<RegressionFinding>> {
    let q = QueryEngine::open(store, name);
    let crates: Vec<String> = q.crates()?.into_iter().map(|c| c.name).collect();
    let doctrine = match profile {
        "binder" => Doctrine::binder(),
        "workspace" => Doctrine::workspace_default(),
        _ => Doctrine::detect(&crates),
    };
    let report = doctrine.evaluate(&q)?;
    let mut out = Vec::new();
    for finding in report.findings {
        out.push(from_doctrine(&finding));
    }
    for cycle in q.circular_dependencies()? {
        let mut nodes = cycle.nodes;
        nodes.sort();
        nodes.dedup();
        let identity = format!("cycle:{}", nodes.join(","));
        if out.iter().any(|f| f.identity == identity) {
            continue;
        }
        out.push(RegressionFinding {
            class: "cycle".into(),
            identity,
            severity: "error".into(),
            blocking: true,
            path: None,
            line: None,
            remediation:
                "Break the cycle by extracting a shared contract crate or inverting one edge."
                    .into(),
            detail: nodes.join(" → "),
        });
    }

    let runtime = query_runtime(store, &[])?;
    if !missing_peer {
        for finding in runtime.incompatible_contracts {
            let blocking = finding.confidence == "verified_static";
            let class = if blocking { "contract" } else { "inferred" };
            let hop = hop_for_finding(&finding, &runtime.edges);
            out.push(RegressionFinding {
                class: class.into(),
                identity: contract_identity(&finding, hop),
                severity: if blocking { "error" } else { "warning" }.into(),
                blocking,
                path: Some(finding.producer_path.clone()),
                line: Some(finding.producer_line),
                remediation: finding.detail.clone(),
                detail: finding.detail,
            });
        }
        for edge in runtime.edges {
            if edge.confidence == "verified_static" {
                continue;
            }
            out.push(RegressionFinding {
                class: "inferred".into(),
                identity: format!(
                    "inferred:{}:{}:{}:{}:{}:{}:{}:{}",
                    edge.from_repo,
                    edge.to_repo,
                    edge.helper_function,
                    edge.method,
                    edge.path_template,
                    edge.evidence_path,
                    edge.context,
                    edge.confidence
                ),
                severity: "warning".into(),
                blocking: false,
                path: Some(edge.evidence_path),
                line: Some(edge.evidence_line),
                remediation:
                    "Treat inferred runtime links as advisory until a verified binding exists."
                        .into(),
                detail: format!("{} {} {}", edge.method, edge.path_template, edge.confidence),
            });
        }
        for client in runtime.unresolved_clients {
            out.push(RegressionFinding {
                class: "inferred".into(),
                identity: format!(
                    "unresolved:{}:{}:{}:{}:{}",
                    client.repo,
                    client.file_path,
                    client.method,
                    client.path_template,
                    client.context
                ),
                severity: "warning".into(),
                blocking: false,
                path: Some(client.file_path),
                line: Some(client.line),
                remediation: "Unresolved runtime client; advisory until a verified binding exists."
                    .into(),
                detail: format!("{} {}", client.method, client.path_template),
            });
        }
    }
    for stub in runtime.disconnected_stubs {
        if stub.repo != name {
            continue;
        }
        out.push(RegressionFinding {
            class: "stub".into(),
            identity: format!("stub:{}:{}:{}", stub.repo, stub.file_path, stub.function),
            severity: "warning".into(),
            blocking: false,
            path: Some(stub.file_path),
            line: Some(stub.line),
            remediation:
                "Replace the disconnected stub with a real provider call or remove the operation."
                    .into(),
            detail: stub.reason,
        });
    }

    out.sort_by(|a, b| a.identity.cmp(&b.identity));
    out.dedup_by(|a, b| a.identity == b.identity);
    Ok(out)
}

fn hop_for_finding<'a>(
    finding: &StorageFindingRecord,
    edges: &'a [RuntimeEdgeRecord],
) -> Option<&'a RuntimeEdgeRecord> {
    edges.iter().find(|e| {
        e.from_repo == finding.consumer_repo
            && e.evidence_path == finding.consumer_path
            && e.evidence_line == finding.consumer_line
            && (finding.context.is_empty()
                || e.context == finding.context
                || e.context == "source"
                || finding.context == "source")
    })
}

pub fn contract_identity(
    finding: &StorageFindingRecord,
    hop: Option<&RuntimeEdgeRecord>,
) -> String {
    let method = hop.map(|e| e.method.as_str()).unwrap_or("");
    let route = hop.map(|e| e.path_template.as_str()).unwrap_or("");
    let producer_op = hop
        .map(|e| e.target_path.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(finding.producer_path.as_str());
    let consumer_op = hop
        .map(|e| e.helper_function.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(finding.consumer_path.as_str());
    format!(
        "contract:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
        finding.kind,
        finding.producer_repo,
        producer_op,
        finding.consumer_repo,
        consumer_op,
        finding.asset,
        method,
        route,
        finding.context,
        finding.confidence,
        finding.producer_path
    )
}

fn from_doctrine(finding: &Finding) -> RegressionFinding {
    let cycle = finding.rule_id.contains("acyclic");
    let class = if cycle {
        "cycle"
    } else if finding.severity == Severity::Error {
        "boundary"
    } else {
        "drift"
    };
    let identity = if cycle {
        let mut nodes: Vec<String> = finding
            .objects
            .iter()
            .filter_map(|id| id.rsplit('/').next().map(|s| s.to_string()))
            .collect();
        if nodes.is_empty() {
            nodes = finding
                .evidence
                .detail
                .split(['→', ' '])
                .filter(|s| !s.is_empty() && *s != "cycle")
                .map(|s| s.to_string())
                .collect();
        }
        nodes.sort();
        nodes.dedup();
        format!("cycle:{}", nodes.join(","))
    } else {
        format!(
            "{}:{}:{}:{}",
            finding.rule_id, finding.evidence.from, finding.evidence.to, finding.evidence.detail
        )
    };
    RegressionFinding {
        class: class.into(),
        identity,
        severity: match finding.severity {
            Severity::Error => "error".into(),
            Severity::Warning => "warning".into(),
        },
        blocking: class == "cycle" || class == "boundary",
        path: None,
        line: None,
        remediation: finding.remediation.clone(),
        detail: finding.evidence.detail.clone(),
    }
}

fn classify(
    from: &[RegressionFinding],
    to: &[RegressionFinding],
    live_complete: bool,
) -> (
    Vec<RegressionFinding>,
    Vec<RegressionFinding>,
    Vec<RegressionFinding>,
) {
    let from_map: BTreeMap<_, _> = from
        .iter()
        .map(|f| (f.identity.clone(), f.clone()))
        .collect();
    let to_map: BTreeMap<_, _> = to.iter().map(|f| (f.identity.clone(), f.clone())).collect();
    let from_ids: BTreeSet<_> = from_map.keys().cloned().collect();
    let to_ids: BTreeSet<_> = to_map.keys().cloned().collect();

    let new = to_ids
        .difference(&from_ids)
        .filter_map(|id| to_map.get(id).cloned())
        .collect();
    let existing = to_ids
        .intersection(&from_ids)
        .filter_map(|id| to_map.get(id).cloned())
        .collect();
    let resolved = if live_complete {
        from_ids
            .difference(&to_ids)
            .filter_map(|id| from_map.get(id).cloned())
            .collect()
    } else {
        Vec::new()
    };
    (new, existing, resolved)
}

fn index_peers(store: &BinderStore, req: &RegressionRequest, pins: &[PeerPin]) -> Result<()> {
    for pin in pins {
        if pin.name == req.name {
            return Err(CodeintelError::Other(
                "index_failed: peer name aliases the primary repository".into(),
            ));
        }
        let peer = req
            .peers
            .iter()
            .find(|p| p.name == pin.name)
            .ok_or_else(|| {
                CodeintelError::Other(format!("index_failed: peer {} missing", pin.name))
            })?;
        let stats = index_into(store, &peer.path, &pin.name)?;
        if stats.sha != pin.sha
            && !stats.sha.starts_with(&pin.sha)
            && !pin.sha.starts_with(&stats.sha)
        {
            return Err(CodeintelError::Other(format!(
                "stale_index: peer {} indexed {} expected {}",
                pin.name, stats.sha, pin.sha
            )));
        }
    }
    Ok(())
}

fn reason_for(err: &CodeintelError) -> &'static str {
    let text = err.to_string();
    if text.contains("stale_index") {
        "stale_index"
    } else {
        "index_failed"
    }
}

fn analyzer_version() -> String {
    format!(
        "{} {}",
        env!("CARGO_PKG_VERSION"),
        option_env!("CODEINTEL_GIT_SHA").unwrap_or("unknown")
    )
}

fn unique_stamp() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

fn resolve_sha(repo: &Path, spec: &str) -> Result<String> {
    if spec.chars().all(|c| c == '0') {
        return Err(CodeintelError::Other("missing_history".into()));
    }
    let out = git(repo, &["rev-parse", &format!("{spec}^{{commit}}")])?;
    Ok(out.trim().to_string())
}

fn add_worktree(repo: &Path, sha: &str, dest: &Path) -> Result<()> {
    if dest.exists() {
        let _ = fs::remove_dir_all(dest);
    }
    git(
        repo,
        &[
            "worktree",
            "add",
            "--detach",
            dest.to_str().unwrap_or_default(),
            sha,
        ],
    )?;
    let head = git_sync::head(dest)?;
    if head.sha != sha && !head.sha.starts_with(sha) && !sha.starts_with(&head.sha) {
        return Err(CodeintelError::Other(format!(
            "stale_index: worktree {} at {} expected {sha}",
            dest.display(),
            head.sha
        )));
    }
    Ok(())
}

fn remove_worktree(repo: &Path, dest: &Path) -> Result<()> {
    git(
        repo,
        &[
            "worktree",
            "remove",
            "--force",
            dest.to_str().unwrap_or_default(),
        ],
    )?;
    Ok(())
}

fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .map_err(|e| CodeintelError::Git(e.to_string()))?;
    if !out.status.success() {
        return Err(CodeintelError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
