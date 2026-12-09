#!/usr/bin/env python3
"""Render pin for 3 world_grind treatments (row 190; no behaviour change).

The golden (tests/reference/world_grind_render_golden.json) holds, for each treatment: the sha256 of the local
clip under downloads/world/clips/ (host-local, gitignored), the amc line the shell decides, and the sha256 of the
*_rw.wav the gk binary writes for it. The check renders each clip again with --gk and compares the WAV sha256.

Tolerance: none. A differing input or render is a failed observation or a behaviour change; do not edit the
golden to pass. A missing clip is a failed observation (exit 1), never a pass.

Usage:
  python3 -I tests/world_render_pin_check.py --gk PATH   # exit 0 all equal, 2 any differ, 1 error
"""
import argparse
import hashlib
import json
import os
import shlex
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
GOLDEN = os.path.join(REPO, "tests", "reference", "world_grind_render_golden.json")
CLIPS = os.path.join(REPO, "downloads", "world", "clips")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", required=True)
    args = ap.parse_args()
    with open(GOLDEN) as f:
        golden = json.load(f)
    worst = 0
    with tempfile.TemporaryDirectory() as tmp:
        for item in golden["items"]:
            clip = os.path.join(CLIPS, item["slug"] + ".wav")
            if not os.path.isfile(clip):
                print(f"ERROR {item['slug']}: missing clip {clip}")
                worst = max(worst, 1)
                continue
            if sha256(clip) != item["clip_sha256"]:
                print(f"ERROR {item['slug']}: clip sha256 differs from the golden (primary changed)")
                worst = max(worst, 1)
                continue
            out = os.path.join(tmp, item["slug"])
            os.makedirs(out)
            proc = subprocess.run(
                [args.gk, clip, out + "/", "amc", *shlex.split(item["amc"])],
                stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900,
            )
            wav = os.path.join(out, item["slug"] + "_rw.wav")
            if proc.returncode != 0 or not os.path.isfile(wav):
                print(f"ERROR {item['slug']}: gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
                worst = max(worst, 1)
                continue
            got = sha256(wav)
            if got == item["render_wav_sha256"]:
                print(f"SAME  {item['slug']}")
            else:
                print(f"DIFF  {item['slug']}: golden {item['render_wav_sha256']} got {got}")
                worst = max(worst, 2)
    return worst


if __name__ == "__main__":
    sys.exit(main())
