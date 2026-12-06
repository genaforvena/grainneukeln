"""M1 distributional reference (oracle, owner option b). For each fixture, renders the Python `rw_nobpf`
mode for seeds 0..39 and records fc, librosa tempo and beat count per seed. Criteria: TOLERANCES.md, section
"Milestone M1 — distributional gate over 40 seeds".

Run from the repo root: PYTHONPATH=. .venv/bin/python tests/reference/make_m1_dist40_reference.py F1 F2 F3
Writes tests/reference/m1_dist40_golden.json (merged per fixture). Renders go to the scratch site, never committed.
"""
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from make_m1_reference import (M1, REF, OUT, _pipeline_beats, _render, _mono_float, _beats)  # noqa: E402
from pydub import AudioSegment  # noqa: E402
import soundfile as sf  # noqa: E402

GOLDEN = os.path.join(HERE, "m1_dist40_golden.json")
FIXTURES = {
    "F1": os.path.join(M1, "m1_F1_canonical.wav"),
    "F2": os.path.join(REF, "seam2_click_120bpm_22050.wav"),
    "F3": os.path.join(M1, "m1_F3_click90_44k.wav"),
}
SEEDS = range(40)


def main(argv):
    ids = argv[1:] or list(FIXTURES)
    golden = json.load(open(GOLDEN)) if os.path.exists(GOLDEN) else {"seeds": list(SEEDS), "fixtures": {}}
    out_dir = os.path.join(OUT, "dist40")
    os.makedirs(out_dir, exist_ok=True)
    for fid in ids:
        src = AudioSegment.from_file(FIXTURES[fid])
        beats = _pipeline_beats(src)
        rows = []
        for seed in SEEDS:
            mix = _render(src, beats, seed)
            x, sr = _mono_float(mix)
            out = os.path.join(out_dir, f"m1_{fid}_seed{seed}_python.wav")
            sf.write(out, x.astype(np.float32), sr, subtype="PCM_16")
            x, sr = sf.read(out, dtype="float64")
            tempo, bt = _beats(x, sr)
            rows.append({"seed": seed, "fc": int(len(x)), "frame_rate": int(sr),
                         "tempo": round(tempo, 6), "beats": int(len(bt))})
        golden["fixtures"][fid] = {"rows": rows}
        print(fid, "done", len(rows), "seeds")
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=2)
    print("wrote", GOLDEN)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
