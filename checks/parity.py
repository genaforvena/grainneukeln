#!/usr/bin/env python3
"""Detector: how many parity-matrix rows are not yet `verified`.

Reads docs/parity-matrix.md (one row per capability of the Python program) and counts the rows
whose Status column is not `verified` or `dropped (owner)`. A dropped row is a recorded owner decision
(docs/rust-port.md), so it counts as settled, like `verified`. Only the oracle sets `verified`, so this duty is the
honest measure of how much of the Python program the Rust port has not yet been checked against.

Exit status:
  0  every row is `verified`
  2  one or more rows are not `verified` (the count is printed); parity is incomplete
  3  undecidable: the matrix is missing, has no rows, a row is malformed, or a status is not one
     of the allowed values
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

ALLOWED = {"todo", "ported", "verified", "owner decision pending", "dropped (owner)"}
SETTLED = {"verified", "dropped (owner)"}
COLUMNS = 6  # capability | entry point | flag/screen/key | rust location | oracle check | status


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--matrix", default=str(Path(__file__).resolve().parent.parent / "docs" / "parity-matrix.md"))
    args = ap.parse_args()

    path = Path(args.matrix)
    if not path.is_file():
        print(f"UNKNOWN: parity matrix missing at {path}")
        return 3

    total = 0
    unverified: list[str] = []
    for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.startswith("|"):
            continue
        # Markdown escapes a literal pipe inside a cell as \| (e.g. alternatives in a flag).
        cells = [c.strip().replace("\x00", "|") for c in line.strip().replace("\\|", "\x00").strip("|").split("|")]
        if cells and set("".join(cells)) <= set("-: "):
            continue  # separator row
        if cells and cells[0] == "Capability":
            continue  # header row
        if len(cells) != COLUMNS:
            print(f"UNKNOWN: {path.name}:{lineno} has {len(cells)} columns, expected {COLUMNS}")
            return 3
        status = cells[-1].strip("` ")
        if status not in ALLOWED:
            print(f"UNKNOWN: {path.name}:{lineno} status {status!r} is not one of {sorted(ALLOWED)}")
            return 3
        total += 1
        if status not in SETTLED:
            unverified.append(f"{path.name}:{lineno} {cells[0]} [{status}]")

    if total == 0:
        print(f"UNKNOWN: no parity rows found in {path}")
        return 3

    if not unverified:
        print(f"GREEN parity: all {total} rows verified")
        return 0

    print(f"RED parity: {len(unverified)} of {total} rows not verified")
    for item in unverified:
        print(f"  {item}")
    return 2


if __name__ == "__main__":
    sys.exit(main())
