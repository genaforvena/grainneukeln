#!/usr/bin/env python3
"""Duty: the L2 "no behaviour change" pin (tests/l2_pin_check.py) against the shared release gk.

Exit 0 GREEN: every pinned recipe renders the golden WAV bytes.
Exit 2 RED: a recipe differs from the golden (a behaviour change; never edit the golden to pass).
Exit 3 UNKNOWN: no gk binary, a binary older than the last commit that touched the Rust sources
(so the check would test stale bytes), or the pin check itself failed to run.
"""
import argparse
import os
import subprocess
import sys


def last_source_commit_time(repo):
    # Unix time of the last commit touching compiled Rust code or the manifests; None if git fails.
    # Tests and benches are excluded: they are not linked into gk, so a test-only commit must not mark
    # the release binary stale (it did on 86f31b9 and cost a wake to a false UNKNOWN).
    try:
        out = subprocess.run(
            ["git", "-C", repo, "log", "-1", "--format=%ct", "--",
             "crates/*/src", "crates/*/src/**", "crates/*/build.rs",
             "Cargo.toml", "Cargo.lock"],
            capture_output=True, text=True, timeout=30, check=True,
        ).stdout.strip()
        return int(out) if out else None
    except (subprocess.SubprocessError, ValueError, OSError):
        return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    ap.add_argument("--gk", default=None, help="release gk; default $CARGO_TARGET_DIR or the shared target")
    args = ap.parse_args()
    repo = os.path.abspath(args.repo)

    target = os.environ.get("CARGO_TARGET_DIR", "/mnt/mishe-scratch/grainneukeln/target")
    gk = args.gk or os.path.join(target, "release", "gk")
    if not os.path.isfile(gk) or not os.access(gk, os.X_OK):
        print(f"UNKNOWN l2-pin: no executable gk at {gk} (build the release first)")
        return 3

    src_time = last_source_commit_time(repo)
    gk_time = int(os.path.getmtime(gk))
    if src_time is None:
        print("UNKNOWN l2-pin: cannot read the last source commit time from git")
        return 3
    if gk_time < src_time:
        print(f"UNKNOWN l2-pin: {gk} is older than the last Rust source commit; rebuild the release first")
        return 3

    proc = subprocess.run(
        [sys.executable, "-I", os.path.join(repo, "tests", "l2_pin_check.py"), "--gk", gk],
        capture_output=True, text=True, timeout=600,
    )
    tail = (proc.stdout + proc.stderr).strip().splitlines()[-3:]
    for line in tail:
        print(line)
    if proc.returncode == 0:
        print("GREEN l2-pin")
        return 0
    if proc.returncode == 2:
        print("RED l2-pin: a pinned recipe differs from tests/reference/l2_pin_golden.json")
        return 2
    print(f"UNKNOWN l2-pin: pin check exited {proc.returncode}")
    return 3


if __name__ == "__main__":
    sys.exit(main())
