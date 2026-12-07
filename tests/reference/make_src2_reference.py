"""Two-channel start-order golden (oracle; parity row "two-channel start order", src2 + `2:` band).

Owned by oracle. Primary: fixture F1 (tests/reference/m1/m1_F1_canonical.wav, 22050 Hz mono), seed 0,
sample_length 120 ms, speed 1.0, sample_speed 1.0, env 0, default mode rw.
Second source: tests/reference/src2/src2_sine440_22050.wav (1.5 s, 22050 Hz mono, 440 Hz sine), which is
SHORTER than the primary so the modulo wrap of slice_source is exercised. Same rate on purpose: no resampling
question enters this golden.

Command the CLI equivalent: `amc src2 tests/reference/src2/src2_sine440_22050.wav c 0,250;2:250,15000 seed 0 env 0`
(the `c` token rebuilds channels_config: channel 0 is primary 0..250 Hz, channel 1 is source2 250..15000 Hz).

Writes tests/reference/src2_band_golden.json with frames (exact), first 4096 int16 samples (tolerance 4 LSB,
as in tests/reference/TOLERANCES.md, fixed BEFORE any Rust comparison), sha256 (human reader only), the
slice_source calls in order as (uses_source2, start_ms, len_ms), and the random.choice log.
Run from the repo root:  .venv/bin/python tests/reference/make_src2_reference.py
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
from pydub.generators import Sine  # noqa: E402

from automixer.config import AutoMixerConfig, ChannelConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402
import make_m1_reference as m1  # noqa: E402
import make_w1_reference as w1  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
SRC2_DIR = os.path.join(HERE, "src2")
SRC2_WAV = os.path.join(SRC2_DIR, "src2_sine440_22050.wav")
OUT = "/mnt/mishe-scratch/grainneukeln/src2_ref"
SEED = 0
HEAD = 4096
CASE = "src2_band"


def make_src2():
    """Deterministic second source. Rewritten only when the bytes would change."""
    seg = Sine(440).to_audio_segment(duration=1500, volume=-6.0)
    seg = seg.set_frame_rate(22050).set_channels(1).set_sample_width(2)
    os.makedirs(SRC2_DIR, exist_ok=True)
    tmp = os.path.join(OUT, "src2_candidate.wav")
    os.makedirs(OUT, exist_ok=True)
    seg.export(tmp, format="wav")
    with open(tmp, "rb") as a:
        new = a.read()
    if os.path.exists(SRC2_WAV):
        with open(SRC2_WAV, "rb") as b:
            if b.read() != new:
                raise RuntimeError("committed src2 wav differs from the generator; refusing to overwrite")
    else:
        with open(SRC2_WAV, "wb") as b:
            b.write(new)
    return AudioSegment.from_wav(SRC2_WAV)


def main():
    src = AudioSegment.from_wav(m1._fixture_f1()[0])
    beats = m1._pipeline_beats(src)
    src2 = make_src2()
    if src2.frame_rate != src.frame_rate:
        raise RuntimeError("src2 must share the primary frame rate for this golden")

    w1._install_w1_grain_recorder()
    m1.GRAINS.clear()
    # Log which source each slice_source call reads (the channel's source2 flag decides it).
    import automixer.mixers.default_mixer as dm
    import automixer.mixers.quantized_mixer as qm
    calls = []
    for mod in (dm, qm):
        inner = mod.slice_source

        def logged(config, channel, start, length, _inner=inner):
            calls.append([bool(getattr(channel, "source2", False)), int(start), int(length)])
            return _inner(config, channel, start, length)

        mod.slice_source = logged

    channels = [ChannelConfig(0, 250, bypass=False),
                ChannelConfig(250, 15000, bypass=False, source2=True)]
    cfg = AutoMixerConfig(src, beats, mode="rw", sample_length=120, sample_speed=1.0, speed=1.0,
                          seed=SEED, env_pct=0, channels_config=channels, audio2=src2)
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
    if not any(c[0] for c in calls) or not any(not c[0] for c in calls):
        raise RuntimeError("both channels must call slice_source or the golden proves nothing")

    frames = int(mix.frame_count())
    all_samples = np.array(mix.get_array_of_samples(), dtype="<i2")
    if not np.any(all_samples):
        raise RuntimeError("render is silent; the golden would be meaningless")
    samples = all_samples[:HEAD]
    os.makedirs(OUT, exist_ok=True)
    mix.export(os.path.join(OUT, f"{CASE}_F1_seed0.wav"), format="wav")
    golden = {
        "generator": "tests/reference/make_src2_reference.py",
        "command": f".venv/bin/python tests/reference/make_src2_reference.py",
        "cli_equivalent": "amc src2 tests/reference/src2/src2_sine440_22050.wav c 0,250;2:250,15000 seed 0 env 0",
        "librosa_version": librosa.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "src2": "tests/reference/src2/src2_sine440_22050.wav",
        "src2_frames": int(src2.frame_count()),
        "case": CASE,
        "params": dict(mode="rw", channels="0..250 primary; 250..15000 source2", env_pct=0),
        "seed": SEED,
        "sample_length_ms": 120,
        "frame_rate": mix.frame_rate,
        "channel_count": mix.channels,
        "frames": frames,
        "head_samples": HEAD,
        "head_sha256_i16le": hashlib.sha256(samples.tobytes()).hexdigest(),
        "full_sha256_i16le": hashlib.sha256(all_samples.tobytes()).hexdigest(),
        "head_i16le": samples.tolist(),
        "slice_source_calls_uses_source2_start_ms_len_ms": calls,
        "random_choice_log_candidates_chosen": choice_log,
    }
    with open(os.path.join(HERE, f"{CASE}_golden.json"), "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"{CASE}: frames={frames} slice_calls={len(calls)} "
          f"source2_calls={sum(1 for c in calls if c[0])} sha={golden['head_sha256_i16le'][:16]}")


if __name__ == "__main__":
    main()
