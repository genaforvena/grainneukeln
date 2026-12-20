#!/usr/bin/env python3
"""Build-only release checklist for the Rust CLI (owner request #668).

Runs the release binary in an EMPTY environment (no PATH, so no ffmpeg, no
shell tools) on short generated inputs: white noise, silence, and MP3 in and
out (the MP3 is the one the noise render wrote). Each run must exit 0 and
write a non-empty output. Silence must not crash the grid and must render.

Targets: the Windows import and macOS floor checks cannot run on this host
(no cross toolchain). They are printed as UNKNOWN, never green; the cross-target
duty (checks/cross-target.py) is the authority for them. So this checklist can
never report GREEN on this host while those targets remain unchecked.

Exit codes: 2 RED (a local run failed, or the checkout's release build
failed), 3 UNKNOWN (cargo/binary missing, or a local check could not run, or
a target is unchecked). Exit 0 is reserved for a
run where every local check passed AND every target was checked; that does
not happen on this host today.

Generated files go to SCRATCH (outside the repo). Binary: GK_CLI env var,
else the script builds the current checkout's release `gk` with cargo
(`--release -p gk-cli --bin gk --locked`, jobs=2, shared target dir) and
copies it to SCRATCH/gk so the checklist always exercises HEAD, not a stale
scratch binary.
"""
import math
import os
import random
import shutil
import subprocess
import sys
import wave

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRATCH = "/mnt/mishe-scratch/grainneukeln/release-checklist"
TARGET_DIR = os.environ.get("CARGO_TARGET_DIR", "/mnt/mishe-scratch/grainneukeln/target")
BUILD_TIMEOUT = 600
RATE = 44100
RUN_TIMEOUT = 240
RENDER_SCRIPT = "seed 1 | grid 1 | pat gnawa | snap | speed 0.95 | env 12"
UNCHECKED_TARGETS = [
    "windows import (x86_64-pc-windows-msvc)",
    "macOS floor (x86_64-apple-darwin, aarch64-apple-darwin)",
]


def write_wav(path, samples, channels=1):
    with wave.open(path, "wb") as w:
        w.setnchannels(channels)
        w.setsampwidth(2)
        w.setframerate(RATE)
        frames = bytearray()
        for s in samples:
            v = int(max(-1.0, min(1.0, s)) * 32767)
            frames += v.to_bytes(2, "little", signed=True)
        w.writeframes(bytes(frames))


def make_inputs(d):
    rng = random.Random(1143)
    n = RATE * 3
    noise = [rng.uniform(-0.5, 0.5) for _ in range(n)]
    silence = [0.0] * n
    tone = [0.4 * math.sin(2 * math.pi * 110 * i / RATE) for i in range(n)]
    write_wav(os.path.join(d, "noise.wav"), noise, 1)
    write_wav(os.path.join(d, "silence.wav"), silence, 2)
    write_wav(os.path.join(d, "tone_stereo.wav"), [v for v in tone for _ in (0, 1)], 2)


def run_cli(cli, args, out_dir):
    if os.path.isdir(out_dir):
        shutil.rmtree(out_dir)
    os.makedirs(out_dir)
    try:
        p = subprocess.run([cli] + args, env={}, capture_output=True, timeout=RUN_TIMEOUT)
    except subprocess.TimeoutExpired:
        return "timeout", None
    return p.returncode, p.stderr.decode(errors="replace")[-300:]


def outputs(out_dir, ext):
    found = []
    for root, _dirs, files in os.walk(out_dir):
        for f in files:
            if f.lower().endswith(ext):
                found.append(os.path.join(root, f))
    return found


def check(name, rc, err, out_dir, ext):
    files = outputs(out_dir, ext)
    size = max((os.path.getsize(f) for f in files), default=0)
    ok = rc == 0 and size > 0
    print(f"{'PASS' if ok else 'FAIL'} {name}: exit={rc} {ext} files={len(files)} bytes={size}")
    if not ok and err:
        print(f"  stderr tail: {err!r}")
    return ok


def build_cli():
    """Build the release gk from the checkout. Returns (path, error, red)."""
    env = dict(os.environ)
    env["PATH"] = os.path.join(os.path.expanduser("~"), ".cargo", "bin") + os.pathsep + env.get("PATH", "")
    env.setdefault("CARGO_TARGET_DIR", TARGET_DIR)
    env.setdefault("CARGO_BUILD_JOBS", "2")
    if shutil.which("cargo", path=env["PATH"]) is None:
        return None, "cargo not found (set GK_CLI to test an existing binary)", False
    cmd = ["cargo", "build", "--release", "-p", "gk-cli", "--bin", "gk", "--locked"]
    try:
        p = subprocess.run(cmd, cwd=REPO, env=env, capture_output=True, timeout=BUILD_TIMEOUT)
    except subprocess.TimeoutExpired:
        return None, f"cargo build timed out after {BUILD_TIMEOUT}s", False
    if p.returncode != 0:
        tail = p.stderr.decode(errors="replace")[-600:]
        return None, f"cargo build failed (exit {p.returncode}): {tail}", True
    built = os.path.join(env["CARGO_TARGET_DIR"], "release", "gk")
    if not os.path.isfile(built):
        return None, f"cargo build succeeded but no binary at {built}", True
    os.makedirs(SCRATCH, exist_ok=True)
    copy = os.path.join(SCRATCH, "gk")
    shutil.copy2(built, copy)
    head = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=REPO, capture_output=True, text=True)
    sha = head.stdout.strip() if head.returncode == 0 else "unknown"
    print(f"built {copy} from HEAD {sha}")
    return copy, None, False


def main() -> int:
    cli = os.environ.get("GK_CLI")
    if not cli:
        cli, err, red = build_cli()
        if cli is None:
            print(f"{'RED' if red else 'UNKNOWN'} release-checklist: {err}")
            return 2 if red else 3
    if not os.path.isfile(cli) or not os.access(cli, os.X_OK):
        print(f"UNKNOWN release-checklist: no CLI binary at {cli} (set GK_CLI)")
        return 3
    os.makedirs(SCRATCH, exist_ok=True)
    make_inputs(SCRATCH)
    results = []
    unknown = False

    # Noise, silence and stereo tone WAV in, WAV and MP3 out.
    for src in ("noise.wav", "silence.wav", "tone_stereo.wav"):
        d = os.path.join(SCRATCH, "out_" + src.replace(".", "_"))
        rc, err = run_cli(cli, ["-e", RENDER_SCRIPT, os.path.join(SCRATCH, src), os.path.join(d, "out.wav")], d)
        results.append(check(f"wav-in {src}", rc, err, d, ".wav"))
        if rc == "timeout":
            unknown = True

    # MP3 out (noise render), then MP3 in.
    noise_out = os.path.join(SCRATCH, "out_noise_wav")
    mp3s = outputs(noise_out, ".mp3")
    if not mp3s:
        print("FAIL mp3-out: no MP3 next to the noise render")
        results.append(False)
    else:
        results.append(True)
        print(f"PASS mp3-out: {os.path.basename(mp3s[0])}")
        d = os.path.join(SCRATCH, "out_mp3_in")
        rc, err = run_cli(cli, ["-e", RENDER_SCRIPT, mp3s[0], os.path.join(d, "out.wav")], d)
        results.append(check("mp3-in", rc, err, d, ".wav"))
        if rc == "timeout":
            unknown = True

    for t in UNCHECKED_TARGETS:
        print(f"UNKNOWN {t}: not checked on this host (cross-target duty is the authority)")
        unknown = True

    if not all(results):
        print("RED release-checklist: a local build-only run failed")
        return 2
    if unknown:
        print("UNKNOWN release-checklist: local runs pass; targets or a run are unchecked")
        return 3
    print("GREEN release-checklist")
    return 0


if __name__ == "__main__":
    sys.exit(main())
