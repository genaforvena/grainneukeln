#!/usr/bin/env python3
"""Detector: the repository stays presentable.

RED when, at the repository root, a tracked file is not on the allowlist, an untracked file is not
ignored, or when anything tracked anywhere is a log, profile, backup or over 5 MB. The legacy Python
root modules are allowed only until the port retires them (LEGACY_ROOT): the list shrinks, it is never
widened to make a run pass; new work goes under crates/, scripts/, docs/, tools/ or tests/.

Exit 0 GREEN, 2 RED (the offenders are printed), 3 undecidable (git unreadable).
"""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

ROOT_OK = {
    ".gitignore", "AGENTS.md", "Cargo.lock", "Cargo.toml", "Dockerfile", "LICENSE", "README.md",
    "duties.json", "constraints-ci.txt", "constraints-macos.txt", "grainneukeln.spec", "main.py",
    "requirements.txt", "run.sh", "run_docker.sh", "run_tui.sh", "run_with_params.sh",
    "rust-toolchain.toml",  # rustup and CI read the pinned toolchain from the root; it cannot move
    ".gitattributes",  # git reads it from the root; it cannot move
}
LEGACY_ROOT = {  # Python GUI and helper modules; removed with the Python (milestone M7) or the GUI decision
    "automixer_config_panel.py", "config_buttons.py", "config_inputs.py", "help_dialog.py",
    "main_window.py", "progress_display.py", "ui.py", "utils.py", "workers.py",
    "youtube_downloader.py", "rthook_ffmpeg.py",
}
BAD_SUFFIX = (".log", ".prof", ".bak", ".orig", ".rej", ".swp", ".tmp", ".pyc")
MAX_BYTES = 5 * 1024 * 1024


def git(repo: Path, *args: str) -> list[str] | None:
    try:
        out = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True, timeout=60,
                             env={"GIT_OPTIONAL_LOCKS": "0", "PATH": "/usr/bin:/bin", "HOME": str(Path.home())})
    except (OSError, subprocess.SubprocessError):
        return None
    return out.stdout.splitlines() if out.returncode == 0 else None


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--repo", required=True, type=Path)
    repo = ap.parse_args(argv).repo
    tracked = git(repo, "ls-files")
    untracked = git(repo, "ls-files", "--others", "--exclude-standard")
    if tracked is None or untracked is None:
        print("cannot read git state")
        return 3
    bad: list[str] = []
    for f in tracked:
        top = f.split("/", 1)[0]
        if "/" not in f and f not in ROOT_OK | LEGACY_ROOT:
            bad.append(f"tracked file at the root not on the allowlist: {f}")
        if f.endswith(BAD_SUFFIX):
            bad.append(f"tracked log/profile/backup file: {f}")
        p = repo / f
        if p.is_file() and p.stat().st_size > MAX_BYTES:
            bad.append(f"tracked file over 5 MB: {f} ({p.stat().st_size >> 20} MB)")
    for f in untracked:
        if "/" not in f:
            bad.append(f"untracked file at the root (commit it under the right directory or ignore it): {f}")
    print(f"{len(bad)} tidy problem(s); legacy root modules still present: "
          f"{len([f for f in tracked if f in LEGACY_ROOT])}")
    for line in bad[:30]:
        print(line)
    return 2 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
