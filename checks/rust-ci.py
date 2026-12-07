#!/usr/bin/env python3
"""Detector: is the Rust CI workflow green on a given commit?

Asks GitHub (via `gh`) for the Rust workflow runs on the commit (default: HEAD) and reports the
newest run for that exact SHA. A row in docs/parity-matrix.md is only `verified` when the commit it
was verified on has a green Rust run, or the wall states why not.

Exit status:
  0  the newest Rust run for the commit completed with conclusion `success`   (GREEN)
  2  the newest Rust run for the commit completed with any other conclusion    (RED)
  3  undecidable: no run for the commit yet, run still in progress, `gh` missing or failing (UNKNOWN)
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys


def git_sha(rev: str) -> str:
    out = subprocess.run(["git", "rev-parse", "--verify", rev], capture_output=True, text=True, check=True)
    return out.stdout.strip()


def runs(limit: int) -> list[dict]:
    out = subprocess.run(
        [
            "gh", "run", "list", "--workflow", "Rust", "--limit", str(limit),
            "--json", "headSha,status,conclusion,databaseId,createdAt,url",
        ],
        capture_output=True, text=True, check=True,
    )
    return json.loads(out.stdout or "[]")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("rev", nargs="?", default="HEAD", help="commit to check (default HEAD)")
    ap.add_argument("--limit", type=int, default=50, help="how many recent Rust runs to scan")
    args = ap.parse_args()

    try:
        sha = git_sha(args.rev)
    except subprocess.CalledProcessError:
        print(f"UNKNOWN rust-ci: cannot resolve revision {args.rev!r}")
        return 3
    try:
        found = runs(args.limit)
    except (OSError, subprocess.CalledProcessError) as exc:
        print(f"UNKNOWN rust-ci: gh run list failed for {sha[:7]}: {exc}")
        return 3

    mine = [r for r in found if r.get("headSha") == sha]
    if not mine:
        print(f"UNKNOWN rust-ci: no Rust run found for {sha[:7]} in the last {args.limit} runs")
        return 3
    newest = mine[0]  # gh lists newest first
    if newest.get("status") != "completed":
        print(f"UNKNOWN rust-ci: Rust run {newest.get('databaseId')} for {sha[:7]} is {newest.get('status')}")
        return 3
    conclusion = newest.get("conclusion")
    if conclusion == "success":
        print(f"GREEN rust-ci: Rust run {newest.get('databaseId')} for {sha[:7]} succeeded")
        return 0
    print(f"RED rust-ci: Rust run {newest.get('databaseId')} for {sha[:7]} concluded {conclusion}: {newest.get('url')}")
    return 2


if __name__ == "__main__":
    sys.exit(main())
