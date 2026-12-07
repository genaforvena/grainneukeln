#!/usr/bin/env python3
"""Duty producer: the Rust `--pult` HTTP routes against the Python golden (oracle).

Wraps tests/reference/compare_pult_routes.py and maps its exit codes to the duty contract:
  comparator 0 (14 of 14 cases equal)        -> 0 GREEN
  comparator 1 (a field differs, no server)  -> 2 RED
  comparator 2 (no binary) or anything else  -> 3 UNKNOWN

Never narrows the comparison: the comparator and its golden are the check.
"""
import os
import subprocess
import sys

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
COMPARATOR = os.path.join(REPO, "tests", "reference", "compare_pult_routes.py")


def main() -> int:
    if not os.path.isfile(COMPARATOR):
        print(f"UNKNOWN pult-routes: missing {COMPARATOR}")
        return 3
    try:
        proc = subprocess.run(
            [sys.executable, "-I", COMPARATOR],
            capture_output=True,
            text=True,
            timeout=300,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(f"UNKNOWN pult-routes: comparator did not run: {exc}")
        return 3
    out = (proc.stdout + proc.stderr).strip()
    last = out.splitlines()[-1] if out else "(no output)"
    if proc.returncode == 0:
        print(last)
        return 0
    if proc.returncode == 1:
        print(f"RED pult-routes: {last}")
        return 2
    print(f"UNKNOWN pult-routes: comparator exit {proc.returncode}: {last}")
    return 3


if __name__ == "__main__":
    sys.exit(main())
