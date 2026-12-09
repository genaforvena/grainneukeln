#!/usr/bin/env python3
"""Render pin for the 15 gong_grind recipes on their real primaries (no behaviour change).

The golden (tests/reference/gong_grind_render_golden.json) holds the WAV sha256 each recipe rendered
with the gk built at c72fa2c, before the edit-list refactor. Any later gk must produce the same bytes.
The primaries are host-local (downloads/ is gitignored): a missing primary is a failed observation, not a pass.
Tolerance: none. A differing recipe is a behaviour change; do not edit the golden to pass.

Usage:
  python3 -I tests/gong_render_pin_check.py --gk PATH [--only SLUG]   # exit 0 all equal, 2 any differ, 1 error
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
GOLDEN = os.path.join(REPO, "tests", "reference", "gong_grind_render_golden.json")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", required=True)
    ap.add_argument("--only", default=None)
    args = ap.parse_args()
    golden = json.load(open(GOLDEN))
    differ = []
    try:
        for r in golden["recipes"]:
            if args.only and r["slug"] != args.only:
                continue
            primary = os.path.join(REPO, "downloads", "ethnic", "gong", "full", r["source"] + ".wav")
            if sha256(primary) != r["source_sha256"]:
                raise RuntimeError(f"{r['slug']}: primary {primary} is missing or not the golden's input")
            with tempfile.TemporaryDirectory(prefix="gong-pin-") as tmp:
                proc = subprocess.run(
                    [args.gk, primary, tmp + "/", "amc", *r["amc_tokens"]],
                    stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900,
                )
                if proc.returncode != 0:
                    raise RuntimeError(f"{r['slug']}: gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
                wavs = [f for f in os.listdir(tmp) if f.endswith("_rw.wav")]
                if len(wavs) != 1:
                    raise RuntimeError(f"{r['slug']}: expected one *_rw.wav, found {len(wavs)}")
                got = sha256(os.path.join(tmp, wavs[0]))
            same = got == r["sha256"]
            print(("SAME " if same else "DIFF ") + r["slug"])
            if not same:
                differ.append(r["slug"])
    except (RuntimeError, OSError, subprocess.SubprocessError) as e:
        print(f"ERROR {e}")
        return 1
    if differ:
        print(f"RED: {len(differ)} recipe(s) differ from c72fa2c: {', '.join(differ)}")
        return 2
    print("GREEN: every gong recipe renders the golden bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
