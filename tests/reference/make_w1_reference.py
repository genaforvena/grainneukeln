"""W1 goldens (oracle): quantized euclid + gap-fill (`q`), and the library mixer (`lib`).

Owned by oracle. Fixture F1 (tests/reference/m1/m1_F1_canonical.wav), seed 0, sample_length 120 ms,
speed 1.0, sample_speed 1.0, no band channels. Each case writes tests/reference/<name>_golden.json with:
frame count (exact), first 4096 int16 samples (|rust - python| <= 4 LSB), sha256 (human reader only), and
the slice_source grain log in draw order (start_ms, length_ms; exact list equality when the mixer uses it).

Run from the repo root:  .venv/bin/python tests/reference/make_w1_reference.py [case ...]
Cases: q_e3_8_fill, q_e3_8_nofill, lib_similarity_6, lib_contrast_6, lib_similarity_3, rw_snap, rw_env8_rv50, rw_ss2, rw_snap_d4, rw_env8_rv50_d4, rw_bare_d4
Tolerances: tests/reference/TOLERANCES.md ("W1 goldens"). Never regenerate to match a Rust render.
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

from automixer.config import AutoMixerConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402
import make_m1_reference as m1  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = "/mnt/mishe-scratch/grainneukeln/w1_ref"
SEED = 0
HEAD = 4096

CASES = {
    "q_e3_8_fill": dict(mode="q", euclid_k=3, euclid_n=8, fill=True),
    "q_e3_8_nofill": dict(mode="q", euclid_k=3, euclid_n=8, fill=False),
    "lib_similarity_6": dict(mode="lib", lib_policy="similarity", lib_clusters=6),
    "lib_contrast_6": dict(mode="lib", lib_policy="contrast", lib_clusters=6),
    "lib_similarity_3": dict(mode="lib", lib_policy="similarity", lib_clusters=3),
    "lib_similarity_6_l250": dict(mode="lib", lib_policy="similarity", lib_clusters=6, sample_length=250),
    "rw_snap": dict(mode="rw", snap=True),
    "rw_env8_rv50": dict(mode="rw", env_pct=8.0, reverse_prob=0.5),
    "rw_ss2": dict(mode="rw", sample_speed=2.0, window_divider=4),
    # The CLI's rw setting is window_divider 4 (amc m rw ...). These are the same cases at 4.
    "rw_snap_d4": dict(mode="rw", snap=True, window_divider=4),
    "rw_env8_rv50_d4": dict(mode="rw", env_pct=8.0, reverse_prob=0.5, window_divider=4),
    # `nosnap` at the CLI rw setting (window_divider 4, env 0 as the snap case): grains keep their drawn length.
    "rw_nosnap_d4": dict(mode="rw", snap=False, window_divider=4),
    # Swing 66 is applied by the quantized mixer only (automixer/mixers/quantized_mixer.py); the rw mixer
    # ignores it. Same euclid 3/8 + fill as q_e3_8_fill, so the only difference is the swing offset.
    "q_swing66_e3_8": dict(mode="q", euclid_k=3, euclid_n=8, fill=True, swing=66),
    # A bare `amc m rw seed 0` line: no env or rv token. These are AutoMixerConfig's own defaults
    # (env_pct=8.0, reverse_prob=0.0), passed explicitly so the case does not depend on kwargs order.
    "rw_bare_d4": dict(mode="rw", env_pct=8.0, reverse_prob=0.0, window_divider=4),
    # `amc l /7` on F1: grain length = beat base / 7 = 395 ms / 7 = 56.43 ms (Python set_length keeps the
    # float; the beat base 395.0 is beat_period_golden.json decode/F1.mp3). Rust rejects a non-whole /N today.
    "rw_l_div7_d4": dict(mode="rw", env_pct=8.0, reverse_prob=0.0, window_divider=4, sample_length=395.0 / 7),
}


def _install_w1_grain_recorder():
    # Each mixer imports slice_source by name (``from automixer.utils import slice_source``), so the
    # recorder must be installed on every mixer module that calls it: quantized (q, lib) and default
    # (rw, the CLI's ``amc m rw``). Installing only on quantized_mixer left the rw grain logs empty,
    # which read as a divider problem before it was found to be the recorder.
    # Installed ONCE per process: a second install wraps the first and records every call twice
    # (the committed q_e3_8_nofill golden had 48 calls, each start doubled, from that bug).
    import automixer.mixers.default_mixer as dm
    import automixer.mixers.quantized_mixer as qm
    for mod in (qm, dm):
        if getattr(mod.slice_source, "_w1_recorder", False):
            continue
        orig = mod.slice_source

        def rec(config, channel, start_ms, length_ms, _orig=orig):
            m1.GRAINS.append((int(start_ms), int(length_ms)))
            return _orig(config, channel, start_ms, length_ms)
        rec._w1_recorder = True
        mod.slice_source = rec


def run_case(name, params, src, beats):
    _install_w1_grain_recorder()
    m1.GRAINS.clear()
    # channels_config left to the default (one raw bypass channel 0..15000, as the CLI does). An empty
    # list renders SILENCE, which an earlier draft of this golden did by mistake.
    kwargs = dict(sample_length=120, sample_speed=1.0, speed=1.0, seed=SEED, env_pct=0)
    kwargs.update(params)
    cfg = AutoMixerConfig(src, beats, **kwargs)
    mix = AutoMixerRunner().run(cfg)
    grains = [list(g) for g in m1.GRAINS]
    frames = int(mix.frame_count())
    all_samples = np.array(mix.get_array_of_samples(), dtype="<i2")
    if not np.any(all_samples):
        raise RuntimeError(f"{name}: render is silent; the golden would be meaningless")
    samples = all_samples[:HEAD]
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, f"{name}_F1_seed0.wav"), format="wav")
    golden = {
        "generator": "tests/reference/make_w1_reference.py",
        "command": f".venv/bin/python tests/reference/make_w1_reference.py {name}",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "case": name,
        "params": params,
        "seed": SEED,
        "sample_length_ms": kwargs["sample_length"],
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "head_samples": HEAD,
        "head_sha256_i16le": hashlib.sha256(samples.tobytes()).hexdigest(),
        # Full-length sha over every sample (all frames), for end-to-end identity checks.
        "full_sha256_i16le": hashlib.sha256(all_samples.tobytes()).hexdigest(),
        "head_i16le": samples.tolist(),
        # Full-length spot checks (added 2026-12-07): every 997th sample of the whole render, and the last
        # 4096 samples. Exact int16 values; the Rust check compares these, not only the head.
        "stride997_i16le": all_samples[::997].tolist(),
        "tail4096_i16le": all_samples[-4096:].tolist(),
        "slice_source_calls_start_ms_len_ms": grains,
    }
    with open(os.path.join(HERE, f"{name}_golden.json"), "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"{name}: frames={frames} calls={len(grains)} sha={golden['head_sha256_i16le'][:16]}")


def main(argv):
    names = argv[1:] or list(CASES)
    path, _ = m1._fixture_f1()
    src = AudioSegment.from_wav(path)
    beats = m1._pipeline_beats(src)
    for n in names:
        run_case(n, CASES[n], src, beats)


if __name__ == "__main__":
    main(sys.argv)
