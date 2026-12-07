#!/usr/bin/env python3
"""Golden for the world grind pairing table (parity row 'World grind').

scripts/grinds/world_grind.sh reads its tradition -> pattern pairing LIVE from
`scripts/world_harvest.py --patterns` (tab-separated: tradition, pattern), and falls back to the
manifest's harvest-time grid only when that table is unreadable. This generator runs that same
command and writes its output as tests/reference/world_pattern_table_golden.tsv, so a Rust port
of the pairing can be compared row for row. It asserts the table is non-empty and every row has
exactly two tab-separated fields.

usage: python3 -I tests/reference/make_world_pattern_table_reference.py
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(HERE, "world_pattern_table_golden.tsv")


def main():
    py = os.path.join(ROOT, ".venv", "bin", "python")
    res = subprocess.run(
        [py, "-I", os.path.join(ROOT, "scripts", "world_harvest.py"), "--patterns"],
        cwd=ROOT, capture_output=True, text=True, timeout=60,
    )
    assert res.returncode == 0, f"world_harvest --patterns exit {res.returncode}: {res.stderr[-300:]}"
    rows = [l for l in res.stdout.splitlines() if l]
    assert rows, "pairing table is empty"
    for l in rows:
        assert l.count("\t") == 1, f"row is not two tab-separated fields: {l!r}"
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n".join(rows) + "\n")
    print(f"wrote {os.path.relpath(OUT, ROOT)}: {len(rows)} tradition pairings", file=sys.stdout)


if __name__ == "__main__":
    main()
