#!/bin/sh
# Detector: the newest GitHub release follows remote master within six hours.
#
# This is deliberately read-only: it never creates or moves a tag, starts a workflow,
# or publishes a release. The newest release returned by `gh release list` is the
# observation point. Exit 0 means current or inside the lag bound, 2 means stale or
# diverged, and 3 means GitHub or the local clone cannot support a verdict.
#
# Exit status:
#   0  newest release is origin/master, or is behind it within --max-age-hours
#   2  newest release is behind origin/master by more than --max-age-hours, or is not an ancestor
#   3  undecidable: origin/master, GitHub releases or the local clone cannot support a verdict
set -u

MAX_AGE_HOURS=6
max_age_hours=$MAX_AGE_HOURS
repo=

usage() {
  echo "usage: release.sh --repo PATH [--max-age-hours HOURS]" >&2
}

while [ $# -gt 0 ]; do
  case "$1" in
    --repo)
      if [ $# -lt 2 ]; then usage; exit 2; fi
      repo=$2
      shift 2
      ;;
    --repo=*)
      repo=${1#--repo=}
      shift
      ;;
    --max-age-hours)
      if [ $# -lt 2 ]; then usage; exit 2; fi
      max_age_hours=$2
      shift 2
      ;;
    --max-age-hours=*)
      max_age_hours=${1#--max-age-hours=}
      shift
      ;;
    -h|--help)
      echo "usage: release.sh --repo PATH [--max-age-hours HOURS]"
      exit 0
      ;;
    *)
      usage
      echo "release.sh: error: unrecognized arguments: $1" >&2
      exit 2
      ;;
  esac
done

if [ -z "$repo" ]; then
  usage
  echo "release.sh: error: the following arguments are required: --repo" >&2
  exit 2
fi
if ! awk -v v="$max_age_hours" 'BEGIN {
  exit !(v ~ /^[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?$/)
}'; then
  echo "release.sh: error: argument --max-age-hours: invalid float value: '$max_age_hours'" >&2
  exit 2
fi

now=$(date +%s.%N 2>/dev/null) || now=$(date +%s 2>/dev/null) || {
  echo "release UNKNOWN: cannot read the clock"
  exit 3
}

outf=$(mktemp "${TMPDIR:-/tmp}/gk-release.out.XXXXXX" 2>/dev/null) || {
  echo "release UNKNOWN: cannot create a temporary file for command output"
  exit 3
}
errf=$(mktemp "${TMPDIR:-/tmp}/gk-release.err.XXXXXX" 2>/dev/null) || {
  rm -f "$outf"
  echo "release UNKNOWN: cannot create a temporary file for command output"
  exit 3
}
trap 'rm -f "$outf" "$errf"' 0

strip_ws() {
  awk '
    { buf = (NR == 1 ? $0 : buf "\n" $0) }
    END {
      sub(/^[ \t\r\n\f\v]+/, "", buf)
      sub(/[ \t\r\n\f\v]+$/, "", buf)
      printf "%s", buf
    }'
}

short() {
  printf '%s' "$1" | head -c "$2"
}

sha40() {
  printf '%s' "$1" | awk 'BEGIN { rc = 1 } /^[0-9a-f]{40}$/ { rc = 0 } END { exit rc }'
}

# Run one command with cwd=$repo, the Python producer's environment overrides and a
# 45 s timeout. Sets r_rc and r_msg (stdout on success; stderr, else stdout, on failure).
run_cmd() {
  if [ ! -d "$repo" ]; then
    r_rc=127
    if [ -e "$repo" ]; then
      r_msg="[Errno 20] Not a directory: PosixPath('$repo')"
    else
      r_msg="[Errno 2] No such file or directory: PosixPath('$repo')"
    fi
    return
  fi
  if ! command -v "$1" >/dev/null 2>&1; then
    r_rc=127
    r_msg="[Errno 2] No such file or directory: '$1'"
    return
  fi
  if command -v timeout >/dev/null 2>&1; then
    (cd "$repo" && timeout 45 env GH_PROMPT_DISABLED=1 GIT_OPTIONAL_LOCKS=0 GIT_TERMINAL_PROMPT=0 "$@") \
      >"$outf" 2>"$errf"
  else
    (cd "$repo" && env GH_PROMPT_DISABLED=1 GIT_OPTIONAL_LOCKS=0 GIT_TERMINAL_PROMPT=0 "$@") \
      >"$outf" 2>"$errf"
  fi
  r_rc=$?
  if [ "$r_rc" -eq 0 ]; then
    r_msg=$(strip_ws < "$outf")
  elif [ -s "$errf" ]; then
    r_msg=$(strip_ws < "$errf")
  else
    r_msg=$(strip_ws < "$outf")
  fi
}

git_run() {
  run_cmd git -C "$repo" "$@"
}

# Emit a Python json.loads-style error location for the first non-whitespace byte.
json_bad() {
  printf '%s' "$1" | awk '
    { s = (NR == 1 ? $0 : s "\n" $0) }
    END {
      n = length(s); i = 1
      while (i <= n) {
        c = substr(s, i, 1)
        if (c != " " && c != "\t" && c != "\r" && c != "\n" && c != "\f" && c != "\v") break
        i++
      }
      if (i > n) { print "Expecting value: line 1 column 1 (char 0)"; exit }
      line = 1; col = 1
      for (j = 1; j < i; j++) {
        if (substr(s, j, 1) == "\n") { line++; col = 1 } else col++
      }
      printf "Expecting value: line %d column %d (char %d)\n", line, col, i - 1
    }'
}

# Extract a string field from JSON using jq; echoes OK:<value> or ERR:<python-ish detail>.
json_tag() {
  raw=$(printf '%s' "$1" | jq -c . 2>/dev/null) || { printf 'ERR:%s' "$(json_bad "$1")"; return; }
  kind=$(printf '%s' "$raw" | jq -r 'type' 2>/dev/null) || { printf 'ERR:%s' "$(json_bad "$1")"; return; }
  if [ "$kind" != "array" ]; then
    case "$kind" in
      object) printf 'ERR:0' ;;
      null) printf 'ERR:%s' "'NoneType' object is not subscriptable" ;;
      *) printf 'ERR:0' ;;
    esac
    return
  fi
  n=$(printf '%s' "$raw" | jq 'length' 2>/dev/null)
  if [ "$n" = "0" ]; then
    printf 'ERR:list index out of range'
    return
  fi
  first=$(printf '%s' "$raw" | jq -c '.[0]' 2>/dev/null)
  fkind=$(printf '%s' "$first" | jq -r 'type' 2>/dev/null)
  if [ "$fkind" != "object" ]; then
    printf 'ERR:%s' "'$fkind' object is not subscriptable"
    return
  fi
  if ! printf '%s' "$first" | jq -e 'has("tagName")' >/dev/null 2>&1; then
    printf 'ERR:%s' "'tagName'"
    return
  fi
  val=$(printf '%s' "$first" | jq -r '.tagName' 2>/dev/null)
  printf 'OK:%s' "$val"
}

json_target() {
  raw=$(printf '%s' "$1" | jq -c . 2>/dev/null) || { printf 'ERR:%s' "$(json_bad "$1")"; return; }
  kind=$(printf '%s' "$raw" | jq -r 'type' 2>/dev/null) || { printf 'ERR:%s' "$(json_bad "$1")"; return; }
  if [ "$kind" != "object" ]; then
    printf 'ERR:%s' "'$kind' object is not subscriptable"
    return
  fi
  if ! printf '%s' "$raw" | jq -e 'has("targetCommitish")' >/dev/null 2>&1; then
    printf 'ERR:%s' "'targetCommitish'"
    return
  fi
  val=$(printf '%s' "$raw" | jq -r '.targetCommitish' 2>/dev/null)
  printf 'OK:%s' "$val"
}

# 1. origin/master tip.
git_run ls-remote origin refs/heads/master
if [ "$r_rc" -ne 0 ] || [ -z "$r_msg" ]; then
  detail=$(short "$r_msg" 160)
  [ -n "$detail" ] || detail="no such ref"
  printf 'release UNKNOWN: cannot read origin/master: %s\n' "$detail"
  exit 3
fi
head=$(printf '%s' "$r_msg" | awk 'NR == 1 { print $1; exit }')
if ! sha40 "$head"; then
  echo "release UNKNOWN: origin/master did not name a commit"
  exit 3
fi
git_run cat-file -e "$head^{commit}"
if [ "$r_rc" -ne 0 ]; then
  printf 'release UNKNOWN: origin/master is %s, absent from this clone; fetch before judging\n' \
    "$(short "$head" 8)"
  exit 3
fi

# 2. Newest GitHub release.
run_cmd gh release list --limit 1 --json tagName,publishedAt
if [ "$r_rc" -ne 0 ]; then
  printf 'release UNKNOWN: cannot ask GitHub for releases: %s\n' "$(short "$r_msg" 160)"
  exit 3
fi
res=$(json_tag "$r_msg")
case "$res" in
  OK:*) tag=${res#OK:} ;;
  *)
    detail=${res#ERR:}
    printf 'release UNKNOWN: unreadable GitHub release list: %s\n' "$detail"
    exit 3
    ;;
esac

run_cmd gh release view "$tag" --json targetCommitish
if [ "$r_rc" -ne 0 ]; then
  printf 'release UNKNOWN: cannot read release %s: %s\n' "$tag" "$(short "$r_msg" 160)"
  exit 3
fi
res=$(json_target "$r_msg")
case "$res" in
  OK:*) published=${res#OK:} ;;
  *)
    detail=${res#ERR:}
    printf 'release UNKNOWN: unreadable release %s: %s\n' "$tag" "$detail"
    exit 3
    ;;
esac

if ! sha40 "$published"; then
  printf "release UNKNOWN: newest release '%s' names '%s', not a commit\n" "$tag" "$published"
  exit 3
fi
git_run cat-file -e "$published^{commit}"
if [ "$r_rc" -ne 0 ]; then
  printf 'release UNKNOWN: %s is %s, absent from this clone; fetch before judging\n' \
    "$tag" "$(short "$published" 8)"
  exit 3
fi

# 3. Equal, or publish-date estimate relative to origin/master.
if [ "$published" = "$head" ]; then
  printf 'release GREEN: %s is origin/master %s\n' "$tag" "$(short "$head" 8)"
  exit 0
fi

git_run merge-base --is-ancestor "$published" "$head"
if [ "$r_rc" -ne 0 ]; then
  printf 'release RED: %s (%s) is not an ancestor of origin/master (%s)\n' \
    "$tag" "$(short "$published" 8)" "$(short "$head" 8)"
  exit 2
fi

git_run log "$published..$head" --format=%ct
if [ "$r_rc" -ne 0 ]; then
  printf 'release UNKNOWN: cannot list unreleased commits: %s\n' "$(short "$r_msg" 160)"
  exit 3
fi

result=$(printf '%s\n' "$r_msg" | awk -v now="$now" -v limit_hours="$max_age_hours" \
  -v tag="$tag" -v pub="${published%"${published#????????}"}" '
  function span(seconds) {
    if (seconds >= 3600) return sprintf("%.1f h", seconds / 3600)
    return sprintf("%.0f min", seconds / 60)
  }
  /^[0-9]+$/ {
    n++
    t = $0 + 0
    if (n == 1 || t < oldest) oldest = t
  }
  END {
    if (n == 0) {
      printf "UNKNOWN: %s and origin/master differ but no unreleased commit was found\n", tag
      exit 3
    }
    age = now - oldest
    limit = limit_hours * 3600
    verdict = (age > limit ? "RED" : "GREEN")
    printf "%s: %s (%s); %d unreleased commit(s), oldest %s old (limit %s)\n", \
      verdict, tag, pub, n, span(age), span(limit)
    exit (age > limit ? 2 : 0)
  }')
status=$?
if [ "$status" -eq 3 ]; then
  printf 'release %s\n' "$result"
else
  printf 'release %s\n' "$result"
fi
exit "$status"
