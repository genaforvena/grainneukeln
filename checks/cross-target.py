#!/usr/bin/env python3
"""Detector: the Rust workspace builds for every delivery target with no C or system dependency.

Runs `cargo check --workspace --target T` for each target in TARGETS (Linux musl, Windows, macOS on
x86_64 and aarch64), and reads Cargo.lock for C-backed crates (`*-sys` other than the pure-Rust
windows-sys / linux-raw-sys, and `cc` / `cmake`). `cargo check` type-checks without linking, so it
proves the code compiles for the target, not that a binary links; the producer says so in its output.

Exit 0 GREEN (every target checks and no C dependency), 2 RED (a target fails or a C-backed crate is
in the lock), 3 UNKNOWN (cargo or a target's std is missing, or Cargo.lock is unreadable).
Build output goes to CARGO_TARGET_DIR (default: /mnt/mishe-scratch/grainneukeln/target), never the repo.
"""
from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = [
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
    "x86_64-pc-windows-msvc",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
]
PURE_RUST_SYS = {"windows-sys", "linux-raw-sys"}
C_BACKED = {"cc", "cmake", "pkg-config"}
TIMEOUT_S = 900


def installed_targets(rustup: str) -> set[str] | None:
    try:
        out = subprocess.run([rustup, "target", "list", "--installed"], capture_output=True, text=True,
                             timeout=60, check=True).stdout
    except (subprocess.SubprocessError, OSError):
        return None
    return {line.strip() for line in out.splitlines() if line.strip()}


def c_dependencies() -> list[str] | None:
    lock = ROOT / "Cargo.lock"
    try:
        text = lock.read_text()
    except OSError:
        return None
    names = re.findall(r'^name = "([^"]+)"', text, flags=re.M)
    bad = [n for n in names if (n.endswith("-sys") and n not in PURE_RUST_SYS) or n in C_BACKED]
    return sorted(set(bad))


def main() -> int:
    cargo = shutil.which("cargo")
    rustup = shutil.which("rustup")
    if cargo is None or rustup is None:
        print("UNKNOWN: cargo or rustup not on PATH")
        return 3
    have = installed_targets(rustup)
    if have is None:
        print("UNKNOWN: rustup target list unreadable")
        return 3
    c_bad = c_dependencies()
    if c_bad is None:
        print("UNKNOWN: Cargo.lock unreadable")
        return 3

    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", "/mnt/mishe-scratch/grainneukeln/target")
    failed: list[str] = []
    missing: list[str] = []
    for t in TARGETS:
        if t not in have:
            missing.append(t)
            print(f"UNKNOWN target {t}: std not installed (rustup target add {t})")
            continue
        try:
            proc = subprocess.run([cargo, "check", "-q", "-j2", "--workspace", "--target", t],
                                  cwd=ROOT, env=env, capture_output=True, text=True, timeout=TIMEOUT_S)
        except subprocess.TimeoutExpired:
            missing.append(t)
            print(f"UNKNOWN target {t}: cargo check timed out after {TIMEOUT_S}s")
            continue
        if proc.returncode == 0:
            print(f"ok target {t}: cargo check --workspace (type-check, no link)")
        else:
            failed.append(t)
            tail = (proc.stderr or proc.stdout).strip().splitlines()[-6:]
            print(f"FAIL target {t}: exit {proc.returncode}")
            for line in tail:
                print("    " + line)

    if c_bad:
        print("RED C-backed crates in Cargo.lock: " + ", ".join(c_bad))
    else:
        print("ok no C-backed crate in Cargo.lock (no *-sys except windows-sys, linux-raw-sys; no cc/cmake)")

    if failed or c_bad:
        print(f"RED: failed targets {failed or 'none'}; C dependencies {c_bad or 'none'}")
        return 2
    if missing:
        print(f"UNKNOWN: {len(missing)} of {len(TARGETS)} targets not checked: {', '.join(missing)}")
        return 3
    print(f"GREEN: all {len(TARGETS)} targets type-check with no C dependency")
    return 0


if __name__ == "__main__":
    sys.exit(main())
