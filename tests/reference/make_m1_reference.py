"""Milestone M1 reference (oracle). Renders the Python `rw_nobpf` mode on three committed fixtures
for seeds {0, 1, 2}, writes the output WAVs and golden metrics. Tolerances: see TOLERANCES.md, M1 section.

Run from the repo root: PYTHONPATH=. .venv/bin/python tests/reference/make_m1_reference.py
"""
import hashlib
import json
import os
import sys

import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "tests"))

import librosa
import soundfile as sf
from pydub import AudioSegment
from pydub.generators import Sine

from automixer.config import AutoMixerConfig, ChannelConfig
from automixer.runner import AutoMixerRunner
from _bit_identity import build_source, build_beats

REF = os.path.join(ROOT, "tests", "reference")
M1 = os.path.join(REF, "m1")  # committed inputs (F1 canonical, F3 source)
OUT = "/mnt/mishe-scratch/grainneukeln/m1"  # Python renders: generated audio, never committed
SEEDS = (0, 1, 2)


def _fixture_f1():
    """F1: canonical source (tests/_bit_identity.py) written once as a 22050 Hz mono WAV."""
    seg = build_source().set_frame_rate(22050).set_channels(1).set_sample_width(2)
    path = os.path.join(M1, "m1_F1_canonical.wav")
    seg.export(path, format="wav")
    return path, build_beats()


def _fixture_f2():
    """F2: the committed seam-2 clip. Beats are not used by the renderer, so use librosa's beat grid."""
    return os.path.join(REF, "seam2_click_120bpm_22050.wav"), None


def _fixture_f3():
    """F3: 44100 Hz, 6 s, clicks every 667 ms (90 BPM) over seeded low noise."""
    path = os.path.join(M1, "m1_F3_click90_44k.wav")
    rng = np.random.default_rng(20261206)
    sr, n = 44100, 6 * 44100
    y = 0.02 * rng.standard_normal(n).astype(np.float32)
    period = int(round(sr * 60.0 / 90.0))
    click = (0.5 * np.sin(2 * np.pi * 1000 * np.arange(int(0.004 * sr)) / sr)).astype(np.float32)
    for start in range(0, n - len(click), period):
        y[start:start + len(click)] += click
    sf.write(path, np.clip(y, -1, 1), sr, subtype="PCM_16")
    return path, None


def _pipeline_beats(src_seg):
    """Beats as the M1 pipeline computes them: librosa beat_track on the samples, then beat_grid_floor."""
    from automixer.utils import beat_grid_floor
    samples = np.array(src_seg.get_array_of_samples())
    if src_seg.channels == 2:
        samples = samples.reshape((-1, 2)).mean(axis=1)
    y = (samples.astype(np.float32) / 32768.0)
    _tempo, frames = librosa.beat.beat_track(y=y, sr=src_seg.frame_rate, units="frames")
    times = librosa.frames_to_time(frames, sr=src_seg.frame_rate)
    positions = (np.asarray(times) * 1000).astype(int)
    return beat_grid_floor(positions, len(src_seg))


GRAINS = []  # (start_ms, length_ms) of every slice_source call in the current render (grain log)


def _install_grain_recorder():
    import automixer.mixers.default_mixer as dm
    orig = dm.slice_source

    def rec(config, channel, start_ms, length_ms):
        GRAINS.append((int(start_ms), int(length_ms)))
        return orig(config, channel, start_ms, length_ms)
    dm.slice_source = rec


def _render(src_seg, beats, seed):
    GRAINS.clear()
    channels = [ChannelConfig(0, 15000, bypass=True)]
    # M1 scope (docs/rust-port.md, M1): default mixer rw, band-pass off, no tempo change and no
    # grain-shape effect. speed=1.0 and sample_speed=1.0 are the M1 values; the earlier golden used
    # speed=1.1 and sample_speed=1.3 (M2 effects) and was out of scope. See TOLERANCES.md, M1 revision.
    cfg = AutoMixerConfig(src_seg, beats, sample_length=120, mode="rw", sample_speed=1.0,
                          speed=1.0, window_divider=4, channels_config=channels, seed=seed,
                          env_pct=0)
    return AutoMixerRunner().run(cfg)


def _mono_float(seg):
    arr = np.array(seg.get_array_of_samples(), dtype=np.float64)
    arr = arr.reshape(-1, seg.channels).mean(axis=1)
    return arr / float(1 << (8 * seg.sample_width - 1)), seg.frame_rate


def _rms_db(x, sr):
    frame, hop = 2048, 512
    n = max(1, 1 + (len(x) - frame) // hop)
    idx = np.arange(frame)[None, :] + hop * np.arange(n)[:, None]
    rms = np.sqrt(np.mean(x[idx] ** 2, axis=1) + 1e-20)
    return np.maximum(20 * np.log10(rms + 1e-20), -80.0)


def _corr(a, b):
    m = min(len(a), len(b))
    return float(np.corrcoef(a[:m], b[:m])[0, 1])


def _beats(x, sr):
    tempo, frames = librosa.beat.beat_track(y=x.astype(np.float32), sr=sr)
    return float(np.atleast_1d(tempo)[0]), librosa.frames_to_time(frames, sr=sr)


def beat_f_measure(ref, est, window=0.07):
    """Beat F-measure, mir_eval.beat.f_measure semantics: each reference beat matches the nearest
    unmatched estimate within +-window (greedy, in time order, as mir_eval.util.match_events does).
    P = matched / len(est), R = matched / len(ref), F = 2PR/(P+R). mir_eval itself is not installed
    in .venv, so this is the same rule written out; the Rust side must use the same definition."""
    ref = np.sort(np.asarray(ref, dtype=float))
    est = np.sort(np.asarray(est, dtype=float))
    if len(ref) == 0 or len(est) == 0:
        return 0.0
    used = np.zeros(len(est), dtype=bool)
    matched = 0
    for r in ref:
        best, best_d = -1, None
        j = int(np.searchsorted(est, r - window))
        while j < len(est) and est[j] <= r + window:
            if used[j]:
                j += 1
                continue
            d = abs(est[j] - r)
            if best_d is None or d < best_d:
                best, best_d = j, d
            j += 1
        if best >= 0:
            used[best] = True
            matched += 1
    p, r_ = matched / len(est), matched / len(ref)
    return 0.0 if p + r_ == 0 else 2 * p * r_ / (p + r_)


def main():
    os.makedirs(M1, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    fixtures = {"F1": _fixture_f1(), "F2": _fixture_f2(), "F3": _fixture_f3()}
    golden = {"seeds": list(SEEDS), "cases": {}}
    outs = {}
    _install_grain_recorder()
    for fid, (src_path, beats) in fixtures.items():
        src = AudioSegment.from_file(src_path)
        # M1 pipeline (as cutter/sample_cut_tool.py and the Rust gk-cli): beats come from the audio,
        # librosa beat_track on the decoded samples, then beat_grid_floor. Hand-set beats are not used.
        beats = _pipeline_beats(src)
        for seed in SEEDS:
            mix = _render(src, beats, seed)
            x, sr = _mono_float(mix)
            out = os.path.join(OUT, f"m1_{fid}_seed{seed}_python.wav")
            sf.write(out, x.astype(np.float32), sr, subtype="PCM_16")
            x, sr = sf.read(out, dtype="float64")  # measure the quantised file, as the comparator will
            outs[(fid, seed)] = (x, sr)  # x is the quantised file read back
            tempo, bt = _beats(x, sr)
            golden["cases"][f"{fid}_seed{seed}"] = {
                "fc": int(mix.frame_count()), "frame_rate": int(sr),
                "tempo": tempo, "beat_times": bt.tolist(),
                "output_sha256": hashlib.sha256(open(out, "rb").read()).hexdigest(),
                "rms_db": [round(float(v), 3) for v in _rms_db(x, sr)],
                "grain_lengths_ms": [l for _, l in GRAINS],
            }
            print(f"{fid} seed{seed}: fc={mix.frame_count()} tempo={tempo:.3f} beats={len(bt)}")
    # Null floors: Python seed0 vs seed1 on the same fixture (what "same grooves, different picks" looks like).
    for fid in fixtures:
        x0, sr = outs[(fid, 0)]
        x1, _ = outs[(fid, 1)]
        g0, g1 = golden["cases"][f"{fid}_seed0"], golden["cases"][f"{fid}_seed1"]
        golden["cases"][f"{fid}_seed0"]["null_rms_corr_seed01"] = _corr(_rms_db(x0, sr), _rms_db(x1, sr))
        golden["cases"][f"{fid}_seed0"]["null_tempo_ratio_seed01"] = g1["tempo"] / g0["tempo"]
        golden["cases"][f"{fid}_seed0"]["null_beat_f_seed01"] = beat_f_measure(
            np.asarray(g0["beat_times"]), np.asarray(g1["beat_times"]))
    with open(os.path.join(REF, "m1_golden.json"), "w") as f:
        json.dump(golden, f, indent=2)
    print("wrote tests/reference/m1_golden.json")


if __name__ == "__main__":
    main()
