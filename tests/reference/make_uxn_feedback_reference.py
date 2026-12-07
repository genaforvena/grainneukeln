"""Closed-loop Uxn feedback golden (oracle): Python `automixer/uxn_stream.py` `_density_profile`
and `_measure_feedback_byte`, on two clips loaded the way `run_uxn_sequence` loads its cutter.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_uxn_feedback_reference.py

Clips:
  - seam2_click_120bpm_22050.wav: uniform 120 BPM clicks (already committed; written by make_seam2_reference.py).
  - uxn_feedback_varied_22050.wav: 10 s synthetic, seeded, licence-free. It is non-uniform on purpose:
    0-3 s 120 BPM clicks, 3-6 s noise only (almost no onsets), 6-8 s 240 BPM clicks, 8-10 s 90 BPM clicks.
    It makes the densities differ across the profile, so the modulo and the ceiling are exercised.

For each clip the golden holds: cutter.beats (ms), the profile positions and densities
(`_density_profile`), and the feedback byte for ticks 0..47 (`_measure_feedback_byte`). 47 > 24 profile
samples, so the modulo wraps past the profile length.

Tolerances (written before any Rust comparison; never loosen one after a failing result):
  - beats_ms: exact equality of every integer.
  - profile_positions_ms: exact equality.
  - densities: absolute difference <= 1e-6 per grain (values are stored rounded to 9 decimals).
  - feedback: exact equality of every byte.

Never regenerate to match a Rust result.
"""
import json
import os
import sys
import tempfile

import numpy as np
import soundfile as sf

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
HERE = os.path.join(ROOT, "tests", "reference")

from automixer import uxn_stream  # noqa: E402
from cutter.sample_cut_tool import SampleCutter  # noqa: E402

SR = 22050
SEED = 20261207
VARIED_WAV = os.path.join(HERE, "uxn_feedback_varied_22050.wav")
SEAM2_WAV = os.path.join(HERE, "seam2_click_120bpm_22050.wav")
OUT = os.path.join(HERE, "uxn_feedback_golden.json")
TICKS = list(range(48))


def _clicks(y, rng_unused, start_s, end_s, period_s, burst):
    period = int(round(SR * period_s))
    for start in range(int(start_s * SR), min(int(end_s * SR), len(y) - len(burst)), period):
        y[start:start + len(burst)] += burst


def make_varied_clip():
    rng = np.random.default_rng(SEED)
    n = 10 * SR
    y = 0.01 * rng.standard_normal(n)
    t = np.arange(int(0.02 * SR)) / SR
    burst = 0.8 * np.sin(2 * np.pi * 1000.0 * t) * np.exp(-t * 200.0)
    _clicks(y, None, 0.0, 3.0, 60.0 / 120.0, burst)
    # 3-6 s: noise only, no clicks.
    _clicks(y, None, 6.0, 8.0, 60.0 / 240.0, burst)
    _clicks(y, None, 8.0, 10.0, 60.0 / 90.0, burst)
    y = np.clip(y, -1.0, 1.0)
    pcm = np.round(y * 32767.0).astype(np.int16)
    sf.write(VARIED_WAV, pcm, SR, subtype="PCM_16")


def measure(wav_path):
    dest = tempfile.mkdtemp(prefix="uxn_feedback_")
    cutter = SampleCutter(wav_path, dest)
    positions, densities = uxn_stream._density_profile(cutter)
    feedback = [uxn_stream._measure_feedback_byte(cutter, tick=t) for t in TICKS]
    return {
        "wav": os.path.basename(wav_path),
        "duration_ms": len(cutter.audio),
        "beats_ms": [int(b) for b in cutter.beats],
        "profile_positions_ms": [int(p) for p in positions],
        "densities": [round(float(d), 9) for d in densities],
        "ticks": TICKS,
        "feedback": [int(b) for b in feedback],
    }


def main():
    if not os.path.isfile(VARIED_WAV):
        make_varied_clip()
    golden = {
        "source": "automixer/uxn_stream.py _density_profile, _measure_feedback_byte",
        "sr": SR,
        "seed": SEED,
        "sample_len_ms": uxn_stream._DENSITY_SAMPLE_MS,
        "max_profile_samples": uxn_stream._MAX_PROFILE_SAMPLES,
        "feedback_headroom": uxn_stream._FEEDBACK_HEADROOM,
        "tolerance": {"beats_ms": "exact", "profile_positions_ms": "exact",
                      "densities": "abs 1e-6", "feedback": "exact"},
        "clips": {
            "seam2": measure(SEAM2_WAV),
            "varied": measure(VARIED_WAV),
        },
    }
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(golden, fh, indent=1)
        fh.write("\n")
    for name, clip in golden["clips"].items():
        d = clip["densities"]
        print(f"{name}: beats={len(clip['beats_ms'])} grains={len(d)} "
              f"densities min={min(d) if d else None} max={max(d) if d else None} "
              f"feedback[0:16]={clip['feedback'][:16]}")
    print("wrote", os.path.basename(OUT))


if __name__ == "__main__":
    main()
