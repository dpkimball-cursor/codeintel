use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn eligible_for_product_ci(event_name: &str, head_repo: &str, repository: &str) -> bool {
    event_name != "pull_request" || head_repo == repository
}

#[test]
fn fork_pull_request_skips_and_same_repo_pull_request_runs() {
    assert!(!eligible_for_product_ci(
        "pull_request",
        "contributor/foreman",
        "dpkimball/foreman"
    ));
    assert!(eligible_for_product_ci(
        "pull_request",
        "dpkimball/foreman",
        "dpkimball/foreman"
    ));
    assert!(eligible_for_product_ci("push", "", "dpkimball/foreman"));

    let foreman = read(repo_root().join("docs/examples/architecture-regression-foreman.yml"));
    assert!(foreman.contains(
        "if: github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository"
    ));

    let reusable = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../dpk-ci/.github/workflows/architecture-regression.yml");
    if reusable.exists() {
        let text = read(&reusable);
        assert!(text.contains(
            "if: github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository"
        ));
        assert!(!text.contains("analyzer_ref"));
        assert!(text.contains("ref: ca70f55a71f469f1a8a270673b920c78f1b1a1d0"));
        assert!(text.contains("runs-on: product-ci"));
    }
}

#[test]
fn overlapping_tip_caches_keep_b_after_late_rejected_a() {
    let mut cache = BTreeMap::<String, String>::new();
    cache.insert(tip_key("A"), "baseline-A".into());

    // A starts while A is tip and restores only the A key.
    assert_eq!(restore_tip(&cache, "A").as_deref(), Some("baseline-A"));

    // B finishes first, promotes, and saves a distinct tip key.
    save_if_promoted(&mut cache, "B", true, "baseline-B");
    assert_eq!(restore_tip(&cache, "B").as_deref(), Some("baseline-B"));

    // Late A is rejected and must not save. Selection still returns B.
    save_if_promoted(&mut cache, "A", false, "stale-A");
    assert_eq!(restore_tip(&cache, "B").as_deref(), Some("baseline-B"));
    assert_eq!(
        cache.get(&tip_key("A")).map(String::as_str),
        Some("baseline-A")
    );
    assert!(!cache.values().any(|value| value == "stale-A"));

    let pilot = read(repo_root().join(".github/workflows/architecture-regression.yml"));
    assert!(pilot.contains(
        "architecture-regression-baseline-codeintel-master-${{ steps.tip.outputs.sha }}-"
    ));
    assert!(pilot.contains("steps.promotion.outputs.promoted == 'true'"));
    assert!(!pilot.contains(
        "restore-keys: |\n            architecture-regression-baseline-codeintel-master-\n"
    ));
}

fn tip_key(tip: &str) -> String {
    format!("architecture-regression-baseline-codeintel-master-{tip}")
}

fn restore_tip(cache: &BTreeMap<String, String>, tip: &str) -> Option<String> {
    cache.get(&tip_key(tip)).cloned()
}

fn save_if_promoted(cache: &mut BTreeMap<String, String>, tip: &str, promoted: bool, value: &str) {
    if promoted {
        cache.insert(tip_key(tip), value.to_string());
    }
}
