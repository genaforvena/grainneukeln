"""Per-grain speed goldens for the quantized (`q`) and poly mixers (oracle, parity rows "Per-grain speed"
on m q and m poly, requested by porter in chat #174).

Owned by oracle. Fixture F1 (tests/reference/m1/m1_F1_canonical.wav, 22050 Hz mono), seed 0, sample_length
120 ms, speed 1.0, env 0, NO band token (default channels: one raw pass-through band 0..15000), and
sample_speed = 2.0 (`ss 2`). Everything else is the CLI default for the mixer (q: euclid k 3 against n 8 with
fill on, as make_band_mixers_reference.py records; poly: default streams 3 against 4).

Cases:
  q_ss2     `amc m q ss 2 env 0 seed 0`      quantized mixer, per-grain stretch to 2x
  poly_ss2  `amc m poly ss 2 env 0 seed 0`   poly mixer, per-grain stretch to 2x

Writes tests/reference/<case>_golden.json: frames (exact), first 4096 int16 samples (tolerance 4 LSB,
tests/reference/TOLERANCES.md), sha256 (human reader only), the slice_source grain log (start_ms, length_ms)
in draw order, and the random.choice log (candidates, chosen) in draw order. Never regenerate a golden to
match a Rust render.
Run from the repo root:  .venv/bin/python tests/reference/make_ss_mixers_reference.py [case ...]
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
import make_w1_reference as w1  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = "/mnt/mishe-scratch/grainneukeln/ss_mixers_ref"
SEED = 0
HEAD = 4096

CASES = {
    "q_ss2": dict(mode="q", euclid_k=3, euclid_n=8, fill=True, sample_speed=2.0),
    "poly_ss2": dict(mode="poly", sample_speed=2.0),
}


def run_case(name, params, src, beats):
    w1._install_w1_grain_recorder()
    m1.GRAINS.clear()
    kwargs = dict(sample_length=120, speed=1.0, seed=SEED, env_pct=0)
    kwargs.update(params)
    real_choice = random.choice
    choice_log = []

    def logged_choice(seq):
        picked = real_choice(seq)
        choice_log.append([len(seq), int(picked) if isinstance(picked, (int, np.integer)) else picked])
        return picked

    random.choice = logged_choice
    try:
        mix = AutoMixerRunner().run(AutoMixerConfig(src, beats, **kwargs))
    finally:
        random.choice = real_choice
    grains = [list(g) for g in m1.GRAINS]
    frames = int(mix.frame_count())
    all_samples = np.array(mix.get_array_of_samples(), dtype="<i2")
    if not np.any(all_samples):
        raise RuntimeError(f"{name}: render is silent; the golden would be meaningless")
    samples = all_samples[:HEAD]
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, f"{name}_F1_seed0.wav"), format="wav")
    golden = {
        "generator": "tests/reference/make_ss_mixers_reference.py",
        "command": f".venv/bin/python tests/reference/make_ss_mixers_reference.py {name}",
        "cli_equivalent": (f"amc m {params['mode']} ss 2 env 0 seed 0"
                           + (" ek 3 en 8" if params["mode"] == "q" else "")),
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "case": name,
        "params": {k: v for k, v in params.items()},
        "seed": SEED,
        "sample_length_ms": 120,
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "head_samples": HEAD,
        "head_sha256_i16le": hashlib.sha256(samples.tobytes()).hexdigest(),
        "full_sha256_i16le": hashlib.sha256(all_samples.tobytes()).hexdigest(),
        "head_i16le": samples.tolist(),
        "slice_source_calls_start_ms_len_ms": grains,
        "random_choice_log_candidates_chosen": choice_log,
    }
    with open(os.path.join(HERE, f"{name}_golden.json"), "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"{name}: frames={frames} slice_calls={len(grains)} choices={len(choice_log)} "
          f"sha={golden['head_sha256_i16le'][:16]}")


def main(argv):
    names = argv[1:] or list(CASES)
    path, _ = m1._fixture_f1()
    src = AudioSegment.from_wav(path)
    beats = m1._pipeline_beats(src)
    for n in names:
        run_case(n, CASES[n], src, beats)


if __name__ == "__main__":
    main(sys.argv)
