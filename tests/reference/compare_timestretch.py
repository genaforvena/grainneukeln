"""Compare a time-stretch output directory with the seam 5 golden.

Owned by oracle. Tolerances are fixed in tests/reference/TOLERANCES.md ("Seam 5 — time stretch").
Usage:
  .venv/bin/python tests/reference/compare_timestretch.py RUST_DIR
RUST_DIR must hold the files named in tests/reference/timestretch/manifest.json (stretch_*.wav),
written by the Rust side with the same input sample rate and float32 samples.
Exit 0 GREEN (all cases pass), 2 RED (any case fails), 1 for a missing or unreadable input.
Verdict per case printed as one line; never loosen MAX_ABS_DIFF after a failing result.
"""
import json
import os
import sys

import numpy as np
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
GOLD = os.path.join(HERE, "timestretch")
MAX_ABS_DIFF = 1e-4


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 1
    rust_dir = argv[1]
    with open(os.path.join(GOLD, "manifest.json"), encoding="utf-8") as f:
        manifest = json.load(f)
    red = False
    for case in manifest["cases"]:
        if case["kind"] != "stretch":
            continue
        name = case["file"]
        gold_path = os.path.join(GOLD, name)
        rust_path = os.path.join(rust_dir, name)
        if not os.path.exists(rust_path):
            print(f"MISSING {name}")
            return 1
        gold, gsr = sf.read(gold_path, dtype="float32")
        out, osr = sf.read(rust_path, dtype="float32")
        if gsr != osr or out.ndim != 1:
            print(f"RED {name}: sample rate {osr} (want {gsr}) or not mono")
            red = True
            continue
        if out.shape[0] != case["expected_samples"]:
            print(f"RED {name}: length {out.shape[0]} (want {case['expected_samples']})")
            red = True
            continue
        diff = float(np.max(np.abs(out.astype(np.float64) - gold.astype(np.float64))))
        ok = diff <= MAX_ABS_DIFF
        red = red or not ok
        print(f"{'GREEN' if ok else 'RED'} {name}: length ok, max_abs_diff={diff:.3e} (limit {MAX_ABS_DIFF:g})")
    return 2 if red else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
