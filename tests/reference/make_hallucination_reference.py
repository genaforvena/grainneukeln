"""Generate the rhythm-hallucination reference: fixtures, librosa golden, beat_grid_floor golden.

Owned by oracle. Run with the repo venv:
  .venv/bin/python tests/reference/make_hallucination_reference.py
Writes into tests/reference/hallucination/ only:
  - <name>.wav                       synthetic, seeded, licence-free, 22050 Hz mono PCM16
  - hallucination_golden.json        librosa 0.11.0 beat_track defaults on the SAME samples the
                                     WAVs hold (read back after 16-bit quantisation), plus
                                     automixer/utils.py beat_grid_floor on those beat lists

Tolerances are fixed in tests/reference/TOLERANCES.md ("Rhythm hallucination") BEFORE any Rust is
compared. Never regenerate the golden to make a failing Rust result pass; the golden records what
librosa gives, not what the README says (the README's 23 beats / 112 BPM was one measurement).
"""
import json
import os
import sys

import numpy as np
import librosa
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, REPO)
from automixer.utils import beat_grid_floor  # noqa: E402  (the reference, not a copy)

OUT = os.path.join(HERE, "hallucination")
GOLDEN = os.path.join(OUT, "hallucination_golden.json")
SEED = 20261206
SR = 22050
N_NOISE = 20
NOISE_S = 2.0
FIXTURE_S = 6.0


def write_wav(name, y):
    """Quantise to 16-bit PCM first, so the Rust side reads exactly these samples."""
    pcm = np.round(np.clip(y, -1.0, 1.0) * 32767.0).astype(np.int16)
    path = os.path.join(OUT, name)
    sf.write(path, pcm, SR, subtype="PCM_16")
    samples = sf.read(path, dtype="float32")[0]
    return path, samples


def white_noise(seed, dur_s):
    rng = np.random.default_rng(seed)
    return 0.3 * rng.standard_normal(int(dur_s * SR))


def room_hum_flutter(seed, dur_s):
    """Low-passed noise with a slow amplitude flutter (beatless ambience)."""
    rng = np.random.default_rng(seed)
    n = int(dur_s * SR)
    x = rng.standard_normal(n)
    # One-pole low-pass at ~400 Hz, applied twice, so the material is hum-like.
    a = np.exp(-2 * np.pi * 400.0 / SR)
    for _ in range(2):
        y = np.zeros_like(x)
        acc = 0.0
        for i in range(n):
            acc = (1 - a) * x[i] + a * acc
            y[i] = acc
        x = y
    x = x / (np.max(np.abs(x)) + 1e-12) * 0.5
    t = np.arange(n) / SR
    flutter = 1.0 + 0.3 * np.sin(2 * np.pi * 4.0 * t)
    return x * flutter


def steady_drone(dur_s):
    t = np.arange(int(dur_s * SR)) / SR
    y = sum(np.sin(2 * np.pi * 110.0 * k * t) / k for k in (1, 2, 3, 4)) * 0.4
    return y


def digital_silence(dur_s):
    return np.zeros(int(dur_s * SR))


def click_track_400ms(dur_s):
    """Clicks every 400 ms (Python reads 400.1 ms through librosa)."""
    n = int(dur_s * SR)
    y = np.zeros(n)
    period = int(round(0.4 * SR))
    blen = int(0.01 * SR)
    t = np.arange(blen) / SR
    burst = np.sin(2 * np.pi * 1000.0 * t) * np.exp(-t * 300.0)
    for s in range(0, n - blen, period):
        y[s:s + blen] += 0.8 * burst
    return y


def real_rhythm_100bpm(dur_s):
    """Synthetic kick on every beat, hat on the off-beats, at 100 BPM (a real pulse)."""
    n = int(dur_s * SR)
    y = np.zeros(n)
    beat = int(round(SR * 60.0 / 100.0))
    kl = int(0.12 * SR)
    kt = np.arange(kl) / SR
    kick = np.sin(2 * np.pi * (60.0 + 80.0 * np.exp(-kt * 30.0)) * kt) * np.exp(-kt * 25.0)
    hl = int(0.03 * SR)
    ht = np.arange(hl) / SR
    rng = np.random.default_rng(SEED)
    hat = rng.standard_normal(hl) * np.exp(-ht * 150.0) * 0.3
    for i, s in enumerate(range(0, n, beat)):
        y[s:s + kl] += 0.9 * kick[:max(0, min(kl, n - s))]
        h = s + beat // 2
        if h + hl < n:
            y[h:h + hl] += hat
    return y


def tempo_of(y):
    tempo, beats = librosa.beat.beat_track(y=y, sr=SR, units="frames")
    beat_times = librosa.frames_to_time(beats, sr=SR)
    return float(np.atleast_1d(tempo)[0]), beat_times


def record(name, samples):
    tempo, beat_times = tempo_of(samples)
    dur_ms = int(round(len(samples) * 1000.0 / SR))
    beat_ms = [float(b) * 1000.0 for b in beat_times]
    floored = beat_grid_floor(np.asarray(beat_ms), dur_ms)
    return {
        "name": name,
        "samples": int(len(samples)),
        "duration_ms": dur_ms,
        "librosa_tempo_bpm": round(tempo, 6),
        "librosa_beat_count": int(len(beat_times)),
        "librosa_beat_times_s": [round(float(b), 6) for b in beat_times],
        "regime": "beats" if len(beat_times) > 0 else "none",
        "beat_grid_floor_ms": [int(v) for v in np.asarray(floored).tolist()],
        "beat_grid_floor_count": int(len(floored)),
        "floored": bool(len(floored) != len(beat_times) or not np.array_equal(
            np.asarray(floored), np.asarray(beat_ms))),
    }


def main():
    os.makedirs(OUT, exist_ok=True)
    fixtures = []

    noise_tempos = []
    for i in range(N_NOISE):
        path, s = write_wav(f"white_noise_seed{i:02d}.wav", white_noise(SEED + i, NOISE_S))
        row = record(os.path.basename(path), s)
        noise_tempos.append(row["librosa_tempo_bpm"])
        fixtures.append(row)

    single = [
        ("room_hum_flutter.wav", room_hum_flutter(SEED, FIXTURE_S)),
        ("steady_drone.wav", steady_drone(FIXTURE_S)),
        ("digital_silence.wav", digital_silence(FIXTURE_S)),
        ("click_400ms.wav", click_track_400ms(FIXTURE_S)),
        ("real_rhythm_100bpm.wav", real_rhythm_100bpm(8.0)),
    ]
    for name, y in single:
        path, s = write_wav(name, y)
        fixtures.append(record(os.path.basename(path), s))

    golden = {
        "librosa_version": librosa.__version__,
        "seed": SEED,
        "sr": SR,
        "noise_clips": N_NOISE,
        "noise_median_tempo_bpm": round(float(np.median(noise_tempos)), 6),
        "noise_min_tempo_bpm": round(float(np.min(noise_tempos)), 6),
        "noise_max_tempo_bpm": round(float(np.max(noise_tempos)), 6),
        "fixtures": fixtures,
    }
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=2)
        f.write("\n")
    print(f"wrote {len(fixtures)} fixtures and {GOLDEN}")


if __name__ == "__main__":
    main()
