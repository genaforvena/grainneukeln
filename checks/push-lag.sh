#!/bin/sh
# Detector: local master reaches the remote within a bounded time.
#
# A held or silent publisher leaves commits only on this host, where one disk
# failure or rewrite loses them and CI never sees them. This compares local HEAD with the remote `main`
# (a read-only `git ls-remote`) and goes RED when the oldest unpushed commit is older than --max-age.
#
# Exit status:
#   0  the remote has HEAD, or the oldest unpushed commit is younger than --max-age
#   2  the oldest unpushed commit is older than --max-age, or local and remote main have diverged
#   3  undecidable: the remote cannot be read, or its main is unknown to this clone
set -u

MAX_AGE_HOURS=0.25
max_age_hours=$MAX_AGE_HOURS
repo=
remote=origin

usage() {
  echo "usage: push-lag.sh --repo PATH [--max-age-hours HOURS]" >&2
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
      echo "usage: push-lag.sh --repo PATH [--max-age-hours HOURS]"
      exit 0
      ;;
    *)
      usage
      echo "push-lag.sh: error: unrecognized arguments: $1" >&2
      exit 2
      ;;
  esac
done

if [ -z "$repo" ]; then
  usage
  echo "push-lag.sh: error: the following arguments are required: --repo" >&2
  exit 2
fi
if ! awk -v v="$max_age_hours" 'BEGIN {
  exit !(v ~ /^[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?$/)
}'; then
  echo "push-lag.sh: error: argument --max-age-hours: invalid float value: '$max_age_hours'" >&2
  exit 2
fi

now=$(date +%s 2>/dev/null) || {
  echo "UNKNOWN: cannot read the clock"
  exit 3
}

err=$(mktemp "${TMPDIR:-/tmp}/gk-push-lag.XXXXXX" 2>/dev/null) || {
  echo "UNKNOWN: cannot create a temporary file for git stderr"
  exit 3
}
trap 'rm -f "$err"' 0

home=${HOME:-/}
if command -v timeout >/dev/null 2>&1; then
  git_cmd() {
    timeout 45 env -i HOME="$home" PATH=/usr/bin:/bin GIT_OPTIONAL_LOCKS=0 GIT_TERMINAL_PROMPT=0 \
      git -C "$repo" "$@"
  }
else
  git_cmd() {
    env -i HOME="$home" PATH=/usr/bin:/bin GIT_OPTIONAL_LOCKS=0 GIT_TERMINAL_PROMPT=0 \
      git -C "$repo" "$@"
  }
fi

strip_ws() {
  awk '
    { buf = (NR == 1 ? $0 : buf "\n" $0) }
    END {
      sub(/^[ \t\r\n\f\v]+/, "", buf)
      sub(/[ \t\r\n\f\v]+$/, "", buf)
      printf "%s", buf
    }'
}

# Run git like the Python producer: clean environment, 45 s timeout, stdout captured.
# Sets g_rc and g_msg (stdout on success; stderr, else stdout, on failure), both stripped.
git_run() {
  g_out=$(git_cmd "$@" 2>"$err")
  g_rc=$?
  if [ "$g_rc" -eq 0 ]; then
    g_msg=$(printf '%s' "$g_out" | strip_ws)
  elif [ -s "$err" ]; then
    g_msg=$(strip_ws < "$err")
  else
    g_msg=$(printf '%s' "$g_out" | strip_ws)
  fi
  : > "$err"
}

short() {
  printf '%s' "$1" | head -c "$2"
}

# 1. Local HEAD.
git_run rev-parse HEAD
head=$g_msg
if [ "$g_rc" -ne 0 ]; then
  printf 'cannot read local HEAD: %s\n' "$(short "$head" 120)"
  exit 3
fi

# 2. Remote master tip.
git_run ls-remote "$remote" refs/heads/master
if [ "$g_rc" -ne 0 ] || [ -z "$g_msg" ]; then
  detail=$(printf '%s' "$g_msg" | head -c 160)
  [ -n "$detail" ] || detail="no such ref"
  printf 'cannot read %s/master: %s\n' "$remote" "$detail"
  exit 3
fi
theirs=$(printf '%s' "$g_msg" | awk 'NR == 1 { print $1; exit }')

# 3. Already published.
if [ "$theirs" = "$head" ]; then
  printf '%s/master has HEAD %s\n' "$remote" "$(short "$head" 8)"
  exit 0
fi

# 4. Remote tip must exist in this clone.
git_run cat-file -e "$theirs^{commit}"
if [ "$g_rc" -ne 0 ]; then
  printf '%s/master is %s, which this clone does not have: fetch before judging\n' \
    "$remote" "$(short "$theirs" 8)"
  exit 3
fi

# 5. Remote tip must be an ancestor of local HEAD, else the branches diverged.
git_run merge-base --is-ancestor "$theirs" "$head"
if [ "$g_rc" -ne 0 ]; then
  printf 'local master and %s/master have diverged (remote %s, local %s)\n' \
    "$remote" "$(short "$theirs" 8)" "$(short "$head" 8)"
  exit 2
fi

# 6. Oldest unpushed commit's committer time versus the bound.
git_run log "$theirs..$head" --format=%ct
if [ "$g_rc" -ne 0 ]; then
  printf 'cannot list unpushed commits: %s\n' "$(printf '%s' "$g_msg" | head -c 160)"
  exit 3
fi

printf '%s\n' "$g_msg" | awk -v now="$now" -v limit_hours="$max_age_hours" '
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
      print "HEAD differs from the remote but no unpushed commit was found"
      exit 3
    }
    age = now - oldest
    limit = limit_hours * 3600
    printf "%d unpushed commit(s); the oldest is %s old (limit %s)\n", \
      n, span(age), span(limit)
    exit (age > limit ? 2 : 0)
  }'
