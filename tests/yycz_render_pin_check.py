#!/usr/bin/env python3
"""Render pin for the 25 open-loop yyCZ recipes (no behaviour change).

The golden (tests/reference/yycz_render_pin_golden.json) holds the WAV sha256 that the gk
recorded in the golden renders for each line of yycz_full_closed_loop_recipes_golden.json
(seed 901, stdin from /dev/null, the input is downloads/yt_yyCZ_src.mp3). Any later gk must
produce the same bytes. The primary is host-local (downloads/ is gitignored): a missing or
different primary is a failed observation, not a pass. Only open-loop lines are pinned: the
closed loop's feedback byte is audio-measured, so its renders are not reproducible here.
Tolerance: none. A differing recipe is a behaviour change; do not edit the golden to pass.

Usage:
  python3 -I tests/yycz_render_pin_check.py --gk PATH [--only TICK]   # exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/yycz_render_pin_check.py --gk PATH --write        # regenerate the golden (oracle only)
  python3 -I tests/yycz_render_pin_check.py --write-from DIR         # golden from DIR/TICK/*_rw.wav of a finished run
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
RECIPES = os.path.join(REPO, "tests", "reference", "yycz_full_closed_loop_recipes_golden.json")
GOLDEN = os.path.join(REPO, "tests", "reference", "yycz_render_pin_golden.json")
PRIMARY = os.path.join(REPO, "downloads", "yt_yyCZ_src.mp3")
PRIMARY_SHA256 = "355f944248a08515ca263532abe4bac3554aecdad43507db37d8d3a1ddd289cf"
SEED = "901"


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def render(gk, line):
    with tempfile.TemporaryDirectory(prefix="yycz-pin-") as tmp:
        proc = subprocess.run(
            [gk, PRIMARY, tmp + "/", "amc", *shlex.split(line), "--seed", SEED],
            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
        wavs = [f for f in os.listdir(tmp) if f.endswith("_rw.wav")]
        if len(wavs) != 1:
            raise RuntimeError(f"expected one *_rw.wav, found {len(wavs)}")
        return sha256(os.path.join(tmp, wavs[0]))


def write_from(root):
    """Golden from renders already made by the same gk: DIR/TICK/*_rw.wav, one per recipe."""
    recipes = json.load(open(RECIPES))["recipes"]
    out = {"primary_sha256": PRIMARY_SHA256, "seed": int(SEED), "recipes": []}
    for r in recipes:
        d = os.path.join(root, str(r["tick"]))
        wavs = [f for f in os.listdir(d) if f.endswith("_rw.wav")] if os.path.isdir(d) else []
        if len(wavs) != 1:
            print(f"error: tick {r['tick']}: expected one *_rw.wav in {d}, found {len(wavs)}", file=sys.stderr)
            return 1
        out["recipes"].append({"tick": r["tick"], "line": r["line"], "sha256": sha256(os.path.join(d, wavs[0]))})
    with open(GOLDEN, "w") as f:
        json.dump(out, f, indent=1, sort_keys=True)
        f.write("\n")
    print(f"wrote {GOLDEN} ({len(out['recipes'])} recipes)")
    return 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", default=None)
    ap.add_argument("--only", type=int, default=None, help="tick number")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--write-from", default=None, metavar="DIR")
    args = ap.parse_args()
    if args.write_from:
        return write_from(args.write_from)
    if args.gk is None:
        ap.error("--gk is required unless --write-from is given")
    if sha256(PRIMARY) != PRIMARY_SHA256:
        print(f"error: primary {PRIMARY} is missing or not the expected input", file=sys.stderr)
        return 1
    recipes = json.load(open(RECIPES))["recipes"]
    if args.write:
        out = {"primary_sha256": PRIMARY_SHA256, "seed": int(SEED), "recipes": []}
    else:
        golden = json.load(open(GOLDEN))
        by_tick = {r["tick"]: r for r in golden["recipes"]}
    differ = []
    try:
        for r in recipes:
            if args.only is not None and r["tick"] != args.only:
                continue
            got = render(args.gk, r["line"])
            if args.write:
                out["recipes"].append({"tick": r["tick"], "line": r["line"], "sha256": got})
                print(f"WROTE {r['tick']} {got[:12]}")
                continue
            want = by_tick.get(r["tick"])
            if want is None:
                raise RuntimeError(f"tick {r['tick']} is not in the golden")
            same = got == want["sha256"]
            print(("SAME " if same else "DIFF ") + str(r["tick"]))
            if not same:
                differ.append(r["tick"])
    except RuntimeError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    if args.write:
        with open(GOLDEN, "w") as f:
            json.dump(out, f, indent=1, sort_keys=True)
            f.write("\n")
        print(f"wrote {GOLDEN}")
        return 0
    if differ:
        print(f"DIFF {len(differ)} recipe(s): {differ}")
        return 2
    print(f"SAME all {len(recipes) if args.only is None else 1} recipes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
