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


PENDING_WINDOW_SECONDS = 600


def commit_age_seconds(sha: str) -> float | None:
    """Seconds since the commit's committer time, or None if git cannot say."""
    try:
        out = subprocess.run(["git", "show", "-s", "--format=%ct", sha], capture_output=True, text=True, check=True)
        import time
        return time.time() - float(out.stdout.strip())
    except (OSError, ValueError, subprocess.CalledProcessError):
        return None


def repo_slug() -> str:
    out = subprocess.run(
        ["gh", "repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"],
        capture_output=True, text=True, check=True,
    )
    return out.stdout.strip()


def runs(sha: str, per_page: int) -> list[dict]:
    # Ask GitHub for the runs of this exact commit. A window of the newest N runs
    # misses a commit once a burst of pushes (or other workflows) fills it; the
    # head_sha filter does not depend on how crowded the list is.
    out = subprocess.run(
        [
            "gh", "api",
            f"repos/{repo_slug()}/actions/runs?head_sha={sha}&per_page={per_page}",
            "-q", ".workflow_runs",
        ],
        capture_output=True, text=True, check=True,
    )
    rows = json.loads(out.stdout or "[]")
    # Keep only the Rust workflow (CI runs on the same commit are not the verdict).
    rows = [r for r in rows if r.get("name") == "Rust"]
    rows.sort(key=lambda r: r.get("created_at") or "", reverse=True)  # newest first
    return [
        {
            "headSha": r.get("head_sha"),
            "status": r.get("status"),
            "conclusion": r.get("conclusion"),
            "databaseId": r.get("id"),
            "url": r.get("html_url"),
        }
        for r in rows
    ]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("rev", nargs="?", default="HEAD", help="commit to check (default HEAD)")
    ap.add_argument("--limit", type=int, default=100, help="runs per page fetched for the commit (default 100)")
    args = ap.parse_args()

    try:
        sha = git_sha(args.rev)
    except subprocess.CalledProcessError:
        print(f"UNKNOWN rust-ci: cannot resolve revision {args.rev!r}")
        return 3
    try:
        found = runs(sha, args.limit)
    except (OSError, subprocess.CalledProcessError) as exc:
        print(f"UNKNOWN rust-ci: gh run list failed for {sha[:7]}: {exc}")
        return 3

    mine = [r for r in found if r.get("headSha") == sha]
    if not mine:
        # A commit has no run for a few minutes after the push: that is PENDING (UNKNOWN with
        # the reason). Past that window a missing run is a RED, not an answer to wait on.
        age = commit_age_seconds(sha)
        if age is None:
            print(f"UNKNOWN rust-ci: no Rust run found for {sha[:7]} and commit age unreadable")
            return 3
        if age < PENDING_WINDOW_SECONDS:
            print(f"UNKNOWN rust-ci: pending, no Rust run yet for {sha[:7]} (commit {int(age)}s old, window {PENDING_WINDOW_SECONDS}s)")
            return 3
        print(f"RED rust-ci: no Rust run for {sha[:7]} after {int(age)}s (window {PENDING_WINDOW_SECONDS}s)")
        return 2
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
