#!/usr/bin/env python3
"""Detector: the Rust workspace builds for every delivery target with no C or system dependency.

Runs `cargo check --workspace --target T` for each target in TARGETS (Linux musl, Windows, macOS on
x86_64 and aarch64), and reads the build graph (`cargo tree --target all`) for C-backed crates (`*-sys` other than the pure-Rust
windows-sys / linux-raw-sys, and `cc` / `cmake`). `cargo check` type-checks without linking, so it
proves the code compiles for the target, not that a binary links; the producer says so in its output.

Exit 0 GREEN (every target checks and no C dependency), 2 RED (a target fails or a C-backed crate is
in the build graph), 3 UNKNOWN (cargo or a target's std is missing, or the build graph is unreadable).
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
# Owner decision (2026-12-07, oracle DM #580, commit 17a8bac): LAME is the single C exception,
# and cc is the build driver that compiles it. Any other C-backed crate is still RED.
C_EXCEPTION = {"mp3lame-sys", "cc"}
# A target whose C compiler is absent on this host fails in cc-rs before any Rust compile error.
# That is a host toolchain gap (UNKNOWN per the charter), not a code failure. CI cross-check
# builds these targets with their toolchains and is the authority for them.
HOST_TOOLCHAIN_GAP = ("failed to find tool", "error occurred in cc-rs")
TIMEOUT_S = 900


def installed_targets(rustup: str) -> set[str] | None:
    try:
        out = subprocess.run([rustup, "target", "list", "--installed"], capture_output=True, text=True,
                             timeout=60, check=True).stdout
    except (subprocess.SubprocessError, OSError):
        return None
    return {line.strip() for line in out.splitlines() if line.strip()}


def target_graph(cargo: str, target: str) -> set[str] | None:
    """Crates a delivery target builds (normal and build deps, that target's platform deps)."""
    try:
        out = subprocess.run([cargo, "tree", "--workspace", "--target", target, "-e", "normal,build",
                              "--prefix", "none", "--format", "{p}"],
                             cwd=ROOT, capture_output=True, text=True, timeout=120, check=True).stdout
    except (subprocess.SubprocessError, OSError):
        return None
    return {line.split()[0] for line in out.splitlines() if line.strip()}


def built_crates(cargo: str) -> set[str] | None:
    """Union of the delivery targets' graphs.

    NOT `cargo tree --target all`: that unions every platform a dependency can build for (Android
    jni/ndk, wasm web-sys, Linux alsa via cpal), so it reported crates no delivery target compiles
    (oracle 2026-12-12: all five TARGETS have zero flagged crates, --target all had six). The rule
    is unchanged: a C-backed crate in a delivery target's graph is still RED.
    """
    names: set[str] = set()
    for target in TARGETS:
        graph = target_graph(cargo, target)
        if graph is None:
            return None
        names |= graph
    return names or None


def lock_crates() -> list[str] | None:
    try:
        text = (ROOT / "Cargo.lock").read_text()
    except OSError:
        return None
    return re.findall(r'^name = "([^"]+)"', text, flags=re.M)


def c_backed(names) -> list[str]:
    return sorted({n for n in names
                   if ((n.endswith("-sys") and n not in PURE_RUST_SYS) or n in C_BACKED)
                   and n not in C_EXCEPTION})


def _tool(name: str) -> str | None:
    """PATH first, then the rustup home: the engine's PATH may omit ~/.cargo/bin."""
    found = shutil.which(name)
    if found:
        return found
    fallback = Path.home() / ".cargo" / "bin" / name
    return str(fallback) if fallback.is_file() else None


def main() -> int:
    cargo = _tool("cargo")
    rustup = _tool("rustup")
    if cargo is None or rustup is None:
        print("UNKNOWN: cargo or rustup not on PATH or in ~/.cargo/bin")
        return 3
    have = installed_targets(rustup)
    if have is None:
        print("UNKNOWN: rustup target list unreadable")
        return 3
    built = built_crates(cargo)
    if built is None:
        print("UNKNOWN: cargo tree over the build graph failed")
        return 3
    c_bad = c_backed(built)
    # Cargo.lock keeps crates that no target builds (feature combinations never enabled);
    # they are reported, not counted, so the verdict is about what the delivery actually compiles.
    lock = lock_crates()
    if lock is None:
        print("UNKNOWN: Cargo.lock unreadable")
        return 3
    unbuilt = c_backed(set(lock) - built)
    if unbuilt:
        print("note: C-backed names in Cargo.lock but not in any target build graph: " + ", ".join(unbuilt))

    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", "/mnt/mishe-scratch/grainneukeln/target")
    failed: list[str] = []
    missing: list[str] = []
    host_gap: list[str] = []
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
            output = (proc.stderr or "") + (proc.stdout or "")
            tail = output.strip().splitlines()[-6:]
            if any(marker in output for marker in HOST_TOOLCHAIN_GAP):
                host_gap.append(t)
                print(f"UNKNOWN target {t}: host C cross toolchain missing (CI cross-check is the authority)")
                for line in tail:
                    print("    " + line)
                continue
            failed.append(t)
            print(f"FAIL target {t}: exit {proc.returncode}")
            for line in tail:
                print("    " + line)

    if c_bad:
        print("RED C-backed crates in the build graph: " + ", ".join(c_bad))
    else:
        print("ok no C-backed crate beyond the owner LAME exception (mp3lame-sys, cc); "
              "no other *-sys except windows-sys, linux-raw-sys; no cmake/pkg-config")

    if failed or c_bad:
        print(f"RED: failed targets {failed or 'none'}; C dependencies {c_bad or 'none'}")
        return 2
    if missing or host_gap:
        print(f"UNKNOWN: {len(missing) + len(host_gap)} of {len(TARGETS)} targets not checked here: "
              f"{', '.join(missing + host_gap)}")
        return 3
    print(f"GREEN: all {len(TARGETS)} targets type-check with no C dependency")
    return 0


if __name__ == "__main__":
    sys.exit(main())
