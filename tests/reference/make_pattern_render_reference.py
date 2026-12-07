"""pattern render golden (oracle): the Python `amc m q pat ...` render on fixture F1.

Owned by oracle. Run from the repository root with the venv interpreter under `-I`:

    .venv/bin/python -I tests/reference/make_pattern_render_reference.py

It drives the real Python path: `SampleCutter.config_automix(LINE)` (the same call the CLI makes),
then `AutoMixerRunner().run(cutter.auto_mixer_config)` (what `am` runs). The beats are the cutter's
own `_detect_beats()`, exactly as the CLI sees them.

Case: `amc m q pat clave32 rot 4 seed 24204` (requested by porter #282), F1 mono 22050 Hz.

Writes tests/reference/pattern_render_golden.json with:
  - frames, frame_rate, channel_count of the RAW mixer output (before `_save_mix` loudness),
  - full_sha256_i16le of the raw output (exact PCM equality is the tolerance),
  - head_i16le: the first 4096 raw int16 samples (for diff reading),
  - the slice_source grain log and the random.choice log (draw order).
Also records the sha of the `_save_mix` loudness-normalised output for the record only.
Never regenerate this to match a Rust render. A Rust mismatch means the Rust side is wrong until diagnosed.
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

from automixer.runner import AutoMixerRunner  # noqa: E402
from cutter.sample_cut_tool import SampleCutter  # noqa: E402
from cutter.sample_cut_tool import normalize_loudness  # noqa: E402
import make_m1_reference as m1  # noqa: E402
import make_w1_reference as w1  # noqa: E402

LINE = "amc m q pat clave32 rot 4 seed 24204"
HEAD = 4096
OUT_DIR = "/mnt/mishe-scratch/grainneukeln/pattern_render_ref"
OUT_JSON = os.path.join(ROOT, "tests", "reference", "pattern_render_golden.json")


def build_golden(line):
    path, _ = m1._fixture_f1()
    os.makedirs(OUT_DIR, exist_ok=True)
    cutter = SampleCutter(path, os.path.join(OUT_DIR, "unused"))
    if not cutter.config_automix(line):
        raise SystemExit(f"config_automix rejected {line!r}; the golden would be meaningless")
    cfg = cutter.auto_mixer_config

    w1._install_w1_grain_recorder()
    m1.GRAINS.clear()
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

    all_samples = np.array(mix.get_array_of_samples(), dtype="<i2")
    if not np.any(all_samples):
        raise RuntimeError("render is silent; the golden would be meaningless")
    normalised = normalize_loudness(mix)
    norm_samples = np.array(normalised.get_array_of_samples(), dtype="<i2")

    golden = {
        "generator": "tests/reference/make_pattern_render_reference.py",
        "command": f".venv/bin/python -I tests/reference/make_pattern_render_reference.py",
        "line": line,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "beats_source": "SampleCutter._detect_beats() (the CLI's own beats)",
        "beats_ms": [float(b) for b in cfg.beats],
        "frame_rate": int(mix.frame_rate),
        "channel_count": int(mix.channels),
        "frames": int(mix.frame_count()),
        "head_samples": HEAD,
        "full_sha256_i16le": hashlib.sha256(all_samples.tobytes()).hexdigest(),
        "head_i16le": all_samples[:HEAD].tolist(),
        "normalised_full_sha256_i16le_record_only": hashlib.sha256(norm_samples.tobytes()).hexdigest(),
        "slice_source_calls_start_ms_len_ms": [list(g) for g in m1.GRAINS],
        "random_choice_log_candidates_chosen": choice_log,
        "config": {
            "mode": cfg.mode if isinstance(cfg.mode, str) else None,
            "sample_length": cfg.sample_length,
            "cycle_beats": cfg.cycle_beats,
            "pattern": cfg.pattern,
            "pattern_label": cfg.pattern_label,
            "seed": cfg.seed,
            "env_pct": cfg.env_pct,
            "sample_speed": cfg.sample_speed,
            "speed": cfg.speed,
        },
    }
    return golden


def write(golden, out_json):
    with open(out_json, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(golden, fh, indent=1)
        fh.write("\n")
    print(f"wrote {out_json}: frames={golden['frames']} sha={golden['full_sha256_i16le'][:16]} "
          f"grains={len(golden['slice_source_calls_start_ms_len_ms'])} choices={len(golden['random_choice_log_candidates_chosen'])}")


def main():
    write(build_golden(LINE), OUT_JSON)


if __name__ == "__main__":
    main()
