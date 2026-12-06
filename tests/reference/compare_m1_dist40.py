"""M1 distributional comparator (oracle, owner option b). Criteria and tolerances: TOLERANCES.md, section
"Milestone M1 — distributional gate over 40 seeds". Golden: m1_dist40_golden.json (written by
make_m1_dist40_reference.py).

Usage: compare_m1_dist40.py <rust_root> <fixture F1|F2|F3>
<rust_root>/<fixture>/s<N>/*.wav is one render per seed for N in 0..39 (grainneukeln-cli ... amc --seed N).
Prints one verdict line per criterion. Exit: 0 PASS, 2 RED (any criterion fails), 3 UNKNOWN (missing golden,
missing or unreadable render, or a seed with no render).
"""
import glob
import json
import os
import statistics
import sys

import librosa
import numpy as np
import soundfile as sf
from scipy.stats import ks_2samp

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "m1_dist40_golden.json")
# Rust renders: seeds 0..39 (TOLERANCES.md, revision 2026-12-06 16:3x). Python reference: all rows in the golden (200).
RUST_SEEDS = range(40)
# Owner amendment (DM #70, TOLERANCES.md "Owner amendment 2026-12-06"): criteria 2 and 4 are two-sample KS tests.
KS_P_MIN = 0.01


def _measure(path):
    x, sr = sf.read(path, dtype="float64")
    if x.ndim > 1:
        x = x.mean(axis=1)
    tempo, frames = librosa.beat.beat_track(y=x.astype(np.float32), sr=sr)
    return {"fc": int(len(x)), "frame_rate": int(sr), "tempo": float(np.atleast_1d(tempo)[0]),
            "beats": int(len(frames))}


def main(argv):
    if len(argv) != 3:
        print("UNKNOWN usage: compare_m1_dist40.py <rust_root> <F1|F2|F3>")
        return 3
    root, fid = argv[1], argv[2]
    try:
        py_rows = json.load(open(GOLDEN))["fixtures"][fid]["rows"]
    except (OSError, KeyError, ValueError) as e:
        print(f"UNKNOWN golden {fid}: {e}")
        return 3
    py_fc = {r["fc"] for r in py_rows}
    py_tempo = [r["tempo"] for r in py_rows]
    py_beats = [r["beats"] for r in py_rows]
    rs = []
    for s in RUST_SEEDS:
        wavs = glob.glob(os.path.join(root, fid, f"s{s}", "*.wav"))
        if len(wavs) != 1:
            print(f"UNKNOWN render missing for {fid} seed {s} under {root}")
            return 3
        try:
            rs.append(dict(seed=s, **_measure(wavs[0])))
        except Exception as e:  # unreadable render is UNKNOWN, not GREEN
            print(f"UNKNOWN decode {fid} seed {s}: {e}")
            return 3
    verdicts = []
    rust_fc = {r["fc"] for r in rs}
    ok = rust_fc == py_fc
    verdicts.append(("fc", ok, f"rust fc {sorted(rust_fc)} vs python {sorted(py_fc)} (exact)"))
    lo, hi = min(py_tempo), max(py_tempo)
    bad_t = [round(r["tempo"], 3) for r in rs if not lo <= r["tempo"] <= hi]
    # Diagnostic only (superseded gate, kept for the record): min..max range
    verdicts_diag = [("tempo_range_diag", not bad_t,
                      f"rust tempo {min(r['tempo'] for r in rs):.2f}..{max(r['tempo'] for r in rs):.2f} "
                      f"inside python {lo:.2f}..{hi:.2f}; outside: {bad_t or 'none'}")]
    ks_t = ks_2samp([r["tempo"] for r in rs], py_tempo)
    verdicts.append(("tempo_ks", ks_t.pvalue >= KS_P_MIN,
                     f"KS rust(40) vs python(200) tempo D={ks_t.statistic:.4f} p={ks_t.pvalue:.4f} >= {KS_P_MIN}"))
    med_r = statistics.median(r["tempo"] for r in rs)
    med_p = statistics.median(py_tempo)
    d = abs(med_r / med_p - 1)
    verdicts.append(("tempo_median", d <= 0.10, f"rust median {med_r:.2f} vs python {med_p:.2f}, |d|={d:.4f} <= 0.1000"))
    blo, bhi = min(py_beats), max(py_beats)
    bad_b = [r["beats"] for r in rs if not blo <= r["beats"] <= bhi]
    verdicts_diag.append(("beats_range_diag", not bad_b,
                          f"rust beats {min(r['beats'] for r in rs)}..{max(r['beats'] for r in rs)} "
                          f"inside python {blo}..{bhi}; outside: {bad_b or 'none'}"))
    ks_b = ks_2samp([r["beats"] for r in rs], py_beats)
    verdicts.append(("beats_ks", ks_b.pvalue >= KS_P_MIN,
                     f"KS rust(40) vs python(200) beats D={ks_b.statistic:.4f} p={ks_b.pvalue:.4f} >= {KS_P_MIN}"))
    for name, good, detail in verdicts:
        print(f"{'GREEN' if good else 'RED'} {name} {fid}: {detail}")
    for name, good, detail in verdicts_diag:
        print(f"DIAG {name} {fid} ({'would pass' if good else 'would fail'}): {detail}")
    return 0 if all(g for _, g, _ in verdicts) else 2  # diagnostics never gate


if __name__ == "__main__":
    sys.exit(main(sys.argv))
