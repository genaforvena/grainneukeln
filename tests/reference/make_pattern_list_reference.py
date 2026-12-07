"""pattern list golden (oracle): the Python `amc pat list` table, byte for byte.

Owned by oracle. Run from the repository root with the venv interpreter under `-I`:

    .venv/bin/python -I tests/reference/make_pattern_list_reference.py

It captures what `SampleCutter.config_automix("amc pat list")` prints (the real CLI path) and keeps the
38 table rows (the lines that start with two spaces and a lowercase name). Writes
tests/reference/pattern_list_golden.txt. Tolerance: exact string equality per line, same order.
Never regenerate this to match a Rust output.
"""
import contextlib
import io
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "tests", "reference"))

from cutter.sample_cut_tool import SampleCutter  # noqa: E402
import make_m1_reference as m1  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "pattern_list_golden.txt")


def main():
    path, _ = m1._fixture_f1()
    cutter = SampleCutter(path, os.path.join(ROOT, "tests", "reference", "unused"))
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        cutter.config_automix("amc pat list")
    rows = [ln for ln in buf.getvalue().splitlines() if ln[:2] == "  " and ln[2:3].islower()]
    if len(rows) != 38:
        raise SystemExit(f"expected 38 table rows, got {len(rows)}")
    with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(rows) + "\n")
    print(f"wrote {OUT} ({len(rows)} rows)")


if __name__ == "__main__":
    main()
