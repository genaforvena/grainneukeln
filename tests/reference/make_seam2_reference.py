"""Generate the seam-2 (onset envelope, tempo, beat tracking) reference on a synthetic click track.

Owned by oracle. Run with the repo venv:
  .venv/bin/python tests/reference/make_seam2_reference.py
Writes into tests/reference/ only:
  - seam2_click_120bpm_22050.wav  (synthetic, seeded, licence-free; 12 s, 120 BPM clicks + low noise)
  - seam2_golden.json             (librosa 0.11.0 defaults: tempo, beat times, onset envelope)

Tolerances are fixed in tests/reference/TOLERANCES.md ("Seam 2") BEFORE any Rust is compared.
Never regenerate the golden to make a failing Rust result pass.
"""
import json
import os

import numpy as np
import librosa
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
SEED = 20261206
SR = 22050
BPM = 120.0
DURATION_S = 12.0
WAV = os.path.join(HERE, "seam2_click_120bpm_22050.wav")
GOLDEN = os.path.join(HERE, "seam2_golden.json")


def make_clip():
    rng = np.random.default_rng(SEED)
    n = int(DURATION_S * SR)
    y = 0.01 * rng.standard_normal(n)
    period = int(round(SR * 60.0 / BPM))
    burst_len = int(0.02 * SR)
    t = np.arange(burst_len) / SR
    burst = np.sin(2 * np.pi * 1000.0 * t) * np.exp(-t * 200.0)
    for start in range(0, n - burst_len, period):
        y[start:start + burst_len] += 0.8 * burst
    y = np.clip(y, -1.0, 1.0).astype(np.float32)
    # Quantize to 16-bit PCM so the committed WAV is exact and reproducible.
    pcm = np.round(y * 32767.0).astype(np.int16)
    sf.write(WAV, pcm, SR, subtype="PCM_16")
    return sf.read(WAV, dtype="float32")[0]


def main():
    y = make_clip()
    onset_env = librosa.onset.onset_strength(y=y, sr=SR)
    tempo, beat_frames = librosa.beat.beat_track(y=y, sr=SR)
    beat_times = librosa.frames_to_time(beat_frames, sr=SR)
    golden = {
        "librosa_version": librosa.__version__,
        "seed": SEED,
        "sr": SR,
        "hop_length": 512,
        "n_fft": 2048,
        "wav": os.path.basename(WAV),
        "tempo_bpm": round(float(np.atleast_1d(tempo)[0]), 6),
        "beat_times_s": [round(float(b), 6) for b in beat_times],
        "onset_env_len": int(onset_env.shape[0]),
        "onset_env": [round(float(v), 6) for v in onset_env],
    }
    with open(GOLDEN, "w", encoding="utf-8") as fh:
        json.dump(golden, fh, indent=1)
        fh.write("\n")
    print(f"wrote {os.path.basename(WAV)} and {os.path.basename(GOLDEN)}: "
          f"tempo={golden['tempo_bpm']} beats={len(beat_times)} frames={golden['onset_env_len']}")


if __name__ == "__main__":
    main()
