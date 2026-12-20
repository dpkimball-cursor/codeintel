//! Compare architecture findings across two Git revisions.
//!
//! `Architecture::cycles` and runtime queries read the live graph. Capture the
//! first snapshot before indexing the second SHA. Both sides keep the same
//! repository name and the same peer SHAs.

use crate::doctrine::{Doctrine, Finding, Severity};
use crate::error::{CodeintelError, Result};
use crate::git_sync;
use crate::indexer::{index_into, open_store};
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
    pub doctrine_profile: String,
    pub mode: RegressionMode,
    pub peers: Vec<PeerPin>,
    pub live_coverage: String,
    pub live_coverage_reasons: Vec<String>,
    pub baseline_warnings: Vec<String>,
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

pub fn run_regression(req: &RegressionRequest) -> Result<RegressionReport> {
    fs::create_dir_all(&req.store)?;
    let mut reasons = Vec::new();
    let mut baseline_warnings = vec!["missing_baseline".into()];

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

    if history_ok {
        let stamp = unique_stamp();
        let from_tree = std::env::temp_dir().join(format!("codeintel-reg-from-{stamp}"));
        let to_tree = std::env::temp_dir().join(format!("codeintel-reg-to-{stamp}"));
        add_worktree(&req.repo, &from_sha, &from_tree)?;
        add_worktree(&req.repo, &to_sha, &to_tree)?;

        let store = open_store(&req.store)?;
        index_peers(&store, req, &peer_pins)?;

        index_into(&store, &from_tree, &req.name)?;
        if snapshot_stale(&store, &req.name, &from_sha)? {
            reasons.push("stale_index".into());
        }
        from_findings = collect_findings(&store, &req.name, &req.profile, missing_peer)?;

        index_into(&store, &to_tree, &req.name)?;
        if snapshot_stale(&store, &req.name, &to_sha)? {
            reasons.push("stale_index".into());
        }
        to_findings = collect_findings(&store, &req.name, &req.profile, missing_peer)?;
        store.close()?;

        let _ = remove_worktree(&req.repo, &from_tree);
        let _ = remove_worktree(&req.repo, &to_tree);
        let _ = fs::remove_dir_all(&from_tree);
        let _ = fs::remove_dir_all(&to_tree);
    }

    reasons.sort();
    reasons.dedup();
    let live_complete = reasons.is_empty();
    let contract_coverage_complete = live_complete && !missing_peer;

    let (new, existing, resolved) =
        classify(&from_findings, &to_findings, contract_coverage_complete);

    Ok(RegressionReport {
        repository: req.name.clone(),
        from_sha,
        to_sha,
        analyzer_version: analyzer_version(),
        doctrine_profile: req.profile.clone(),
        mode: req.mode,
        peers: peer_pins,
        live_coverage: if live_complete {
            "complete".into()
        } else {
            "incomplete".into()
        },
        live_coverage_reasons: reasons,
        baseline_warnings: {
            baseline_warnings.sort();
            baseline_warnings
        },
        new,
        existing,
        resolved,
        unsupported_checks: vec![
            "file_or_function_size".into(),
            "duplicate_responsibilities".into(),
        ],
        source_files_opened_after_index: 0,
    })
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
            out.push(RegressionFinding {
                class: class.into(),
                identity: contract_identity(&finding),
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
                    "inferred:{}:{}:{}:{}:{}:{}",
                    edge.from_repo,
                    edge.to_repo,
                    edge.method,
                    edge.path_template,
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

fn contract_identity(finding: &crate::model::StorageFindingRecord) -> String {
    format!(
        "contract:{}:{}:{}:{}:{}:{}:{}",
        finding.kind,
        finding.producer_repo,
        finding.producer_path,
        finding.consumer_repo,
        finding.consumer_path,
        finding.asset,
        finding.context
    )
}

fn classify(
    from: &[RegressionFinding],
    to: &[RegressionFinding],
    contract_coverage_complete: bool,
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
    let resolved = from_ids
        .difference(&to_ids)
        .filter_map(|id| from_map.get(id).cloned())
        .filter(|f| {
            if contract_coverage_complete {
                true
            } else {
                f.class != "contract" && f.class != "inferred"
            }
        })
        .collect();
    (new, existing, resolved)
}

fn index_peers(store: &BinderStore, req: &RegressionRequest, pins: &[PeerPin]) -> Result<()> {
    for pin in pins {
        let peer = req
            .peers
            .iter()
            .find(|p| p.name == pin.name)
            .ok_or_else(|| CodeintelError::Other(format!("peer {} missing", pin.name)))?;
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
