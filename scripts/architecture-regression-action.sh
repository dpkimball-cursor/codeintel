#!/usr/bin/env bash
# Invoke codeintel regression, write GITHUB_STEP_SUMMARY, and leave the JSON
# report for artifact upload. Enforce exit is deferred to the caller so upload
# happens first. Trusted event context comes from the workflow environment.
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
REPORT="${INPUT_REPORT:-${RUNNER_TEMP:-/tmp}/architecture-regression-report.json}"
SUMMARY="${GITHUB_STEP_SUMMARY:-}"
EVENT_PATH="${GITHUB_EVENT_PATH:-}"
EVENT_NAME="${GITHUB_EVENT_NAME:-}"
EVENT_SHA="${GITHUB_SHA:-}"
EVENT_REF="${GITHUB_REF:-}"

if [[ -z "$NAME" ]]; then
  NAME="$(basename "$(cd "$REPO" && pwd)")"
fi

if [[ -z "$EVENT_PATH" || ! -f "$EVENT_PATH" ]]; then
  echo "GITHUB_EVENT_PATH is required to derive trusted event context" >&2
  exit 1
fi

eval "$(
  EVENT_PATH="$EVENT_PATH" EVENT_NAME="$EVENT_NAME" EVENT_SHA="$EVENT_SHA" EVENT_REF="$EVENT_REF" \
    python3 - <<'PY'
import json, os, shlex
path = os.environ["EVENT_PATH"]
with open(path, encoding="utf-8") as fh:
    event = json.load(fh)
name = os.environ.get("EVENT_NAME", "")
repo = event.get("repository") or {}
default_branch = repo.get("default_branch") or "master"
from_sha = ""
to_sha = ""
event_sha = os.environ.get("EVENT_SHA", "")
event_ref = os.environ.get("EVENT_REF", "")
if name == "pull_request":
    pr = event.get("pull_request") or {}
    from_sha = ((pr.get("base") or {}).get("sha")) or ""
    to_sha = ((pr.get("head") or {}).get("sha")) or event_sha
    provenance = "untrusted_pr"
    workflow = "pull_request"
elif name == "push":
    from_sha = event.get("before") or ""
    to_sha = event.get("after") or event_sha
    if event_ref == f"refs/heads/{default_branch}":
        provenance = "trusted_default_branch"
        workflow = "trusted_default_branch"
    else:
        provenance = "untrusted_pr"
        workflow = "untrusted"
else:
    provenance = "untrusted_pr"
    workflow = "untrusted"
print(f"DERIVED_DEFAULT_BRANCH={shlex.quote(default_branch)}")
print(f"DERIVED_FROM={shlex.quote(from_sha)}")
print(f"DERIVED_TO={shlex.quote(to_sha)}")
print(f"DERIVED_EVENT_SHA={shlex.quote(event_sha or to_sha)}")
print(f"DERIVED_EVENT_REF={shlex.quote(event_ref)}")
print(f"DERIVED_PROVENANCE={shlex.quote(provenance)}")
print(f"DERIVED_WORKFLOW={shlex.quote(workflow)}")
print(f"DERIVED_EVENT={shlex.quote(name)}")
PY
)"

FROM_SHA="${FROM_OVERRIDE:-$DERIVED_FROM}"
TO_SHA="${TO_OVERRIDE:-$DERIVED_TO}"
SHA_OVERRIDE=0
if [[ -n "$FROM_OVERRIDE" && "$FROM_OVERRIDE" != "$DERIVED_FROM" ]]; then
  SHA_OVERRIDE=1
fi
if [[ -n "$TO_OVERRIDE" && "$TO_OVERRIDE" != "$DERIVED_TO" ]]; then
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
  --analyzer-provenance "$DERIVED_PROVENANCE"
  --workflow-source "$DERIVED_WORKFLOW"
)
if [[ "$SHA_OVERRIDE" == 1 ]]; then
  args+=(--sha-override)
fi
if [[ -n "$PEERS" ]]; then
  IFS=',' read -r -a peer_list <<< "$PEERS"
  for peer in "${peer_list[@]}"; do
    [[ -n "$peer" ]] && args+=(--peer "$peer")
  done
fi

set +e
"$CODEINTEL_BIN" "${args[@]}"
cli_status=$?
set -e

if [[ ! -f "$REPORT" ]]; then
  echo "regression report was not written" >&2
  exit 1
fi

python3 - "$REPORT" "$SUMMARY" "$DERIVED_PROVENANCE" <<'PY'
import json, os, sys
report_path, summary_path, provenance = sys.argv[1], sys.argv[2], sys.argv[3]
with open(report_path, encoding="utf-8") as fh:
    report = json.load(fh)
lines = [
    "# Architecture regression",
    "",
    f"- mode: `{report.get('mode')}`",
    f"- from: `{report.get('from_sha')}`",
    f"- to: `{report.get('to_sha')}`",
    f"- analyzer: `{report.get('analyzer_version')}`",
    f"- provenance: `{provenance}`",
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

enforce_failed=0
if [[ "$MODE" == "enforce" ]]; then
  set +e
  python3 - "$REPORT" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as fh:
    report = json.load(fh)
failed = report.get("live_coverage") != "complete" or any(
    f.get("blocking") for f in (report.get("new") or [])
)
sys.exit(1 if failed else 0)
PY
  enforce_failed=$?
  set -e
fi

status_file="${INPUT_STATUS_FILE:-${RUNNER_TEMP:-/tmp}/architecture-regression-status}"
if [[ "$cli_status" -ne 0 && "$MODE" != "enforce" ]]; then
  echo "$cli_status" > "$status_file"
  exit "$cli_status"
fi
if [[ "$enforce_failed" -ne 0 ]]; then
  echo 1 > "$status_file"
  exit 0
fi
echo 0 > "$status_file"
exit 0
