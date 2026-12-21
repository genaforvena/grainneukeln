#!/bin/sh
# Detector: is the Rust CI workflow green on a given commit?
#
# Asks GitHub (via `gh`) for the Rust workflow runs on the commit (default: HEAD) and reports the
# newest run for that exact SHA. A row in docs/parity-matrix.md is only `verified` when the commit it
# was verified on has a green Rust run, or the wall states why not.
#
# Exit status:
#   0  the newest Rust run for the commit completed with conclusion `success`   (GREEN)
#   2  the newest Rust run for the commit completed with any other conclusion where at least one
#      step actually ran (RED)
#   3  undecidable: no run for the commit yet, run still in progress, only jobs cancelled before
#      any step ran (hosted runner never acquired), `gh` missing or failing (UNKNOWN)
set -u

rev=HEAD
limit=100

usage() {
  echo "usage: rust-ci.sh [-h] [--limit LIMIT] [rev]" >&2
}

while [ $# -gt 0 ]; do
  case "$1" in
    --limit)
      if [ $# -lt 2 ]; then usage; exit 2; fi
      limit=$2
      shift 2
      ;;
    --limit=*)
      limit=${1#--limit=}
      shift
      ;;
    -h|--help)
      echo "usage: rust-ci.sh [-h] [--limit LIMIT] [rev]"
      exit 0
      ;;
    -*)
      usage
      echo "rust-ci.sh: error: unrecognized arguments: $1" >&2
      exit 2
      ;;
    *)
      if [ "$rev" != "HEAD" ] || [ "$#" -gt 1 ]; then
        : # fallthrough; flagged below
      fi
      if [ "${have_pos:-0}" -eq 1 ]; then
        usage
        echo "rust-ci.sh: error: unrecognized arguments: $1" >&2
        exit 2
      fi
      rev=$1
      have_pos=1
      shift
      ;;
  esac
done

case "$limit" in
  ''|*[!0-9-+]*)
    echo "rust-ci.sh: error: argument --limit: invalid int value: '$limit'" >&2
    exit 2
    ;;
esac
if ! printf '%s' "$limit" | grep -Eq '^[+-]?[0-9]+$'; then
  echo "rust-ci.sh: error: argument --limit: invalid int value: '$limit'" >&2
  exit 2
fi

PENDING_WINDOW_SECONDS=600

tmpdir=$(mktemp -d "${TMPDIR:-/tmp}/gk-rust-ci.XXXXXX" 2>/dev/null) || {
  echo "UNKNOWN rust-ci: cannot create a temporary directory"
  exit 3
}
trap 'rm -rf "$tmpdir"' 0

# Run a command capturing stdout; sets c_out and c_rc.
run_capture() {
  if ! command -v "$1" >/dev/null 2>&1; then
    c_rc=127
    c_out="[Errno 2] No such file or directory: '$1'"
    return
  fi
  c_out=$("$@" 2>/dev/null)
  c_rc=$?
}

# Python repr of a list of plain strings (no embedded quotes expected for gh args).
py_list() {
  printf '['
  sep=
  for arg in "$@"; do
    printf "%s'%s'" "$sep" "$arg"
    sep=', '
  done
  printf ']'
}

called_error() { # rc, args...
  crc=$1; shift
  printf "Command '%s' returned non-zero exit status %d." "$(py_list "$@")" "$crc"
}

# git_sha: sets sha; returns nonzero when the revision is unknown.
if ! command -v git >/dev/null 2>&1; then
  sha=
  gunresolved=1
else
  sha=$(git rev-parse --verify "$rev" 2>/dev/null)
  if [ $? -ne 0 ]; then gunresolved=1; else gunresolved=0; fi
fi
if [ "$gunresolved" -eq 1 ]; then
  printf "UNKNOWN rust-ci: cannot resolve revision '%s'\n" "$rev"
  exit 3
fi
sha=$(printf '%s' "$sha" | awk '{ sub(/^[ \t\r\n\f\v]+/, ""); sub(/[ \t\r\n\f\v]+$/, ""); printf "%s", $0 }')
short_sha=$(printf '%s' "$sha" | head -c 7)

# repo_slug
if ! command -v gh >/dev/null 2>&1; then
  printf "UNKNOWN rust-ci: gh run list failed for %s: [Errno 2] No such file or directory: 'gh'\n" "$short_sha"
  exit 3
fi
run_capture gh repo view --json nameWithOwner -q .nameWithOwner
if [ "$c_rc" -ne 0 ]; then
  detail=$(called_error "$c_rc" gh repo view --json nameWithOwner -q .nameWithOwner)
  printf 'UNKNOWN rust-ci: gh run list failed for %s: %s\n' "$short_sha" "$detail"
  exit 3
fi
slug=$(printf '%s' "$c_out" | awk '{ sub(/^[ \t\r\n\f\v]+/, ""); sub(/[ \t\r\n\f\v]+$/, ""); printf "%s", $0 }')

# runs: merge the commit-filtered API rows with `gh run list` rows for this SHA.
api_path="repos/$slug/actions/runs?head_sha=$sha&per_page=$limit"
run_capture gh api "$api_path" -q .workflow_runs
if [ "$c_rc" -ne 0 ]; then
  detail=$(called_error "$c_rc" gh api "$api_path" -q .workflow_runs)
  printf 'UNKNOWN rust-ci: gh run list failed for %s: %s\n' "$short_sha" "$detail"
  exit 3
fi
if [ -z "$c_out" ]; then api_json='[]'; else api_json=$c_out; fi
printf '%s' "$api_json" > "$tmpdir/api.json"

run_capture gh run list --limit "$limit" --json databaseId,name,headSha,status,conclusion,url,createdAt
if [ "$c_rc" -ne 0 ]; then
  detail=$(called_error "$c_rc" gh run list --limit "$limit" --json databaseId,name,headSha,status,conclusion,url,createdAt)
  printf 'UNKNOWN rust-ci: gh run list failed for %s: %s\n' "$short_sha" "$detail"
  exit 3
fi
if [ -z "$c_out" ]; then listed_json='[]'; else listed_json=$c_out; fi
printf '%s' "$listed_json" > "$tmpdir/listed.json"

newest=$(jq -rn --slurpfile api "$tmpdir/api.json" --slurpfile listed "$tmpdir/listed.json" --arg sha "$sha" '
  def pystr:
    if . == null then "None"
    elif . == true then "True"
    elif . == false then "False"
    elif type == "string" then .
    else tostring end;
  $api[0] as $api_rows
  | $listed[0] as $listed_rows
  | ($api_rows | map({
      headSha: .head_sha, name: .name, status: .status, conclusion: .conclusion,
      databaseId: .id, url: .html_url, createdAt: (.created_at // "")
    })) as $an
  | (reduce $an[] as $r ({}; .[($r.databaseId | tostring)] = $r)) as $m0
  | (reduce ($listed_rows[] | select(.headSha == $sha)) as $r ($m0;
      if has(($r.databaseId | tostring)) then .
      else .[($r.databaseId | tostring)] = $r end)) as $merged
  | ([ $merged[] | select(.name == "Rust") ] | sort_by(.createdAt // "") | reverse) as $kept
  | ([ $kept[] | select(.headSha == $sha) ]) as $mine
  | if ($mine | length) == 0 then "NONE"
    else ($mine[0] | [ (.databaseId | pystr), (.status | pystr), (.conclusion | pystr), (.url | pystr) ] | @tsv)
    end
') || {
  echo "UNKNOWN rust-ci: gh run list failed for $short_sha: unreadable GitHub response"
  exit 3
}

if [ "$newest" = "NONE" ]; then
  # A commit has no run for a few minutes after the push: that is PENDING (UNKNOWN with
  # the reason). Past that window a missing run is a RED, not an answer to wait on.
  git show -s --format=%ct "$sha" > "$tmpdir/ct" 2>/dev/null
  ct_rc=$?
  if [ "$ct_rc" -ne 0 ]; then
    printf 'UNKNOWN rust-ci: no Rust run found for %s and commit age unreadable\n' "$short_sha"
    exit 3
  fi
  cts=$(awk '{ sub(/^[ \t\r\n\f\v]+/, ""); sub(/[ \t\r\n\f\v]+$/, ""); printf "%s", $0 }' "$tmpdir/ct")
  now=$(date +%s.%N 2>/dev/null) || now=$(date +%s)
  age=$(awk -v now="$now" -v ct="$cts" 'BEGIN {
    if (ct !~ /^[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?$/) exit 1
    printf "%.9f", now - ct
  }') && age_ok=1 || age_ok=0
  if [ "$age_ok" -eq 0 ]; then
    printf 'UNKNOWN rust-ci: no Rust run found for %s and commit age unreadable\n' "$short_sha"
    exit 3
  fi
  age_int=$(awk -v a="$age" 'BEGIN { printf "%d", a }')
  if awk -v a="$age" -v w="$PENDING_WINDOW_SECONDS" 'BEGIN { exit !(a < w) }'; then
    printf 'UNKNOWN rust-ci: pending, no Rust run yet for %s (commit %ss old, window %ss)\n' \
      "$short_sha" "$age_int" "$PENDING_WINDOW_SECONDS"
    exit 3
  fi
  printf 'RED rust-ci: no Rust run for %s after %ss (window %ss)\n' \
    "$short_sha" "$age_int" "$PENDING_WINDOW_SECONDS"
  exit 2
fi

dbid=$(printf '%s' "$newest" | awk -F '\t' '{ print $1 }')
status=$(printf '%s' "$newest" | awk -F '\t' '{ print $2 }')
conclusion=$(printf '%s' "$newest" | awk -F '\t' '{ print $3 }')
url=$(printf '%s' "$newest" | awk -F '\t' '{ print $4 }')

if [ "$status" != "completed" ]; then
  printf 'UNKNOWN rust-ci: Rust run %s for %s is %s\n' "$dbid" "$short_sha" "$status"
  exit 3
fi
if [ "$conclusion" = "success" ]; then
  printf 'GREEN rust-ci: Rust run %s for %s succeeded\n' "$dbid" "$short_sha"
  exit 0
fi

# infra_cancelled_jobs(databaseId)
run_id=$dbid
infra=none
run_capture gh api "repos/$slug/actions/runs/$run_id/jobs?per_page=100"
if [ "$c_rc" -eq 0 ]; then
  if [ -z "$c_out" ]; then jobs_json='{}'; else jobs_json=$c_out; fi
  printf '%s' "$jobs_json" > "$tmpdir/jobs.json"
  infra=$(jq -r '
    def pystr:
      if . == null then "None"
      elif . == true then "True"
      elif . == false then "False"
      elif type == "string" then .
      else tostring end;
    (.jobs // []) as $jobs
    | [ $jobs[] | select((.conclusion != "success") and (.conclusion != "skipped")) ] as $bad
    | if ($bad | length) == 0 then "none"
      elif ([ $bad[] | select((.conclusion == "cancelled") and (((.steps // []) | length) == 0)) ] | length) == ($bad | length)
      then "cancelled:" + ([ $bad[] | (.name | pystr) ] | join(", "))
      else "none" end
  ' "$tmpdir/jobs.json" 2>/dev/null) || infra=none
fi
if [ "$infra" != "none" ]; then
  names=${infra#cancelled:}
  printf 'UNKNOWN rust-ci: Rust run %s for %s concluded %s with no step executed (%s; hosted runner never acquired); rerun: gh run rerun %s --failed\n' \
    "$dbid" "$short_sha" "$conclusion" "$names" "$dbid"
  exit 3
fi
printf 'RED rust-ci: Rust run %s for %s concluded %s: %s\n' "$dbid" "$short_sha" "$conclusion" "$url"
exit 2
