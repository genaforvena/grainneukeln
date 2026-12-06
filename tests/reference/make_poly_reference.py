"""Poly golden (oracle, W1 seam "polyrhythm", mode `poly`, default streams = 3 against 4).

Owned by oracle. Fixture F1 (tests/reference/m1/m1_F1_canonical.wav), seed 0, sample_length 120 ms,
speed 1.0, sample_speed 1.0, default channels (one raw bypass 0..15000), default poly streams (None).
Records frame count (exact), first 4096 int16 samples (|rust - python| <= 4 LSB), their sha256 (human
reader only) and the slice_source grain log in draw order (start_ms, length_ms), which is exact.

Run from the repo root:  .venv/bin/python tests/reference/make_poly_reference.py
Writes tests/reference/poly_golden.json (committed) and /mnt/mishe-scratch/grainneukeln/poly_ref/ (WAV, not committed).
Tolerances: tests/reference/TOLERANCES.md ("Poly 3 against 4"). Never regenerate to match a Rust render.
"""
import hashlib
import json
import os
import random
import sys

import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "tests"))
sys.path.insert(0, os.path.join(ROOT, "tests", "reference"))

import librosa  # noqa: E402
from pydub import AudioSegment  # noqa: E402

from automixer.config import AutoMixerConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402
import make_m1_reference as m1  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
GOLDEN = os.path.join(HERE, "poly_golden.json")
OUT = "/mnt/mishe-scratch/grainneukeln/poly_ref"
SEED = 0
HEAD = 4096


def main():
    m1._install_grain_recorder()
    path, _ = m1._fixture_f1()
    src = AudioSegment.from_wav(path)
    beats = m1._pipeline_beats(src)
    m1.GRAINS.clear()
    cfg = AutoMixerConfig(src, beats, sample_length=120, mode="poly", sample_speed=1.0, speed=1.0,
                          seed=SEED, env_pct=0)  # default channels; channels_config=[] is silence
    # Every random.choice draw of the run, in order: [number of candidates, chosen value]. The poly
    # mixer picks each grain's start with random.choice (automixer/mixers/poly_mixer.py), not with a
    # slice_source call, so the grain log above is empty and this is the draw-order check.
    real_choice = random.choice
    choice_log = []

    def logged_choice(seq):
        picked = real_choice(seq)
        choice_log.append([len(seq), int(picked) if isinstance(picked, (int, np.integer)) else picked])
        return picked

    random.choice = logged_choice
    try:
        mix = AutoMixerRunner().run(cfg)
    finally:
        random.choice = real_choice
    grains = [list(g) for g in m1.GRAINS]
    frames = int(mix.frame_count())
    all_samples = np.array(mix.get_array_of_samples(), dtype="<i2")
    if not np.any(all_samples):
        raise RuntimeError("poly render is silent; the golden would be meaningless")
    samples = all_samples[:HEAD]
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, "poly3v4_F1_seed0.wav"), format="wav")
    golden = {
        "generator": "tests/reference/make_poly_reference.py",
        "command": ".venv/bin/python tests/reference/make_poly_reference.py",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "mode": "poly",
        "streams": "default (3 against 4)",
        "seed": SEED,
        "sample_length_ms": 120,
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "head_samples": HEAD,
        "head_sha256_i16le": hashlib.sha256(samples.tobytes()).hexdigest(),
        "head_i16le": samples.tolist(),
        "slice_source_calls_start_ms_len_ms": grains,
        "random_choice_log_candidates_chosen": choice_log,
    }
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"frames={frames} calls={len(grains)} sha={golden['head_sha256_i16le'][:16]}")


if __name__ == "__main__":
    main()
