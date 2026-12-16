#!/usr/bin/env python3
"""L2 "no behaviour change" pin: sha256 of the WAV each fixed amc recipe renders.

The golden (tests/reference/l2_pin_golden.json) was recorded from gk at c72fa2c, the commit before the
edit-list refactor (c1734f4..1255dd8). Any later gk must render the same bytes for every recipe here.
Tolerances: none. A differing recipe is a behaviour change; do not edit the golden to pass.

One recipe is re-pinned by the oracle (2026-12-12): `rw_l_w_s_ss` was recorded from bytes whose
whole-track stretch ran on the raw f32 mix, and the snap_to_length port (0eebdb4) then changed how a
grain is trimmed to its slot before that stretch. The c72fa2c bytes diverge from the Python reference
by max 5043 (98801 samples over 4 LSB) for this recipe, while HEAD (3656ed3, the int16-quantised
stretch) diverges by max 30 (11 samples). The pin kept the wrong behaviour, so it now holds HEAD's
bytes. The other eleven recipes still match c72fa2c unchanged.

Two more recipes are re-pinned by the oracle (2026-12-13): f393bfa (subtract the two float32 angles
before phi_advance, matching librosa's np.angle of complex64) moved `rw_l_w_ss_long` and `rw_snap_sw`
off the c72fa2c bytes. Against the Python reference (67af1f9, repo .venv) at HEAD 5ff8b69 they are
now max 3 LSB / 0 samples over 4 and max 2 LSB / 0 over 4 (before f393bfa: 249 and 8 over 4), and
frame counts and RMS ratio match exactly (198432 frames, 1.00000; 178075 frames, 1.00000). The pin
kept the worse behaviour; it now holds HEAD's bytes. The other ten recipes still match c72fa2c.

One more re-pin pair (oracle, 2026-12-16): fa646a7 (wrap the accumulated vocoder phase into
[-pi, pi] before the phasor) moved `rw_l_w_ss_long` and `rw_snap_sw` again. cur-vs-pre-wrap:
max 3 / 12 samples and max 1 / 10 samples, 0 over 4 either way; vs the Python reference
(67af1f9) at HEAD both stay max 3 and 2 LSB, 0 over 4, exact frames and RMS ratio 1.00000.
See TOLERANCES.md "l2-pin / lang pin re-pin after fa646a7 phase wrap". The other ten recipes
still match c72fa2c.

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
# Named, intentional divergence: commit 88547fe ("lib sequence clusters with the seed") changed lib_plan.rs,
# so the three lib recipes render different bytes from c72fa2c. Their hashes are pinned in a second golden,
# recorded from the gk at 88547fe or later. The c72fa2c golden is never edited for this.
INTENTIONAL_COMMIT = "88547fe"
INTENTIONAL_RECIPES = {"lib_sim", "lib_con", "lib_rv"}
INTENTIONAL_GOLDEN = os.path.join(REPO, "tests", "reference", "l2_pin_golden_after_88547fe.json")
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
    ap.add_argument("--record-intentional", action="store_true",
                    help=f"rewrite the post-{INTENTIONAL_COMMIT} golden for the intentional recipes only")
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

    if args.record_intentional:
        doc = {
            "source": "tests/reference/hallucination/real_rhythm_100bpm.wav",
            "seed": int(SEED),
            "recorded_after": INTENTIONAL_COMMIT,
            "note": "intentional divergence from c72fa2c; only the recipes listed here",
            "recipes": [{"name": n, "keys": k, "sha256": hashes[n]}
                        for n, k in RECIPES if n in INTENTIONAL_RECIPES],
        }
        with open(INTENTIONAL_GOLDEN, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2)
            fh.write("\n")
        print(f"recorded {len(doc['recipes'])} intentional recipes to {INTENTIONAL_GOLDEN}")
        return 0

    with open(GOLDEN, encoding="utf-8") as fh:
        golden = {r["name"]: r for r in json.load(fh)["recipes"]}
    with open(INTENTIONAL_GOLDEN, encoding="utf-8") as fh:
        intentional = {r["name"]: r for r in json.load(fh)["recipes"]}
    diff = []
    for name, keys in RECIPES:
        if name in INTENTIONAL_RECIPES:
            want = intentional.get(name, {}).get("sha256")
            label = f"INTENTIONAL({INTENTIONAL_COMMIT})"
        else:
            want = golden.get(name, {}).get("sha256")
            label = "c72fa2c"
        ok = want == hashes[name]
        print(f"{'SAME' if ok else 'DIFF'} {name} {hashes[name][:16]} vs {label}")
        if not ok:
            diff.append(name)
    if diff:
        print(f"RED: {len(diff)} of {len(RECIPES)} recipes differ from their pinned golden: {', '.join(diff)}")
        return 2
    print(f"GREEN: {len(RECIPES)} of {len(RECIPES)} recipes identical to their pinned golden "
          f"({len(INTENTIONAL_RECIPES)} intentional after {INTENTIONAL_COMMIT})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
