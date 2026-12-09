#!/usr/bin/env python3
"""Pin for the six closed-loop gong sources (scripts/grinds/gong_closed_loop.sh, removed in ba13e5e).

The golden (tests/reference/gong_closed_loop_golden.json) holds, per source, the applied tick lines
the gk printed (`[uxn tick i] ...`, the feedback byte already folded into the c band) and the frame
count of each tick's WAV. The closed-loop render is NOT bit-reproducible: the uxn path injects no
seed (as in the Python), so the WAV bytes change every run. What is pinned is the recipe the ROM chose,
the feedback-driven band and the output length.
The primaries are host-local (downloads/ is gitignored): a missing primary is a failed observation.
Tolerance: none. A differing line or frame count is a behaviour change; do not edit the golden to pass.

Usage:
  python3 -I tests/gong_closed_loop_check.py --gk PATH [--only SOURCE]   # exit 0 all equal, 2 any differ, 1 error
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
GOLDEN = os.path.join(REPO, "tests", "reference", "gong_closed_loop_golden.json")
TICK_RE = re.compile(r"^\[uxn tick (\d+)\] (.*)$", re.M)
FRAMES_RE = re.compile(r"\((\d+) frames at (\d+) Hz")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def render(gk, src, start, ticks, stride, tmp):
    primary = os.path.join(REPO, "downloads", "ethnic", "gong", "full", src["source"] + ".wav")
    if sha256(primary) != src["source_sha256"]:
        raise RuntimeError(f"{src['source']}: primary {primary} is missing or not the golden's input")
    proc = subprocess.run(
        [gk, primary, tmp + "/", "--uxn-ctrl", "--uxn-feedback", "--uxn-ticks", str(ticks),
         "--uxn-stride", str(stride), "--uxn-start", str(start)],
        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=1500,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"{src['source']}: gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
    text = proc.stdout + proc.stderr
    lines = [m.group(2) for m in TICK_RE.finditer(text)]
    frames = [int(m.group(1)) for m in FRAMES_RE.finditer(text)]
    return lines, frames


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", required=True)
    ap.add_argument("--only", default=None)
    args = ap.parse_args()
    golden = json.load(open(GOLDEN))
    ticks, stride = golden["ticks"], golden["stride"]
    differ = []
    try:
        for src in golden["sources"]:
            if args.only and src["source"] != args.only:
                continue
            with tempfile.TemporaryDirectory(prefix="gong-cl-pin-") as tmp:
                lines, frames = render(args.gk, src, src["start"], ticks, stride, tmp)
            ok = lines == src["tick_lines"] and frames == src["frames"]
            print(("SAME " if ok else "DIFF ") + src["source"])
            if not ok:
                differ.append(src["source"])
                print("   want:", src["tick_lines"], src["frames"])
                print("   got: ", lines, frames)
    except RuntimeError as e:
        print("ERROR", e, file=sys.stderr)
        return 1
    if differ:
        print(f"{len(differ)} differ: {differ}")
        return 2
    print("all equal")
    return 0


if __name__ == "__main__":
    sys.exit(main())
