#!/bin/sh
# Detector: the repository stays presentable.
#
# RED when, at the repository root, a tracked file is not on the allowlist, an untracked file is not
# ignored, or when anything tracked anywhere is a log, profile, backup or over 5 MB. The legacy Python
# root modules are allowed only until the port retires them (LEGACY_ROOT): the list shrinks, it is never
# widened to make a run pass; new work goes under crates/, scripts/, docs/, tools/ or tests/.
#
# Exit 0 GREEN, 2 RED (the offenders are printed), 3 undecidable (git unreadable).
set -u

ROOT_OK=".gitignore AGENTS.md Cargo.lock Cargo.toml Dockerfile LICENSE README.md duties.json \
constraints-ci.txt constraints-macos.txt grainneukeln.spec main.py requirements.txt run.sh \
run_docker.sh run_tui.sh run_with_params.sh rust-toolchain.toml .gitattributes \
THIRD-PARTY-NOTICES.txt"
LEGACY_ROOT="utils.py rthook_ffmpeg.py"
MAX_BYTES=5242880

usage() {
  echo "usage: repo-tidy.sh --repo PATH" >&2
}

repo=
repo_given=0
while [ $# -gt 0 ]; do
  case "$1" in
    --repo)
      if [ $# -lt 2 ]; then usage; exit 2; fi
      repo=$2
      repo_given=1
      shift 2
      ;;
    --repo=*)
      repo=${1#--repo=}
      repo_given=1
      shift
      ;;
    -h|--help)
      echo "usage: repo-tidy.sh --repo PATH"
      exit 0
      ;;
    *)
      usage
      echo "repo-tidy.sh: error: unrecognized arguments: $1" >&2
      exit 2
      ;;
  esac
done

if [ "$repo_given" -ne 1 ]; then
  usage
  echo "repo-tidy.sh: error: the following arguments are required: --repo" >&2
  exit 2
fi
[ -n "$repo" ] || repo=.

work=$(mktemp -d "${TMPDIR:-/tmp}/gk-repo-tidy.XXXXXX" 2>/dev/null) || {
  echo "cannot read git state"
  exit 3
}
trap 'rm -rf "$work"' 0 1 2 3 15

home=${HOME:-/}
if command -v timeout >/dev/null 2>&1; then
  git_cmd() {
    timeout 60 env -i HOME="$home" PATH=/usr/bin:/bin GIT_OPTIONAL_LOCKS=0 \
      git -C "$repo" "$@"
  }
else
  git_cmd() {
    env -i HOME="$home" PATH=/usr/bin:/bin GIT_OPTIONAL_LOCKS=0 \
      git -C "$repo" "$@"
  }
fi

if ! git_cmd ls-files > "$work/tracked" 2>/dev/null; then
  echo "cannot read git state"
  exit 3
fi
if ! git_cmd ls-files --others --exclude-standard > "$work/untracked" 2>/dev/null; then
  echo "cannot read git state"
  exit 3
fi

bad=0
legacy=0
violations=$work/violations
: > "$violations"

add_bad() {
  bad=$((bad + 1))
  printf '%s\n' "$1" >> "$violations"
}

while IFS= read -r f || [ -n "$f" ]; do
  [ -n "$f" ] || continue
  case $f in
    */*) ;;
    *)
      allowed=0
      for name in $ROOT_OK; do
        [ "$f" = "$name" ] && { allowed=1; break; }
      done
      if [ "$allowed" -eq 0 ]; then
        for name in $LEGACY_ROOT; do
          [ "$f" = "$name" ] && { allowed=1; break; }
        done
      fi
      if [ "$allowed" -eq 0 ]; then
        add_bad "tracked file at the root not on the allowlist: $f"
      fi
      for name in $LEGACY_ROOT; do
        [ "$f" = "$name" ] && legacy=$((legacy + 1))
      done
      ;;
  esac
  case $f in
    *.log|*.prof|*.bak|*.orig|*.rej|*.swp|*.tmp|*.pyc)
      add_bad "tracked log/profile/backup file: $f"
      ;;
  esac
  path=$repo/$f
  if [ -f "$path" ]; then
    size=$(stat -L -c %s "$path" 2>/dev/null || stat -L -f %z "$path" 2>/dev/null) || size=
    case $size in
      ''|*[!0-9]*) ;;
      *)
        if [ "$size" -gt "$MAX_BYTES" ]; then
          add_bad "tracked file over 5 MB: $f ($((size / 1048576)) MB)"
        fi
        ;;
    esac
  fi
done < "$work/tracked"

while IFS= read -r f || [ -n "$f" ]; do
  [ -n "$f" ] || continue
  case $f in
    */*) ;;
    *)
      add_bad "untracked file at the root (commit it under the right directory or ignore it): $f"
      ;;
  esac
done < "$work/untracked"

printf '%d tidy problem(s); legacy root modules still present: %d\n' "$bad" "$legacy"
if [ "$bad" -gt 0 ]; then
  head -n 30 "$violations"
  exit 2
fi
exit 0
