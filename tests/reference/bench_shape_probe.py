#!/usr/bin/env python3
"""Compare the output shape of scripts/bench.py with tests/reference/bench_shape_golden.json.

Shape only: timings and the cProfile table are ignored. Runs the Python bench once per mode into a
temp directory (not the repo). Exit 0 GREEN, 2 RED (shape differs), 1 UNKNOWN (bench did not run).

Usage: python3 -I tests/reference/bench_shape_probe.py [path/to/python-with-deps]
"""
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
GOLD = json.load(open(os.path.join(HERE, "bench_shape_golden.json")))


def main():
    py = sys.argv[1] if len(sys.argv) > 1 else os.path.join(REPO, ".venv", "bin", "python")
    if not os.path.exists(py):
        print(f"UNKNOWN: no interpreter at {py}")
        return 1
    out = tempfile.mkdtemp(prefix="bench-shape-")
    env = dict(os.environ, PYTHONPATH=REPO)
    try:
        r = subprocess.run([py, os.path.join(REPO, "scripts", "bench.py"), "--runs", "1",
                            "--top", "1", "--out", out],
                           cwd=REPO, env=env, capture_output=True, text=True, timeout=600)
    except subprocess.TimeoutExpired:
        print("UNKNOWN: bench timed out")
        return 1
    problems = []
    if r.returncode != GOLD["exit_code"]:
        problems.append(f"exit {r.returncode}, golden {GOLD['exit_code']}")
    lines = r.stdout.splitlines()
    # bench prints a blank line then the header; drop blanks and cProfile lines before checking
    head = [l for l in lines if re.match(r"^=== bench ", l)]
    if len(head) != 1 or not re.match(GOLD["header_regex"], head[0]):
        problems.append(f"header: {head!r}")
    elif int(re.match(GOLD["header_regex"], head[0]).group(1)) != GOLD["source_ms"]:
        problems.append("source_ms differs")
    modes = []
    for l in lines:
        m = re.match(GOLD["mode_line_regex"], l)
        if m:
            modes.append(m.group(1))
            if not os.path.exists(os.path.join(out, f"{m.group(1)}.prof")):
                problems.append(f"missing prof for {m.group(1)}")
    if modes != GOLD["modes_in_order"]:
        problems.append(f"modes {modes} golden {GOLD['modes_in_order']}")
    if GOLD["summary_header"] not in lines:
        problems.append("summary header missing")
    idx = lines.index(GOLD["summary_header"]) if GOLD["summary_header"] in lines else len(lines)
    after = lines[idx + 1:]
    if not after or after[0] != GOLD["summary_columns_header"]:
        problems.append(f"summary columns: {after[:1]!r}")
    rows = [re.match(GOLD["summary_row_regex"], l).group(1) for l in after[1:]
            if re.match(GOLD["summary_row_regex"], l)]
    if rows != GOLD["modes_in_order"]:
        problems.append(f"summary rows {rows}")
    if problems:
        print("RED: " + "; ".join(problems))
        return 2
    print(f"GREEN: bench shape matches golden ({len(modes)} modes, header, summary)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
