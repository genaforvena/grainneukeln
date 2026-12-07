"""Per-grain speed goldens for the quantized mixer `m q` with `ss` at the CLI defaults (oracle, requested by
porter in chat #429). Parity row "amc m q with ss" (Rust refuses at crates/gk-cli/src/main.rs, "UNSUPPORTED:
amc m q with ss").

Owned by oracle. Source: fixture F1 (tests/reference/m1/m1_F1_canonical.wav, 22050 Hz mono), the standard
fixture of the M1 family. Seed 24204. Grain length is the amc default: Python `sample_cut_tool` sets
`sample_length = beat` on load, so it is `int(beat_interval(beats))` (Rust truncates the same way, `as i64`).
Pattern: `ek 3 en 8`, fill on, swing 0, snap off, `ss 2`. Two cases differ only in envelope:
  mq_ss2_env0   `amc m q ek 3 en 8 ss 2 env 0 seed 24204`
  mq_ss2_env8   `amc m q ek 3 en 8 ss 2 env 8 seed 24204`   (envelope runs after the stretch)

Question the golden answers (porter): does the overlay start use the nominal or the stretched grain length?
Python quantized_mixer.py stretches each grain (`_create_grain`, change_audioseg_tempo) and only then
collects (round(pos + offset), grain). The per-grain log records, in draw order:
  - slice: (start_ms, cut_ms) of each `slice_source` call (cut_ms is the pre-stretch slice length),
  - place: (place_ms, frames) of each grain handed to `overlay_bit_identical`, where frames is the STRETCHED
    grain length in frames and place_ms is round(slot pos + offset),
  - grid: the slot positions returned by `grid_slots`, and the canvas length in frames.
Pydub's len() is in ms, so frames come from frame_count().

Observed (not in the spec, found by this golden): with env 8 the stretched grain shrinks from 540 to 529
frames (both cases place the same slots; only the envelope differs). Cause: apply_envelope's pydub
fade_in/fade_out slice in whole ms, so a 540-frame (24 ms) grain comes back as 529 frames (verified on a
synthetic 540-frame segment: 540 -> 529 at pct 8; 1080 frames unchanged). Rust must reproduce the ms floor.

Writes tests/reference/<case>_golden.json: frames (exact), canvas frames, first HEAD int16 samples (exact
integers; a Rust render must match them within 4 LSB per tests/reference/TOLERANCES.md), sha256 of the
whole render (human reader only), and the per-grain log above. The WAV itself goes to the scratch dir, not
the repo (repo hygiene: no audio outputs under tests/). Never regenerate a golden to match a Rust render.

Run from the repo root:  .venv/bin/python -I tests/reference/make_mq_ss_reference.py [case ...]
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

import automixer.mixers.quantized_mixer as qm  # noqa: E402
from cutter.sample_cut_tool import normalize_loudness  # noqa: E402
from automixer.config import AutoMixerConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402
from automixer.utils import beat_interval  # noqa: E402
import make_m1_reference as m1  # noqa: E402
import make_w1_reference as w1  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = "/mnt/mishe-scratch/grainneukeln/mq_ss_ref"
SEED = 24204
HEAD = 4096

CASES = {
    "mq_ss2_env0": dict(sample_speed=2.0, env_pct=0),
    "mq_ss2_env8": dict(sample_speed=2.0, env_pct=8),
}


def run_case(name, params, src, beats):
    w1._install_w1_grain_recorder()
    m1.GRAINS.clear()
    grain_len = int(beat_interval(beats))

    slices = []          # per _create_grain call: (start_ms, cut_ms, stretched_frames or None)
    grid = []            # slot positions from grid_slots
    placed = []          # per grain handed to overlay: (place_ms, frames)
    canvas = {}

    real_grid_slots = qm.grid_slots
    real_overlay = qm.overlay_bit_identical
    real_create = qm.QuantizedAutoMixer._create_grain

    def logged_grid_slots(*a, **k):
        out = real_grid_slots(*a, **k)
        grid[:] = [float(s) for s in out]
        return out

    def logged_create(self, config, onsets, grain_len_, snap=False, candidates=None):
        before = len(m1.GRAINS)
        g = real_create(self, config, onsets, grain_len_, snap=snap, candidates=candidates)
        calls = [(int(s), int(l)) for s, l in m1.GRAINS[before:]]
        frames = int(g.frame_count()) if g is not None and len(g) > 0 else None
        slices.append({"slice_calls": calls, "frames": frames})
        return g

    def logged_overlay(canvas_ms, grains_at_pos, **kw):
        canvas["canvas_ms"] = int(canvas_ms)
        for pos, g in grains_at_pos:
            placed.append((int(pos), int(g.frame_count())))
        return real_overlay(canvas_ms, grains_at_pos, **kw)

    qm.grid_slots = logged_grid_slots
    qm.overlay_bit_identical = logged_overlay
    qm.QuantizedAutoMixer._create_grain = logged_create
    try:
        cfg = AutoMixerConfig(src, beats, mode="q", euclid_k=3, euclid_n=8, fill=True,
                              sample_length=grain_len, speed=1.0, seed=SEED,
                              env_pct=params["env_pct"], sample_speed=params["sample_speed"])
        mix = AutoMixerRunner().run(cfg)
    finally:
        qm.grid_slots = real_grid_slots
        qm.overlay_bit_identical = real_overlay
        qm.QuantizedAutoMixer._create_grain = real_create

    all_samples = np.array(mix.get_array_of_samples(), dtype="<i2")
    if not np.any(all_samples):
        raise RuntimeError(f"{name}: render is silent; the golden would be meaningless")
    frames = int(mix.frame_count())
    head = all_samples[:HEAD]
    # The CLI WAV is the levelled mix: _save_mix calls normalize_loudness before export. The raw
    # head above is for the render_q check; the CLI golden is the levelled one (porter #437).
    cli_mix = normalize_loudness(mix)
    cli_samples = np.array(cli_mix.get_array_of_samples(), dtype="<i2")
    cli_head = cli_samples[:HEAD]
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, f"{name}_F1_seed{SEED}.wav"), format="wav")
    golden = {
        "generator": "tests/reference/make_mq_ss_reference.py",
        "command": f".venv/bin/python -I tests/reference/make_mq_ss_reference.py {name}",
        "cli_equivalent": f"amc m q ek 3 en 8 ss 2 env {params['env_pct']} seed {SEED}",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "case": name,
        "seed": SEED,
        "params": params,
        "sample_length_ms": grain_len,
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "canvas_ms": canvas.get("canvas_ms"),
        "grid_slots_ms": grid,
        "slots_considered": len(slices),
        "placed_grains_place_ms_frames": placed,
        "slice_calls_per_grain": slices,
        "head_samples": HEAD,
        "head_i16le": head.tolist(),
        "head_sha256_i16le": hashlib.sha256(head.tobytes()).hexdigest(),
        "full_sha256_i16le": hashlib.sha256(all_samples.tobytes()).hexdigest(),
        "cli_frames": int(cli_mix.frame_count()),
        "cli_head_i16le": cli_head.tolist(),
        "cli_head_sha256_i16le": hashlib.sha256(cli_head.tobytes()).hexdigest(),
        "cli_full_sha256_i16le": hashlib.sha256(cli_samples.tobytes()).hexdigest(),
    }
    with open(os.path.join(HERE, f"{name}_golden.json"), "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"{name}: frames={frames} canvas_ms={golden['canvas_ms']} grains_placed={len(placed)} "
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
