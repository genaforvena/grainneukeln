#!/bin/sh
# Fail if any Mach-O in a bundle requires a macOS newer than TARGET.
#
# Usage: sh verify_macos_min.sh <bundle-dir> <target e.g. 10.13>
#
# grainneukeln ships to a friend on macOS 10.13.6 (High Sierra). setup-python/pip pull *binary*
# wheels whose embedded dylibs carry their own minimum-OS load command (LC_VERSION_MIN_MACOSX or
# LC_BUILD_VERSION/minos); MACOSX_DEPLOYMENT_TARGET only governs what we compile from source, not
# prebuilt wheels or the bundled ffmpeg. This gate reads the actual load command from every Mach-O
# and refuses the build if even one needs newer than the target — turning "crashes on High Sierra"
# into a red build that names the exact offending file, so we can pin an older wheel or ffmpeg.
#
# Parsed per LOAD COMMAND BLOCK, never by scanning the whole text for a number: `otool -l` is full
# of unrelated `version` lines (LC_LOAD_DYLIB's current/compatibility versions are dylib versions).
# Only LC_BUILD_VERSION's `minos` (for the MACOS platform, or when no platform line is present) and
# LC_VERSION_MIN_MACOSX's `version` answer "minimum macOS". Zero Mach-O files is a FAIL, never OK.
set -u

if [ "$#" -ne 2 ]; then
  echo "usage: verify_macos_min.sh <bundle-dir> <target e.g. 10.13>" >&2
  exit 2
fi

bundle=$1
target=$2
tmaj=${target%%.*}
trest=${target#*.}
tmin=${trest%%.*}
case $tmaj$tmin in
  ''|*[!0-9]*) echo "usage: verify_macos_min.sh <bundle-dir> <target e.g. 10.13>" >&2; exit 2 ;;
esac

# Print "major minor" for every minimum-OS load command in one tool's output; nothing if none.
parse_versions() {
  awk '
    function emit() {
      if (name == "LC_BUILD_VERSION" && has_minos && (!has_platform || platform_macos))
        print minos_maj, minos_min
      else if (name == "LC_VERSION_MIN_MACOSX" && has_ver)
        print ver_maj, ver_min
    }
    function reset() {
      name = ""; has_minos = 0; has_ver = 0
      has_platform = 0; platform_macos = 0
      minos_maj = 0; minos_min = 0; ver_maj = 0; ver_min = 0
    }
    BEGIN { in_block = 0; reset() }
    /^Load command [0-9]+/ {
      if (in_block) emit()
      in_block = 1
      reset()
      next
    }
    {
      if (!in_block) next
      if ($1 == "cmd" && NF >= 2) { name = $2; next }
      if ($1 == "platform" && NF >= 2) {
        has_platform = 1
        if ($2 == "MACOS" || $2 == "1") platform_macos = 1
        next
      }
      if ($1 == "minos" && NF >= 2) {
        split($2, a, ".")
        minos_maj = a[1] + 0; minos_min = a[2] + 0; has_minos = 1
        next
      }
      if ($1 == "version" && NF >= 2) {
        split($2, a, ".")
        ver_maj = a[1] + 0; ver_min = a[2] + 0; has_ver = 1
        next
      }
    }
    END { if (in_block) emit() }
  ' "$1"
}

# Print "major minor" of the highest minimum-OS in one Mach-O, or nothing if no tool answers.
min_macos() {
  file=$1
  for tool in otool vtool; do
    command -v "$tool" >/dev/null 2>&1 || continue
    if [ "$tool" = otool ]; then
      "$tool" -l "$file" >"$work/tool.out" 2>/dev/null
    else
      "$tool" -show-build "$file" >"$work/tool.out" 2>/dev/null
    fi
    versions=$(parse_versions "$work/tool.out")
    [ -n "$versions" ] || continue
    printf '%s\n' "$versions" | awk '
      NR == 1 || $1 > maj || ($1 == maj && $2 > min) { maj = $1; min = $2 }
      END { if (NR > 0) print maj, min }'
    return 0
  done
  return 0
}

is_macho() {
  magic=$(od -An -tx1 -N4 "$1" 2>/dev/null | tr -d ' \n')
  case $magic in
    cffaedfe|cefaedfe|feedfacf|feedface|cafebabe|bebafeca) return 0 ;;
    *) return 1 ;;
  esac
}

work=$(mktemp -d "${TMPDIR:-/tmp}/verify_macos_min_XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT INT TERM

# Collect candidate files first (a plain walk, regular non-symlink files only).
find "$bundle" -type f ! -type l -print >"$work/files" 2>/dev/null || true

checked=0
: >"$work/bad"
while IFS= read -r f; do
  is_macho "$f" || continue
  checked=$((checked + 1))
  v=$(min_macos "$f")
  [ -n "$v" ] || continue
  set -- $v
  if [ "$1" -gt "$tmaj" ] || { [ "$1" -eq "$tmaj" ] && [ "$2" -gt "$tmin" ]; }; then
    rel=${f#"$bundle"/}
    printf '%s %s %s\n' "$1" "$2" "$rel" >>"$work/bad"
  fi
done <"$work/files"

if [ -s "$work/bad" ]; then
  total=$(wc -l <"$work/bad" | tr -d ' ')
  printf 'FAIL: %s component(s) require macOS newer than %s.%s:\n' "$total" "$tmaj" "$tmin"
  sort -k1,1nr -k2,2nr "$work/bad" | while read -r maj min rel; do
    printf '  needs %d.%-3d %s\n' "$maj" "$min" "$rel"
  done
  exit 1
fi
if [ "$checked" -eq 0 ]; then
  printf 'FAIL: no Mach-O files found under %s — nothing was checked.\n' "$bundle"
  exit 1
fi
printf 'OK: all %d Mach-O components support macOS %s.%s or older.\n' "$checked" "$tmaj" "$tmin"
