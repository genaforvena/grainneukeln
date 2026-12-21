#!/bin/sh
# Detector: how many parity-matrix rows are not yet `verified`.
#
# Reads docs/parity-matrix.md (one row per capability of the Python program) and counts the rows
# whose Status column is not `verified` or `dropped (owner)`. A dropped row is a recorded owner decision
# (docs/rust-port.md), so it counts as settled, like `verified`. Only the oracle sets `verified`, so this duty is the
# honest measure of how much of the Python program the Rust port has not yet been checked against.
#
# Exit status:
#   0  every row is `verified`
#   2  one or more rows are not `verified` (the count is printed); parity is incomplete
#   3  undecidable: the matrix is missing, has no rows, a row is malformed, or a status is not one
#      of the allowed values
set -u

matrix="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)/docs/parity-matrix.md"

while [ $# -gt 0 ]; do
  case "$1" in
    --matrix)
      if [ $# -lt 2 ]; then
        echo "usage: parity.sh [--matrix PATH]" >&2
        exit 2
      fi
      matrix="$2"
      shift 2
      ;;
    --matrix=*)
      matrix="${1#--matrix=}"
      shift
      ;;
    *)
      echo "parity.sh: error: unrecognized arguments: $1" >&2
      exit 2
      ;;
  esac
done

if [ ! -f "$matrix" ]; then
  echo "UNKNOWN: parity matrix missing at $matrix"
  exit 3
fi

name="$(basename -- "$matrix")"

awk -v name="$name" -v path="$matrix" '
BEGIN { total = 0; unverified = 0; failed = 0 }
{
  line = $0
  if (substr(line, 1, 1) != "|") next
  # Markdown escapes a literal pipe inside a cell as \| (e.g. alternatives in a flag).
  gsub(/\\\|/, "\001", line)
  sub(/^\|/, "", line)
  sub(/\|[ \t\r]*$/, "", line)
  n = split(line, cells, "|")
  joined = ""
  for (i = 1; i <= n; i++) {
    c = cells[i]
    gsub(/^[ \t]+/, "", c)
    gsub(/[ \t]+$/, "", c)
    gsub(/\001/, "|", c)
    cells[i] = c
    joined = joined c
  }
  if (joined ~ /^[-: ]*$/) next
  if (cells[1] == "Capability") next
  if (n != 6) {
    printf "UNKNOWN: %s:%d has %d columns, expected 6\n", name, NR, n
    failed = 3
    exit 3
  }
  status = cells[n]
  gsub(/^[` ]+/, "", status)
  gsub(/[` ]+$/, "", status)
  if (status != "todo" && status != "ported" && status != "verified" &&
      status != "owner decision pending" && status != "dropped (owner)") {
    printf "UNKNOWN: %s:%d status %c%s%c is not one of [dropped (owner), owner decision pending, ported, todo, verified]\n", name, NR, 39, status, 39
    failed = 3
    exit 3
  }
  total++
  if (status != "verified" && status != "dropped (owner)") {
    unverified++
    unv[unverified] = sprintf("%s:%d %s [%s]", name, NR, cells[1], status)
  }
}
END {
  if (failed) exit failed
  if (total == 0) {
    printf "UNKNOWN: no parity rows found in %s\n", path
    exit 3
  }
  if (unverified == 0) {
    printf "GREEN parity: all %d rows verified\n", total
    exit 0
  }
  printf "RED parity: %d of %d rows not verified\n", unverified, total
  for (i = 1; i <= unverified; i++) printf "  %s\n", unv[i]
  exit 2
}
' "$matrix"
