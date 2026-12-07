#!/usr/bin/env python3
"""Check the Rust bench's stdout shape against tests/reference/bench_shape_golden.json (parity row 186).

Shape only, like bench_shape_probe.py: header, mode order, summary columns and rows. Timings and the
prof column are not compared. Runs `cargo run -p gk-cli --bin bench -- --runs 1` unless a captured
stdout file is passed. Exit 0 GREEN, 2 RED, 1 UNKNOWN (bench did not run).

Usage: python3 -I tests/reference/bench_shape_rust_check.py [captured-stdout.txt]
"""
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
GOLD = json.load(open(os.path.join(HERE, "bench_shape_golden.json")))


def run_bench():
    try:
        r = subprocess.run(["cargo", "run", "-j2", "-q", "-p", "gk-cli", "--bin", "bench", "--", "--runs", "1"],
                           cwd=REPO, capture_output=True, text=True, timeout=900)
    except (subprocess.TimeoutExpired, FileNotFoundError) as e:
        print(f"UNKNOWN: bench did not run: {e}")
        return None, None
    if r.returncode != GOLD["exit_code"]:
        print(f"RED: exit {r.returncode}, golden {GOLD['exit_code']}")
        return None, 2
    return r.stdout, None


def main():
    if len(sys.argv) > 1:
        text = open(sys.argv[1]).read()
    else:
        text, code = run_bench()
        if text is None:
            return code if code is not None else 1
    lines = text.splitlines()
    problems = []
    head = [l for l in lines if l.startswith("=== bench ")]
    if len(head) != 1 or not re.match(GOLD["header_regex"], head[0]):
        problems.append(f"header: {head!r}")
    elif int(re.match(GOLD["header_regex"], head[0]).group(1)) != GOLD["source_ms"]:
        problems.append("source_ms differs")
    modes = [m.group(1) for l in lines if (m := re.match(GOLD["mode_line_regex"], l))]
    if modes != GOLD["modes_in_order"]:
        problems.append(f"modes {modes} golden {GOLD['modes_in_order']}")
    if GOLD["summary_header"] not in lines:
        problems.append("summary header missing")
    else:
        after = lines[lines.index(GOLD["summary_header"]) + 1:]
        if not after or after[0] != GOLD["summary_columns_header"]:
            problems.append(f"summary columns: {after[:1]!r}")
        rows = [m.group(1) for l in after[1:] if (m := re.match(GOLD["summary_row_regex"], l))]
        if rows != GOLD["modes_in_order"]:
            problems.append(f"summary rows {rows}")
    if problems:
        print("RED: " + "; ".join(problems))
        return 2
    print(f"GREEN: rust bench shape matches golden ({len(modes)} modes, header, summary)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
