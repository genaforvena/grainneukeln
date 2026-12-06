"""Band-pass rw golden (oracle, parity row "Band filter string", `amc c 200 3000`).

Owned by oracle. Renders the Python default mixer `rw` on fixture F1 (tests/reference/m1/m1_F1_canonical.wav,
seed 0, the same config as the M1 reference) with ONE non-bypass band channel `c 200 3000`, and records:
  - frame count of the finished mix
  - first 4096 mono int16 samples (the mix is stereo-free: F1 is mono 22050 Hz)
  - the slice_source call log for a TWO-channel run (raw band 0..15000 first, then 200..3000), i.e. the
    per-channel start_cut draw order that the Rust rw path must reproduce if it ever adds band channels.

Run from the repo root:  .venv/bin/python tests/reference/make_band_pass_rw_reference.py
Writes:
  tests/reference/band_pass_rw_golden.json   (small, committed)
  /mnt/mishe-scratch/grainneukeln/bpf_rw/    (Python WAV renders, never committed)

Tolerances are fixed in tests/reference/TOLERANCES.md ("Band filter rw"), BEFORE any Rust comparison.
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
GOLDEN = os.path.join(HERE, "band_pass_rw_golden.json")
OUT = "/mnt/mishe-scratch/grainneukeln/bpf_rw"
SEED = 0
HEAD = 4096


def _render(src_seg, beats, channels):
    m1.GRAINS.clear()
    cfg = AutoMixerConfig(src_seg, beats, sample_length=120, mode="rw", sample_speed=1.0,
                          speed=1.0, window_divider=4, channels_config=channels, seed=SEED,
                          env_pct=0)
    return AutoMixerRunner().run(cfg)


def main():
    m1._install_grain_recorder()
    path, _ = m1._fixture_f1()
    src = AudioSegment.from_wav(path)
    beats = m1._pipeline_beats(src)

    # One band channel, bypass false: the case asked for in the Rust mailbox (message #76).
    mix = _render(src, beats, [ChannelConfig(200, 3000, bypass=False)])
    frames = int(mix.frame_count())
    samples = np.array(mix.get_array_of_samples(), dtype="<i2")[:HEAD]
    head_sha = hashlib.sha256(samples.tobytes()).hexdigest()
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, "band200_3000_F1_seed0.wav"), format="wav")

    # Two channels: the per-channel start_cut order (grain log = slice_source calls in draw order).
    _render(src, beats, [ChannelConfig(0, 15000, bypass=True), ChannelConfig(200, 3000, bypass=False)])
    two_ch_grains = [list(g) for g in m1.GRAINS]

    golden = {
        "generator": "tests/reference/make_band_pass_rw_reference.py",
        "command": ".venv/bin/python tests/reference/make_band_pass_rw_reference.py",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "mode": "rw",
        "seed": SEED,
        "sample_length_ms": 120,
        "channels": [{"low": 200, "high": 3000, "bypass": False}],
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "head_samples": HEAD,
        "head_sha256_i16le": head_sha,
        "head_i16le": samples.tolist(),
        "two_channel_order": {
            "channels": [{"low": 0, "high": 15000, "bypass": True},
                         {"low": 200, "high": 3000, "bypass": False}],
            "slice_source_calls_start_ms_len_ms": two_ch_grains,
            "note": "start_cut is drawn per channel in channels_config order via random.choice(window); "
                    "maybe_reverse draws on the same random module between them.",
        },
    }
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"frames={frames} head_sha256={head_sha[:16]} two_ch_calls={len(two_ch_grains)}")


if __name__ == "__main__":
    main()
