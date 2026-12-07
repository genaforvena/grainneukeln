"""Band goldens for the quantized (`q`) and poly mixers (oracle, parity rows "Band filter" on m q and m poly).

Owned by oracle. Fixture F1 (tests/reference/m1/m1_F1_canonical.wav), seed 0, sample_length 120 ms,
speed 1.0, sample_speed 1.0, env 0. The CLI `c 200 3000` token REBUILDS channels_config from scratch
(docs/ALGORITHMS.md "config_automix"), so each case uses exactly one non-bypass channel 200..3000.

Cases:
  q_band200_3000_e3_8   `amc m q ek 3 en 8 c 200 3000 env 0 seed 0`  (fill on, the CLI default for ek/en)
  poly_band200_3000     `amc m poly c 200 3000 env 0 seed 0`         (default poly streams 3 against 4)

Writes tests/reference/<case>_golden.json with frames (exact), first 4096 int16 samples (tolerance 4 LSB,
fixed in tests/reference/TOLERANCES.md BEFORE any Rust comparison), sha256 (human reader only), and the
slice_source grain log (q) or the random.choice log (poly), in draw order.
Run from the repo root:  .venv/bin/python tests/reference/make_band_mixers_reference.py [case ...]
Never regenerate a golden to match a Rust render.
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

from automixer.config import AutoMixerConfig, ChannelConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402
import make_m1_reference as m1  # noqa: E402
import make_w1_reference as w1  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = "/mnt/mishe-scratch/grainneukeln/band_mixers_ref"
SEED = 0
HEAD = 4096

CASES = {
    "q_band200_3000_e3_8": dict(mode="q", euclid_k=3, euclid_n=8, fill=True),
    "poly_band200_3000": dict(mode="poly"),
}


def run_case(name, params, src, beats):
    w1._install_w1_grain_recorder()
    m1.GRAINS.clear()
    channels = [ChannelConfig(200, 3000, bypass=False)]
    kwargs = dict(sample_length=120, sample_speed=1.0, speed=1.0, seed=SEED, env_pct=0,
                  channels_config=channels)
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
        "generator": "tests/reference/make_band_mixers_reference.py",
        "command": f".venv/bin/python tests/reference/make_band_mixers_reference.py {name}",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "case": name,
        "params": dict(params, channels="one non-bypass band 200..3000", env_pct=0),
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
