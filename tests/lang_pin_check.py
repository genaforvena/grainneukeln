#!/usr/bin/env python3
"""Script-path pin: sha256 of the WAV each fixed gk script renders.

The amc pin (tests/l2_pin_check.py) covers the amc path. This covers the script path
(`gk -e 'SCRIPT' SOURCE OUT.wav`) of the L2 refactor: the same source and seed, recipes that
every script operator reaches. The golden (tests/reference/lang_pin_golden.json) was recorded
at the build of bee8b62, before the L2 edit-list refactor. Tolerances: none. A differing
recipe is a behaviour change; do not edit the golden to pass.

One re-pin (oracle 2026-12-13, after bisecting the RED): `rw_snap_sw_analogue` moved at f393bfa
(gk-stretch: subtract the two float32 angles before phi_advance, matching librosa's np.angle of
complex64). The amc pin's `rw_snap_sw` moved at the same commit and was re-pinned in 8a39dcd only
after measuring against the Python reference: max 2 LSB, 0 samples over 4, same frames and RMS
ratio (before: 249 LSB). This golden now holds the HEAD bytes for that one recipe; the other ten
still equal the bee8b62 recording.

One re-pin (oracle, 2026-12-16): fa646a7 (vocoder phase wrap) moved `rw_snap_sw_analogue`
again (cur-vs-pre max 1 LSB family; vs Python 67af1f9 max 2, 0 over 4, exact frames/RMS).
See TOLERANCES.md "l2-pin / lang pin re-pin after fa646a7 phase wrap". The other ten recipes
still equal the bee8b62 recording.

One re-pin (oracle, 2026-12-17): 6671272 (mirror drops reflections at/past the source end)
moved `mirror` from 40 to 39 grains on the 8 s fixture (the partial last cycle's hit at
7852 ms reflected to 8381 ms past the source; frames 198119 -> 184800). Verified against the
documented placement rule and the pre-change binary (old hash = golden, all 39 other grains
byte-identical with the same source times). See TOLERANCES.md "lang pin re-pin after 6671272
mirror past-end drop". The other ten recipes are unchanged.

No script analogue exists for the amc pin's band recipes (`c` bands) or `m lib sim|con lk`:
the language has no band operator and lib is not in v1 (docs/language.md).

Usage:
  python3 -I tests/lang_pin_check.py --gk PATH            # compare; exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/lang_pin_check.py --gk PATH --record   # rewrite the golden (only from the pinned gk)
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
GOLDEN = os.path.join(REPO, "tests", "reference", "lang_pin_golden.json")

# name -> script. Every row is a placement or transform the language has; each starts with `seed 7`
# so the take is fixed, as the amc pin passes --seed 7.
RECIPES = [
    ("rw_default", "seed 7 | slice *1 | grid 2 | pick random"),
    ("rw_l_w_s_ss", "seed 7 | slice 150 | grid 4 | pick random | speed 1.0 | stretch 0.8"),
    ("rw_l_w_ss_long", "seed 7 | slice 600 | grid 9 | pick random | speed 2.4"),
    ("q_pat_tresillo", "seed 7 | grid 1 | pat tresillo"),
    ("q_ek_en", "seed 7 | grid 1 | euclid 3 8"),
    ("poly_pr_4_3", "seed 7 | grid 1 | poly 4 against 3"),
    ("lib_rv_analogue", "seed 7 | grid 1 | pick random | backwards 0.5"),
    ("rw_snap_sw_analogue", "seed 7 | grid 1 | euclid 7 16 | snap"),
    ("mirror", "seed 7 | grid 1 | euclid 3 8 | mirror"),
    ("mute", "seed 7 | grid 4 | pat tresillo | mute 1"),
    ("mix_nested", "seed 7 | mix \"grid 2 | euclid 3 8 | backwards 0.5\""),
]


def render(gk, script, workdir):
    out = os.path.join(workdir, "x.wav")
    proc = subprocess.run([gk, "-e", script, SOURCE, out],
                          stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"{script}: gk exit {proc.returncode}: {proc.stderr.strip()[-400:]}")
    with open(out, "rb") as fh:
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
    with tempfile.TemporaryDirectory(prefix="langpin-") as workdir:
        try:
            for name, script in RECIPES:
                hashes[name] = render(args.gk, script, workdir)
        except RuntimeError as err:
            print(f"UNKNOWN: {err}")
            return 1

    if args.record:
        doc = {
            "source": "tests/reference/hallucination/real_rhythm_100bpm.wav",
            "recorded_from": "bee8b62",
            "recipes": [{"name": n, "script": s, "sha256": hashes[n]} for n, s in RECIPES],
        }
        with open(GOLDEN, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2)
            fh.write("\n")
        print(f"recorded {len(RECIPES)} recipes to {GOLDEN}")
        return 0

    with open(GOLDEN, encoding="utf-8") as fh:
        golden = {r["name"]: r["sha256"] for r in json.load(fh)["recipes"]}
    diff = [n for n, _ in RECIPES if golden.get(n) != hashes[n]]
    for name, script in RECIPES:
        mark = "DIFF" if name in diff else "SAME"
        print(f"{mark} {name}: {hashes[name][:16]} vs {golden.get(name, 'missing')[:16]}  [{script}]")
    if diff:
        print(f"RED: {len(diff)} of {len(RECIPES)} recipes changed: {', '.join(diff)}")
        return 2
    print(f"GREEN: {len(RECIPES)} of {len(RECIPES)} recipes identical to the golden")
    return 0


if __name__ == "__main__":
    sys.exit(main())
