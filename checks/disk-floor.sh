#!/bin/sh
# Disk detector for the spare drive this plant works on.
#
# Exit 0 GREEN, 2 RED, anything else is a failed observation (UNKNOWN).
# RED when the spare drive has under FLOOR_GIB free, or the plant's own scratch tree
# is over CAP_GIB. The drive also holds swap and the host guard's /var/tmp probe, so
# the plant must never be what fills it.
set -u

DRIVE=/mnt/mishe-scratch
SCRATCH=/mnt/mishe-scratch/grainneukeln
FLOOR_GIB=60
CAP_GIB=20

is_mountpoint() {
  if command -v mountpoint >/dev/null 2>&1; then
    mountpoint -q "$1" 2>/dev/null
    return
  fi
  # Fallback without util-linux: a mountpoint has a different device than its parent.
  dev=$(stat -c %d "$1" 2>/dev/null || stat -f %d "$1" 2>/dev/null) || return 1
  pdev=$(stat -c %d "$1/.." 2>/dev/null || stat -f %d "$1/.." 2>/dev/null) || return 1
  [ -n "$dev" ] && [ "$dev" != "$pdev" ]
}

if ! is_mountpoint "$DRIVE"; then
  echo "$DRIVE is not a mountpoint" >&2
  exit 3
fi

# Available space of the drive in 1 KiB blocks (POSIX df -P: one line per filesystem).
dfout=$(df -Pk "$DRIVE" 2>/dev/null) || {
  echo "UNKNOWN: df failed for $DRIVE" >&2
  exit 3
}
avail_kib=$(printf '%s\n' "$dfout" | awk 'NR > 1 && NF >= 4 { v = $4 } END { print v }')
case $avail_kib in
  ''|*[!0-9]*)
    echo "UNKNOWN: could not read free space for $DRIVE from df" >&2
    exit 3
    ;;
esac

# Sum lstat st_size over every non-directory entry under SCRATCH, as the Python
# detector's os.walk did. Symlinks to directories count as directories, not files.
# Resolve each symlink target in the shell instead of find -xtype: -xtype fails with
# ELOOP on a cyclic symlink and turned the whole duty UNKNOWN (loops do get left in
# scratch by smoke tests; a loop is counted as a link, as os.walk counts it).
# The sum stays in bytes so the cap comparison is not blurred by the printed 2 decimals.
used_bytes=0
if [ -d "$SCRATCH" ]; then
  if ! used_bytes=$(
    { find "$SCRATCH" ! -type d -exec sh -c '
        for p; do
          if [ -L "$p" ] && [ -d "$p" ] 2>/dev/null; then continue; fi
          if ! s=$(stat -c %s "$p" 2>&1); then
            # A live build can remove an entry between find listing it and stat
            # reading it. A path that is gone now is skipped; a still-visible
            # entry that stat cannot read fails the measurement.
            if [ ! -e "$p" ] && [ ! -L "$p" ]; then continue; fi
            printf "%s\n" "$s" >&2
            exit 1
          fi
          printf "%s\n" "$s"
        done
      ' _ {} +
      printf 'find_status=%s\n' "$?"
    } | awk '
      /^find_status=/ { st = $0; next }
      { sum += $1 }
      END {
        if (st != "find_status=0") exit 3
        printf "%.0f", sum
      }'
  ); then
    echo "UNKNOWN: cannot measure $SCRATCH" >&2
    exit 3
  fi
fi

awk -v free_kib="$avail_kib" -v used_bytes="$used_bytes" -v floor="$FLOOR_GIB" -v cap="$CAP_GIB" 'BEGIN {
  free = free_kib / 1048576
  used = used_bytes / 1073741824
  printf "free=%.1fGiB floor=%d scratch=%.2fGiB cap=%d\n", free, floor, used, cap
  exit (free < floor || used > cap) ? 2 : 0
}'
