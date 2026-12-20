#!/usr/bin/env bash
# Invoke codeintel regression, write GITHUB_STEP_SUMMARY, and leave the JSON
# report for artifact upload. Enforce exit is deferred to the caller so upload
# happens first. Event SHAs come from the workflow; analyzer provenance is an
# explicit trusted-source input, not inferred from the event name.
set -euo pipefail

CODEINTEL_BIN="${CODEINTEL_BIN:-codeintel}"
REPO="${INPUT_REPO:-.}"
NAME="${INPUT_NAME:-}"
STORE="${INPUT_STORE:-}"
BASELINE_DIR="${INPUT_BASELINE_DIR:-}"
if [[ -z "$STORE" ]]; then
  STORE="${RUNNER_TEMP:-/tmp}/codeintel-regression-store"
fi
if [[ -z "$BASELINE_DIR" ]]; then
  BASELINE_DIR="${RUNNER_TEMP:-/tmp}/codeintel-regression-baselines"
fi
MODE="${INPUT_MODE:-report}"
PROFILE="${INPUT_PROFILE:-auto}"
PEERS="${INPUT_PEERS:-}"
FROM_OVERRIDE="${INPUT_FROM:-}"
TO_OVERRIDE="${INPUT_TO:-}"
PROVENANCE="${INPUT_ANALYZER_PROVENANCE:-untrusted_pr}"
REPORT="${INPUT_REPORT:-${RUNNER_TEMP:-/tmp}/architecture-regression-report.json}"
SUMMARY="${GITHUB_STEP_SUMMARY:-}"
EVENT_PATH="${GITHUB_EVENT_PATH:-}"
EVENT_NAME="${GITHUB_EVENT_NAME:-}"
EVENT_SHA="${GITHUB_SHA:-}"
EVENT_REF="${GITHUB_REF:-}"
STATUS_FILE="${INPUT_STATUS_FILE:-${RUNNER_TEMP:-/tmp}/architecture-regression-status}"

if [[ -z "$NAME" ]]; then
  NAME="$(basename "$(cd "$REPO" && pwd)")"
fi

if [[ -z "$EVENT_PATH" || ! -f "$EVENT_PATH" ]]; then
  echo "GITHUB_EVENT_PATH is required to derive event SHAs" >&2
  echo 1 > "$STATUS_FILE"
  exit 0
fi

eval "$(
  EVENT_PATH="$EVENT_PATH" EVENT_NAME="$EVENT_NAME" EVENT_SHA="$EVENT_SHA" EVENT_REF="$EVENT_REF" \
    REPO="$REPO" FROM_OVERRIDE="$FROM_OVERRIDE" TO_OVERRIDE="$TO_OVERRIDE" \
    python3 - <<'PY'
import json, os, shlex, subprocess
path = os.environ["EVENT_PATH"]
with open(path, encoding="utf-8") as fh:
    event = json.load(fh)
name = os.environ.get("EVENT_NAME", "")
repo = event.get("repository") or {}
default_branch = repo.get("default_branch") or "master"
from_sha = ""
to_sha = ""
comparison = "override" if (os.environ.get("FROM_OVERRIDE") or os.environ.get("TO_OVERRIDE")) else ""
event_sha = os.environ.get("EVENT_SHA", "")
event_ref = os.environ.get("EVENT_REF", "")
checkout = os.environ.get("REPO", ".")
if name == "pull_request":
    pr = event.get("pull_request") or {}
    from_sha = ((pr.get("base") or {}).get("sha")) or ""
    head_sha = ((pr.get("head") or {}).get("sha")) or ""
    try:
        checkout_head = subprocess.check_output(
            ["git", "-C", checkout, "rev-parse", "HEAD"], text=True
        ).strip()
    except subprocess.CalledProcessError:
        checkout_head = ""
    if checkout_head and head_sha and checkout_head == head_sha:
        to_sha = head_sha
        comparison = comparison or "head"
    elif checkout_head and event_sha and checkout_head == event_sha:
        to_sha = event_sha
        comparison = comparison or "merge"
    elif event_ref.startswith("refs/pull/") and event_ref.endswith("/merge") and event_sha:
        to_sha = event_sha
        comparison = comparison or "merge"
    else:
        to_sha = head_sha or event_sha
        comparison = comparison or "head"
    workflow = "pull_request"
elif name == "push":
    from_sha = event.get("before") or ""
    to_sha = event_sha or event.get("after") or ""
    comparison = comparison or "push"
    if event_ref == f"refs/heads/{default_branch}":
        workflow = "trusted_default_branch"
    else:
        workflow = "untrusted"
elif name == "workflow_dispatch":
    try:
        to_sha = subprocess.check_output(
            ["git", "-C", checkout, "rev-parse", "HEAD"], text=True
        ).strip()
        from_sha = subprocess.check_output(
            ["git", "-C", checkout, "rev-parse", "HEAD~1"], text=True
        ).strip()
    except subprocess.CalledProcessError:
        from_sha, to_sha = "", ""
    comparison = comparison or "dispatch"
    workflow = "untrusted"
else:
    workflow = "untrusted"
    comparison = comparison or "unknown"
print(f"DERIVED_DEFAULT_BRANCH={shlex.quote(default_branch)}")
print(f"DERIVED_FROM={shlex.quote(from_sha)}")
print(f"DERIVED_TO={shlex.quote(to_sha)}")
print(f"DERIVED_EVENT_SHA={shlex.quote(event_sha or to_sha)}")
print(f"DERIVED_EVENT_REF={shlex.quote(event_ref)}")
print(f"DERIVED_WORKFLOW={shlex.quote(workflow)}")
print(f"DERIVED_EVENT={shlex.quote(name)}")
print(f"DERIVED_COMPARISON={shlex.quote(comparison)}")
PY
)"

FROM_SHA="${FROM_OVERRIDE:-$DERIVED_FROM}"
TO_SHA="${TO_OVERRIDE:-$DERIVED_TO}"
SHA_OVERRIDE=0
if [[ -n "$FROM_OVERRIDE" || -n "$TO_OVERRIDE" ]]; then
  SHA_OVERRIDE=1
fi

mkdir -p "$STORE" "$BASELINE_DIR" "$(dirname "$REPORT")"

args=(
  regression "$REPO"
  --store "$STORE"
  --name "$NAME"
  --from "$FROM_SHA"
  --to "$TO_SHA"
  --profile "$PROFILE"
  --mode "$MODE"
  --out "$REPORT"
  --baseline-dir "$BASELINE_DIR"
  --event "$DERIVED_EVENT"
  --event-sha "$DERIVED_EVENT_SHA"
  --event-ref "$DERIVED_EVENT_REF"
  --default-branch "$DERIVED_DEFAULT_BRANCH"
  --analyzer-provenance "$PROVENANCE"
  --workflow-source "$DERIVED_WORKFLOW"
)
if [[ "$SHA_OVERRIDE" == 1 ]]; then
  args+=(--sha-override)
fi
if [[ -n "$PEERS" ]]; then
  if [[ "$PEERS" == *$'\n'* ]]; then
    while IFS= read -r peer; do
      [[ -n "$peer" ]] && args+=(--peer "$peer")
    done <<< "$PEERS"
  else
    IFS=',' read -r -a peer_list <<< "$PEERS"
    for peer in "${peer_list[@]}"; do
      [[ -n "$peer" ]] && args+=(--peer "$peer")
    done
  fi
fi

set +e
"$CODEINTEL_BIN" "${args[@]}"
cli_status=$?
set -e

if [[ -f "$REPORT" ]]; then
  python3 - "$REPORT" "$PROVENANCE" "$DERIVED_COMPARISON" <<'PY'
import json, sys
path, provenance, comparison = sys.argv[1], sys.argv[2], sys.argv[3]
with open(path, encoding="utf-8") as fh:
    report = json.load(fh)
report["analyzer_provenance"] = provenance
report["comparison_target"] = comparison
with open(path, "w", encoding="utf-8") as fh:
    json.dump(report, fh, indent=2)
    fh.write("\n")
PY
fi

if [[ ! -f "$REPORT" ]]; then
  echo "regression report was not written" >&2
  echo "${cli_status:-1}" > "$STATUS_FILE"
  exit 0
fi

python3 - "$REPORT" "$SUMMARY" "$PROVENANCE" <<'PY'
import json, sys
report_path, summary_path, provenance = sys.argv[1], sys.argv[2], sys.argv[3]
with open(report_path, encoding="utf-8") as fh:
    report = json.load(fh)
lines = [
    "# Architecture regression",
    "",
    f"- mode: `{report.get('mode')}`",
    f"- from: `{report.get('from_sha')}`",
    f"- to: `{report.get('to_sha')}`",
    f"- comparison: `{report.get('comparison_target')}`",
    f"- analyzer: `{report.get('analyzer_version')}`",
    f"- provenance: `{report.get('analyzer_provenance') or provenance}`",
    f"- live coverage: `{report.get('live_coverage')}`",
    f"- live coverage reasons: {', '.join(report.get('live_coverage_reasons') or []) or 'none'}",
    f"- baseline warnings: {', '.join(report.get('baseline_warnings') or []) or 'none'}",
    f"- promotion: `{report.get('promotion')}`",
    f"- peers: {', '.join(p.get('name','') + '@' + p.get('sha','') for p in (report.get('peers') or [])) or 'none'}",
    f"- new / existing / resolved: {len(report.get('new') or [])} / {len(report.get('existing') or [])} / {len(report.get('resolved') or [])}",
    f"- unsupported checks: {', '.join(report.get('unsupported_checks') or [])}",
    "- artifact: `architecture-regression-report`",
    "",
    "## New findings",
    "",
]
new = report.get("new") or []
if not new:
    lines.append("None.")
else:
    for finding in new:
        label = "blocking" if finding.get("blocking") else "advisory"
        loc = finding.get("path") or ""
        if finding.get("line"):
            loc = f"{loc}:{finding['line']}" if loc else str(finding["line"])
        lines.append(
            f"- **{finding.get('class')}** ({label}, {finding.get('severity')}): "
            f"`{finding.get('identity')}` {loc} — {finding.get('remediation')}"
        )
text = "\n".join(lines) + "\n"
if summary_path:
    with open(summary_path, "a", encoding="utf-8") as fh:
        fh.write(text)
else:
    sys.stdout.write(text)
PY

deferred=0
if [[ "$cli_status" -ne 0 ]]; then
  deferred=$cli_status
fi
if [[ "$MODE" == "enforce" && "$PROVENANCE" != "trusted_default_branch" ]]; then
  deferred=1
fi
echo "$deferred" > "$STATUS_FILE"
exit 0
