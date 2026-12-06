"""Grain-length reference at `amc l 250` (oracle). Renders the Python `rw` mode with sample_length=250 on
the M1 fixtures F1 and F3 at seed 0, and writes the grain lengths of every slice_source call.

The M1 golden (`m1_golden.json`) is fixed at 120 ms grains, so it cannot tell whether the Rust grain
length is honoured. This golden exercises a second length. Tolerance: TOLERANCES.md, "Grain length at l 250".

Run from the repo root: PYTHONPATH=. .venv/bin/python tests/reference/make_grain_l250_reference.py
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import make_m1_reference as m1  # noqa: E402  (fixtures, beats, grain recorder, render helpers)
from pydub import AudioSegment  # noqa: E402
from automixer.config import AutoMixerConfig, ChannelConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402

SAMPLE_LENGTH_MS = 250
SEED = 0
OUT = os.path.join(HERE, "grain_l250", "golden.json")


def _render_l250(src_seg, beats, seed):
    m1.GRAINS.clear()
    channels = [ChannelConfig(0, 15000, bypass=True)]
    cfg = AutoMixerConfig(src_seg, beats, sample_length=SAMPLE_LENGTH_MS, mode="rw", sample_speed=1.0,
                          speed=1.0, window_divider=4, channels_config=channels, seed=seed, env_pct=0)
    return AutoMixerRunner().run(cfg)


def main():
    m1._install_grain_recorder()
    fixtures = {"F1": m1._fixture_f1(), "F3": m1._fixture_f3()}
    golden = {"sample_length_ms": SAMPLE_LENGTH_MS, "seed": SEED, "cases": {}}
    for fid, (src_path, _) in fixtures.items():
        src = AudioSegment.from_file(src_path)
        beats = m1._pipeline_beats(src)
        mix = _render_l250(src, beats, SEED)
        lengths = [l for _, l in m1.GRAINS]
        golden["cases"][f"{fid}_seed{SEED}_l{SAMPLE_LENGTH_MS}"] = {
            "fc": int(mix.frame_count()), "grain_count": len(lengths),
            "grain_lengths_ms": lengths,
        }
        print(f"{fid} seed{SEED} l{SAMPLE_LENGTH_MS}: fc={mix.frame_count()} grains={len(lengths)} "
              f"lengths={sorted(set(lengths))}")
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as f:
        json.dump(golden, f, indent=2)
    print(f"wrote {os.path.relpath(OUT, os.path.join(HERE, '..', '..'))}")


if __name__ == "__main__":
    main()
