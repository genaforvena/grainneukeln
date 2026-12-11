#!/usr/bin/env python3
"""Pin for the closed-loop yyCZ render (feedback on, --uxn-feedback), the part of row 188 that the
open-loop render pin (tests/yycz_render_pin_check.py) does not cover.

The golden (tests/reference/yycz_closed_loop_pin_golden.json) holds the applied tick lines the gk
printed (`[uxn tick i] ...`, the feedback byte already folded in) and the frame count of each tick's
WAV, for the first ticks of the closed loop on the yyCZ primary. The closed-loop WAV bytes are NOT
pinned: the uxn path injects no seed, so the bytes can change between runs. What is pinned is the
recipe the ROM chose from the audio-measured feedback, and the output length.
The golden is the gk's own earlier output (a regression pin), not a Python comparison.
The primary is host-local (downloads/ is gitignored): a missing or different primary is a failed
observation, not a pass. Tolerance: none. A differing line or frame count is a behaviour change;
do not edit the golden to pass.

Usage:
  python3 -I tests/yycz_closed_loop_check.py --gk PATH              # exit 0 equal, 2 differ, 1 error
  python3 -I tests/yycz_closed_loop_check.py --write-from STDOUT    # golden from a finished run's stdout (oracle only)
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
GOLDEN = os.path.join(REPO, "tests", "reference", "yycz_closed_loop_pin_golden.json")
PRIMARY = os.path.join(REPO, "downloads", "yt_yyCZ_src.mp3")
PRIMARY_SHA256 = "355f944248a08515ca263532abe4bac3554aecdad43507db37d8d3a1ddd289cf"
TICKS = 3
STRIDE = 461
START = 0
TICK_RE = re.compile(r"^\[uxn tick (\d+)\] (.*)$", re.M)
FRAMES_RE = re.compile(r"\((\d+) frames at (\d+) Hz")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def parse(text):
    lines = [m.group(2) for m in TICK_RE.finditer(text)]
    frames = [int(m.group(1)) for m in FRAMES_RE.finditer(text)]
    return lines, frames


def render(gk, tmp):
    if not os.path.isfile(PRIMARY) or sha256(PRIMARY) != PRIMARY_SHA256:
        raise RuntimeError(f"primary {PRIMARY} is missing or not the golden's input")
    proc = subprocess.run(
        [gk, PRIMARY, tmp + "/", "--uxn-ctrl", "--uxn-feedback", "--uxn-ticks", str(TICKS),
         "--uxn-stride", str(STRIDE), "--uxn-start", str(START)],
        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=1500,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
    return parse(proc.stdout + proc.stderr)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk")
    ap.add_argument("--write-from", metavar="STDOUT")
    args = ap.parse_args()
    if args.write_from:
        text = open(args.write_from).read()
        lines, frames = parse(text)
        if len(lines) != TICKS or len(frames) != TICKS:
            print(f"ERROR expected {TICKS} ticks, got {len(lines)} lines / {len(frames)} frame counts", file=sys.stderr)
            return 1
        with open(GOLDEN, "w") as f:
            json.dump({"script": "scripts/grinds/yyCZ_closed_loop.sh (feedback on, gk --uxn-ctrl --uxn-feedback)",
                       "primary_sha256": PRIMARY_SHA256, "ticks": TICKS, "stride": STRIDE, "start": START,
                       "tick_lines": lines, "frames": frames}, f, indent=2)
            f.write("\n")
        print("wrote", GOLDEN)
        return 0
    if not args.gk:
        ap.error("--gk is required unless --write-from is given")
    golden = json.load(open(GOLDEN))
    try:
        with tempfile.TemporaryDirectory(prefix="yycz-cl-pin-") as tmp:
            lines, frames = render(args.gk, tmp)
    except RuntimeError as e:
        print("ERROR", e, file=sys.stderr)
        return 1
    if lines == golden["tick_lines"] and frames == golden["frames"]:
        print("SAME closed loop, %d ticks" % TICKS)
        return 0
    print("DIFF closed loop")
    print("   want:", golden["tick_lines"], golden["frames"])
    print("   got: ", lines, frames)
    return 2


if __name__ == "__main__":
    sys.exit(main())
