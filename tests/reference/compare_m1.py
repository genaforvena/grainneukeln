"""Milestone M1 comparator (oracle). Compares one rendered WAV with the committed golden
(`m1_golden.json`) and prints one verdict line per metric. Metrics and tolerances: TOLERANCES.md, M1.

Usage: compare_m1.py <rendered.wav> <case, e.g. F2_seed0> [grain_log.tsv]
grain_log.tsv is the renderer's --dump-grains output (`window start_ms length_ms` per line). Without it the
grain-length metric is UNKNOWN.
Exit: 0 every metric GREEN, 2 any metric RED, 3 UNKNOWN (missing golden or WAV, or an unmeasurable metric).
"""
import json
import os
import sys

import numpy as np
import librosa
import soundfile as sf

sys.path.insert(0, os.path.dirname(__file__))
from make_m1_reference import beat_f_measure, _rms_db, _corr  # noqa: E402

GOLDEN = os.path.join(os.path.dirname(__file__), "m1_golden.json")


def _measure(path):
    x, sr = sf.read(path, dtype="float64")
    if x.ndim > 1:
        x = x.mean(axis=1)
    tempo, frames = librosa.beat.beat_track(y=x.astype(np.float32), sr=sr)
    return {"fc": len(x), "frame_rate": sr, "tempo": float(np.atleast_1d(tempo)[0]),
            "beat_times": librosa.frames_to_time(frames, sr=sr), "rms_db": _rms_db(x, sr), "sr": sr}


def main(argv):
    if len(argv) not in (3, 4):
        print("UNKNOWN usage: compare_m1.py <rendered.wav> <case> [grain_log.tsv]")
        return 3
    wav, case = argv[1], argv[2]
    try:
        cases = json.load(open(GOLDEN))["cases"]
        golden = cases[case]
        # the seed null is stored on the fixture's seed0 case only (null_*_seed01)
        null_src = cases[case.split("_seed")[0] + "_seed0"]
        for k in [k for k in null_src if k.startswith("null_")]:
            golden.setdefault(k, null_src[k])
    except (OSError, KeyError, ValueError) as e:
        print(f"UNKNOWN golden {case}: {e}")
        return 3
    if not os.path.exists(wav):
        print(f"UNKNOWN rendered WAV missing: {wav}")
        return 3
    try:
        m = _measure(wav)
    except Exception as e:  # unreadable render is UNKNOWN, not GREEN
        print(f"UNKNOWN decode {wav}: {e}")
        return 3

    verdicts = []
    # 1 frame count and rate: exact
    ok = m["fc"] == golden["fc"] and m["frame_rate"] == golden["frame_rate"]
    verdicts.append(("fc", "GREEN" if ok else "RED", f"fc {m['fc']} vs {golden['fc']}, rate {m['frame_rate']} vs {golden['frame_rate']}"))
    # 2 tempo ratio
    ratio = m["tempo"] / golden["tempo"]
    d, d_null = abs(ratio - 1), abs(golden["null_tempo_ratio_seed01"] - 1)
    tol = max(0.01, d_null)
    verdicts.append(("tempo", "GREEN" if d <= tol else "RED", f"ratio {ratio:.4f}, |d|={d:.4f} <= {tol:.4f}"))
    # 3 beat F-measure
    f = beat_f_measure(golden["beat_times"], m["beat_times"], window=0.07)
    floor = min(0.90, golden["null_beat_f_seed01"] - 0.05)
    verdicts.append(("beat_f", "GREEN" if f >= floor else "RED", f"F {f:.3f} >= {floor:.3f}"))
    # 4 grain-length histogram: 10 ms bins over 0-1000 ms, L1 of the normalised histograms <= 0.10
    if len(argv) == 4 and os.path.exists(argv[3]) and "grain_lengths_ms" in golden:
        rust_len = [int(line.split()[2]) for line in open(argv[3]) if line.strip()]
        py_len = golden["grain_lengths_ms"]
        if not rust_len or not py_len:
            verdicts.append(("grain_hist", "UNKNOWN", "empty grain log on one side"))
        else:
            edges = np.arange(0, 1001, 10)
            hr = np.histogram(np.clip(rust_len, 0, 999.9), bins=edges)[0] / len(rust_len)
            hp = np.histogram(np.clip(py_len, 0, 999.9), bins=edges)[0] / len(py_len)
            l1 = float(np.abs(hr - hp).sum())
            verdicts.append(("grain_hist", "GREEN" if l1 <= 0.10 else "RED",
                             f"L1 {l1:.4f} <= 0.1000 (rust {len(rust_len)} grains, python {len(py_len)})"))
    else:
        verdicts.append(("grain_hist", "UNKNOWN", "no grain log given or golden lacks grain_lengths_ms (TOLERANCES.md M1 metric 4)"))
    # 5 RMS-envelope correlation
    r = _corr(np.asarray(golden["rms_db"]), m["rms_db"])
    rfloor = min(0.90, golden["null_rms_corr_seed01"] - 0.05)
    verdicts.append(("rms_corr", "GREEN" if r >= rfloor else "RED", f"r {r:.4f} >= {rfloor:.4f}"))

    for name, v, detail in verdicts:
        print(f"{v} {name} {case}: {detail}")
    if any(v == "RED" for _, v, _ in verdicts):
        return 2
    if any(v == "UNKNOWN" for _, v, _ in verdicts):
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
