#!/usr/bin/env python3
"""L2 "no behaviour change" pin: sha256 of the WAV each fixed amc recipe renders.

The golden (tests/reference/l2_pin_golden.json) was recorded from gk at c72fa2c, the commit before the
edit-list refactor (c1734f4..1255dd8). Any later gk must render the same bytes for every recipe here.
Tolerances: none. A differing recipe is a behaviour change; do not edit the golden to pass.

Usage:
  python3 -I tests/l2_pin_check.py --gk PATH            # compare; exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/l2_pin_check.py --gk PATH --record   # rewrite the golden (only from the pinned gk)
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
SOURCE = os.path.join(REPO, "tests", "reference", "hallucination", "real_rhythm_100bpm.wav")
GOLDEN = os.path.join(REPO, "tests", "reference", "l2_pin_golden.json")
SEED = "7"

# name -> amc keys (after the word `amc`). Covers rw, q, poly, lib and the bands key.
RECIPES = [
    ("rw_default", []),
    ("rw_l_w_s_ss", ["l", "150", "w", "4", "s", "0.8", "ss", "1.0"]),
    ("rw_l_w_ss_long", ["l", "600", "w", "9", "ss", "2.4"]),
    ("q_pat_tresillo", ["m", "q", "pat", "tresillo"]),
    ("q_ek_en", ["m", "q", "ek", "3", "en", "8"]),
    ("poly_pr_4_3", ["m", "poly", "pr", "4;3"]),
    ("lib_sim", ["m", "lib", "sim", "lk", "5"]),
    ("lib_con", ["m", "lib", "con", "lk", "8"]),
    ("lib_rv", ["m", "lib", "sim", "lk", "5", "rv", "0.5"]),
    ("bands_two", ["c", "0,200;1200,6000"]),
    ("bands_rw_l", ["c", "0,2000;6000,16000", "l", "150"]),
    ("rw_snap_sw", ["m", "q", "ek", "7", "en", "16", "snap", "sw", "66"]),
]


def render(gk, name, keys, workdir):
    out = os.path.join(workdir, name)
    os.makedirs(out, exist_ok=True)
    cmd = [gk, SOURCE, out, "amc", *keys, "--seed", SEED]
    proc = subprocess.run(cmd, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"{name}: gk exit {proc.returncode}: {proc.stderr.strip()[-400:]}")
    wavs = sorted(f for f in os.listdir(out) if f.endswith(".wav"))
    if len(wavs) != 1:
        raise RuntimeError(f"{name}: expected one WAV, found {wavs}")
    with open(os.path.join(out, wavs[0]), "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", default=os.path.join(REPO, "target", "release", "gk"))
    ap.add_argument("--record", action="store_true")
    args = ap.parse_args()
    if not os.access(args.gk, os.X_OK):
        print(f"UNKNOWN: gk binary not found at {args.gk}")
        return 1
    if not os.path.isfile(SOURCE):
        print(f"UNKNOWN: source missing {SOURCE}")
        return 1

    hashes = {}
    with tempfile.TemporaryDirectory(prefix="l2pin-") as workdir:
        try:
            for name, keys in RECIPES:
                hashes[name] = render(args.gk, name, keys, workdir)
        except RuntimeError as err:
            print(f"UNKNOWN: {err}")
            return 1

    if args.record:
        doc = {
            "source": "tests/reference/hallucination/real_rhythm_100bpm.wav",
            "seed": int(SEED),
            "recorded_from": "c72fa2c",
            "recipes": [{"name": n, "keys": k, "sha256": hashes[n]} for n, k in RECIPES],
        }
        with open(GOLDEN, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2)
            fh.write("\n")
        print(f"recorded {len(RECIPES)} recipes to {GOLDEN}")
        return 0

    with open(GOLDEN, encoding="utf-8") as fh:
        golden = {r["name"]: r for r in json.load(fh)["recipes"]}
    diff = []
    for name, keys in RECIPES:
        want = golden.get(name, {}).get("sha256")
        ok = want == hashes[name]
        print(f"{'SAME' if ok else 'DIFF'} {name} {hashes[name][:16]}")
        if not ok:
            diff.append(name)
    if diff:
        print(f"RED: {len(diff)} of {len(RECIPES)} recipes differ from c72fa2c: {', '.join(diff)}")
        return 2
    print(f"GREEN: {len(RECIPES)} of {len(RECIPES)} recipes identical to c72fa2c")
    return 0


if __name__ == "__main__":
    sys.exit(main())
