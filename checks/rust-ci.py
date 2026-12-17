#!/usr/bin/env python3
"""Detector: is the Rust CI workflow green on a given commit?

Asks GitHub (via `gh`) for the Rust workflow runs on the commit (default: HEAD) and reports the
newest run for that exact SHA. A row in docs/parity-matrix.md is only `verified` when the commit it
was verified on has a green Rust run, or the wall states why not.

Exit status:
  0  the newest Rust run for the commit completed with conclusion `success`   (GREEN)
  2  the newest Rust run for the commit completed with any other conclusion where at least one
     step actually ran (RED)
  3  undecidable: no run for the commit yet, run still in progress, only jobs cancelled before
     any step ran (hosted runner never acquired), `gh` missing or failing (UNKNOWN)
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
    # Ask GitHub for the runs of this exact commit, then merge `gh run list` recent runs
    # filtered locally: the REST head_sha index has been observed to omit a run that is still
    # queued (0b5b377 run 50089273435, 2026-12-17 15:55Z), which made a present queued run read
    # as "no Rust run" RED. A window alone misses bursts, so both sources are combined.
    out = subprocess.run(
        [
            "gh", "api",
            f"repos/{repo_slug()}/actions/runs?head_sha={sha}&per_page={per_page}",
            "-q", ".workflow_runs",
        ],
        capture_output=True, text=True, check=True,
    )
    rows = json.loads(out.stdout or "[]")
    merged: dict[int, dict] = {}
    for r in rows:
        merged[r.get("id")] = {
            "headSha": r.get("head_sha"),
            "name": r.get("name"),
            "status": r.get("status"),
            "conclusion": r.get("conclusion"),
            "databaseId": r.get("id"),
            "url": r.get("html_url"),
            "createdAt": r.get("created_at") or "",
        }
    listed = subprocess.run(
        [
            "gh", "run", "list", "--limit", str(per_page), "--json",
            "databaseId,name,headSha,status,conclusion,url,createdAt",
        ],
        capture_output=True, text=True, check=True,
    )
    for r in json.loads(listed.stdout or "[]"):
        if r.get("headSha") != sha:
            continue
        merged.setdefault(r["databaseId"], r)
    # Keep only the Rust workflow (CI runs on the same commit are not the verdict).
    kept = [r for r in merged.values() if r.get("name") == "Rust"]
    kept.sort(key=lambda r: r.get("createdAt") or "", reverse=True)  # newest first
    return kept


def infra_cancelled_jobs(run_id: int) -> list[str] | None:
    """Job names if the run's only non-success jobs were cancelled before any step ran.

    GitHub leaves a hosted-runner capacity timeout as `conclusion: cancelled` with no runner and
    zero steps; the run itself then reports `failure`. No check executed, so that is not a code
    verdict. Returns None when any non-success job actually ran (a real failure) or the query fails.
    """
    try:
        out = subprocess.run(
            ["gh", "api", f"repos/{repo_slug()}/actions/runs/{run_id}/jobs?per_page=100"],
            capture_output=True, text=True, check=True,
        )
        rows = json.loads(out.stdout or "{}").get("jobs") or []
    except (OSError, ValueError, subprocess.CalledProcessError):
        return None
    bad = [j for j in rows if j.get("conclusion") not in ("success", "skipped")]
    if not bad:
        return None
    if all(j.get("conclusion") == "cancelled" and not (j.get("steps") or []) for j in bad):
        return [str(j.get("name")) for j in bad]
    return None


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
    infra = infra_cancelled_jobs(int(newest.get("databaseId")))
    if infra is not None:
        print(
            f"UNKNOWN rust-ci: Rust run {newest.get('databaseId')} for {sha[:7]} concluded {conclusion} "
            f"with no step executed ({', '.join(infra)}; hosted runner never acquired); "
            f"rerun: gh run rerun {newest.get('databaseId')} --failed"
        )
        return 3
    print(f"RED rust-ci: Rust run {newest.get('databaseId')} for {sha[:7]} concluded {conclusion}: {newest.get('url')}")
    return 2


if __name__ == "__main__":
    sys.exit(main())
