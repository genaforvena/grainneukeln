"""Band-pass stretched golden (oracle, parity row "Band filter string, c with ss", `amc c 200 3000 ss 2`).

Owned by oracle. Requested by porter (mailbox #82) before the Rust side ports `c` with `ss`.
Same config as band_pass_rw_golden.json (fixture F1, seed 0, rw, sample_length 120 ms, window_divider 4,
speed 1.0, env_pct 0, one channel 200..3000 bypass false) EXCEPT sample_speed = 2.0 (`ss 2`).

Records:
  - frame count of the finished mix (exact)
  - first 4096 mono int16 samples and their sha256 (tolerance: |rust - python| <= 4 LSB, as for band rw)
  - grain log (slice_source calls, start_ms and length_ms) of the single-band render, in draw order
  - grain log of the TWO-channel render (raw 0..15000 bypass, then 200..3000) with ss 2: the per-channel
    start_cut order that the porter needs for `c raw` and the multi-band start order.

Run from the repo root:  .venv/bin/python tests/reference/make_band_pass_ss2_reference.py
Writes:
  tests/reference/band_pass_ss2_golden.json   (small, committed)
  /mnt/mishe-scratch/grainneukeln/bpf_ss2/    (Python WAV renders, never committed)

Tolerances: tests/reference/TOLERANCES.md ("Band filter ss 2"), fixed before any Rust comparison.
Never regenerate this golden to make a failing Rust result pass.
"""
import hashlib
import json
import os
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

HERE = os.path.dirname(os.path.abspath(__file__))
GOLDEN = os.path.join(HERE, "band_pass_ss2_golden.json")
OUT = "/mnt/mishe-scratch/grainneukeln/bpf_ss2"
SEED = 0
HEAD = 4096
SAMPLE_SPEED = 2.0


def _render(src_seg, beats, channels):
    m1.GRAINS.clear()
    cfg = AutoMixerConfig(src_seg, beats, sample_length=120, mode="rw", sample_speed=SAMPLE_SPEED,
                          speed=1.0, window_divider=4, channels_config=channels, seed=SEED,
                          env_pct=0)
    return AutoMixerRunner().run(cfg)


def main():
    m1._install_grain_recorder()
    path, _ = m1._fixture_f1()
    src = AudioSegment.from_wav(path)
    beats = m1._pipeline_beats(src)

    mix = _render(src, beats, [ChannelConfig(200, 3000, bypass=False)])
    single_grains = [list(g) for g in m1.GRAINS]
    frames = int(mix.frame_count())
    samples = np.array(mix.get_array_of_samples(), dtype="<i2")[:HEAD]
    head_sha = hashlib.sha256(samples.tobytes()).hexdigest()
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, "band200_3000_ss2_F1_seed0.wav"), format="wav")

    _render(src, beats, [ChannelConfig(0, 15000, bypass=True), ChannelConfig(200, 3000, bypass=False)])
    two_ch_grains = [list(g) for g in m1.GRAINS]

    golden = {
        "generator": "tests/reference/make_band_pass_ss2_reference.py",
        "command": ".venv/bin/python tests/reference/make_band_pass_ss2_reference.py",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "mode": "rw",
        "seed": SEED,
        "sample_length_ms": 120,
        "sample_speed": SAMPLE_SPEED,
        "channels": [{"low": 200, "high": 3000, "bypass": False}],
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "head_samples": HEAD,
        "head_sha256_i16le": head_sha,
        "head_i16le": samples.tolist(),
        "single_band_slice_source_calls_start_ms_len_ms": single_grains,
        "two_channel_order": {
            "channels": [{"low": 0, "high": 15000, "bypass": True},
                         {"low": 200, "high": 3000, "bypass": False}],
            "slice_source_calls_start_ms_len_ms": two_ch_grains,
            "note": "ss 2 render; start_cut drawn per channel in channels_config order via random.choice(window).",
        },
    }
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"frames={frames} head_sha256={head_sha[:16]} single_calls={len(single_grains)} "
          f"two_ch_calls={len(two_ch_grains)}")


if __name__ == "__main__":
    main()
