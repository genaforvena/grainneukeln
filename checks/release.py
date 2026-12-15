#!/usr/bin/env python3
"""Detector: the newest GitHub release follows remote master within six hours.

This is deliberately read-only: it never creates or moves a tag, starts a workflow,
or publishes a release. The newest release returned by ``gh release list`` is the
observation point. Exit 0 means current or inside the lag bound, 2 means stale or
diverged, and 3 means GitHub or the local clone cannot support a verdict.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

MAX_AGE_S = 6 * 60 * 60.0
SHA = re.compile(r"^[0-9a-f]{40}$")


def run(repo: Path, *args: str) -> tuple[int, str]:
    env = os.environ.copy()
    env.update(GH_PROMPT_DISABLED="1", GIT_OPTIONAL_LOCKS="0", GIT_TERMINAL_PROMPT="0")
    try:
        done = subprocess.run(args, cwd=repo, capture_output=True, text=True, timeout=45, check=False, env=env)
    except (OSError, subprocess.SubprocessError) as exc:
        return 127, str(exc)
    output = done.stdout.strip() if done.returncode == 0 else (done.stderr.strip() or done.stdout.strip())
    return done.returncode, output


def git(repo: Path, *args: str) -> tuple[int, str]:
    return run(repo, "git", "-C", str(repo), *args)


def span(seconds: float) -> str:
    return f"{seconds / 3600:.1f} h" if seconds >= 3600 else f"{seconds / 60:.0f} min"


def evaluate(repo: Path, now: float, max_age: float = MAX_AGE_S) -> tuple[int, str]:
    code, out = git(repo, "ls-remote", "origin", "refs/heads/master")
    if code != 0 or not out:
        return 3, f"release UNKNOWN: cannot read origin/master: {out[:160] or 'no such ref'}"
    head = out.split()[0]
    if not SHA.fullmatch(head):
        return 3, "release UNKNOWN: origin/master did not name a commit"
    if git(repo, "cat-file", "-e", f"{head}^{{commit}}")[0] != 0:
        return 3, f"release UNKNOWN: origin/master is {head[:8]}, absent from this clone; fetch before judging"

    code, out = run(repo, "gh", "release", "list", "--limit", "1", "--json", "tagName,publishedAt")
    if code != 0:
        return 3, f"release UNKNOWN: cannot ask GitHub for releases: {out[:160]}"
    try:
        tag = json.loads(out)[0]["tagName"]
    except (ValueError, IndexError, KeyError, TypeError) as exc:
        return 3, f"release UNKNOWN: unreadable GitHub release list: {exc}"
    code, out = run(repo, "gh", "release", "view", tag, "--json", "targetCommitish")
    if code != 0:
        return 3, f"release UNKNOWN: cannot read release {tag}: {out[:160]}"
    try:
        published = json.loads(out)["targetCommitish"]
    except (ValueError, KeyError, TypeError) as exc:
        return 3, f"release UNKNOWN: unreadable release {tag}: {exc}"
    if not SHA.fullmatch(published):
        return 3, f"release UNKNOWN: newest release {tag!r} names {published!r}, not a commit"
    if git(repo, "cat-file", "-e", f"{published}^{{commit}}")[0] != 0:
        return 3, f"release UNKNOWN: {tag} is {published[:8]}, absent from this clone; fetch before judging"
    if published == head:
        return 0, f"release GREEN: {tag} is origin/master {head[:8]}"
    if git(repo, "merge-base", "--is-ancestor", published, head)[0] != 0:
        return 2, f"release RED: {tag} ({published[:8]}) is not an ancestor of origin/master ({head[:8]})"

    code, out = git(repo, "log", f"{published}..{head}", "--format=%ct")
    if code != 0:
        return 3, f"release UNKNOWN: cannot list unreleased commits: {out[:160]}"
    times = sorted(int(value) for value in out.split() if value.isdigit())
    if not times:
        return 3, f"release UNKNOWN: {tag} and origin/master differ but no unreleased commit was found"
    age = now - times[0]
    summary = (f"{tag} ({published[:8]}); {len(times)} unreleased commit(s), "
               f"oldest {span(age)} old (limit {span(max_age)})")
    if age > max_age:
        return 2, f"release RED: {summary}"
    return 0, f"release GREEN: {summary}"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True, type=Path)
    parser.add_argument("--max-age-hours", type=float, default=MAX_AGE_S / 3600)
    args = parser.parse_args(argv)
    code, message = evaluate(args.repo, time.time(), args.max_age_hours * 3600)
    print(message)
    return code


if __name__ == "__main__":
    sys.exit(main())
