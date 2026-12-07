"""CLI tick-line golden (oracle): the `[uxn tick i] <line>` output of the Python `main.py --uxn-ctrl`
path (parity rows 35-37: `--uxn-ticks`, `--uxn-stride`, `--uxn-start`).

Owned by oracle. Run from the repository root:

    PYTHONPATH=. .venv/bin/python tests/reference/make_uxn_cli_ticks_reference.py

(Not `-I`: isolated mode ignores PYTHONPATH and `cutter` is not importable then.)

The golden holds the printed tick lines for one clip and one flag set, parsed from stdout. Tolerance: exact
string equality of every line and of the tick index. Written before any Rust comparison; never regenerate
to match a Rust result. The Rust CLI cannot run this path yet (it refuses the default ROM's `c` band lists,
parity row 34), so this golden is the target, not yet a Rust verdict.
"""
import json
import os
import re
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
CLIP = "tests/reference/seam2_click_120bpm_22050.wav"
FLAGS = ["--uxn-ctrl", "--uxn-ticks", "4", "--uxn-stride", "3", "--uxn-start", "2"]
OUT = os.path.join(ROOT, "tests", "reference", "uxn_cli_ticks_golden.json")
TICK_RE = re.compile(r"^\[uxn tick (\d+)\] (.*)$")


def run_once(dest: str) -> list:
    proc = subprocess.run(
        [sys.executable, "main.py", *FLAGS, CLIP, dest],
        cwd=ROOT,
        env={**os.environ, "PYTHONPATH": "."},
        capture_output=True,
        text=True,
        timeout=600,
    )
    if proc.returncode != 0:
        raise SystemExit(f"main.py exited {proc.returncode}: {proc.stderr[-800:]}")
    ticks = []
    for line in proc.stdout.splitlines():
        m = TICK_RE.match(line)
        if m:
            ticks.append({"tick": int(m.group(1)), "line": m.group(2)})
    return ticks


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="uxn-cli-ticks-") as dest:
        first = run_once(dest)
        second = run_once(dest)
    if first != second:
        raise SystemExit("two Python runs disagree; the golden is not deterministic, do not write it")
    if len(first) != 4:
        raise SystemExit(f"expected 4 tick lines, got {len(first)}")
    golden = {
        "clip": CLIP,
        "flags": FLAGS,
        "tolerance": "exact string equality of each line and tick index",
        "ticks": first,
    }
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(golden, fh, indent=2, ensure_ascii=False)
        fh.write("\n")
    print(f"wrote {os.path.relpath(OUT, ROOT)} with {len(first)} ticks")


if __name__ == "__main__":
    main()
