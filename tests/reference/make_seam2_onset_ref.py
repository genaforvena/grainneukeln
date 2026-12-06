"""Seam-2 onset reference (oracle). librosa 0.11.0 onset envelope and tempo for the committed seam-2 clip,
so the Rust gk-onset envelope can be matched frame by frame. Output: tests/reference/seam2_onset_env_librosa.json.

Run from the repo root: .venv/bin/python tests/reference/make_seam2_onset_ref.py
"""
import json
import os

import librosa
import numpy as np
import soundfile as sf

REF = os.path.dirname(os.path.abspath(__file__))
CLIP = os.path.join(REF, "seam2_click_120bpm_22050.wav")


def main():
    y, sr = sf.read(CLIP, dtype="float32")
    if y.ndim > 1:
        y = y.mean(axis=1)
    env = librosa.onset.onset_strength(y=y, sr=sr, hop_length=512, n_fft=2048)  # librosa defaults
    tempo_env = float(np.atleast_1d(librosa.beat.beat_track(onset_envelope=env, sr=sr)[0])[0])
    tempo_audio = float(np.atleast_1d(librosa.beat.beat_track(y=y, sr=sr)[0])[0])
    out = {
        "clip": "tests/reference/seam2_click_120bpm_22050.wav",
        "sr": int(sr), "n_samples": int(len(y)), "hop_length": 512, "n_fft": 2048,
        "librosa_version": librosa.__version__, "frames": int(len(env)),
        "onset_env": [round(float(v), 6) for v in env],
        "beat_track_tempo_from_env": tempo_env,
        "beat_track_tempo_from_audio": tempo_audio,
    }
    with open(os.path.join(REF, "seam2_onset_env_librosa.json"), "w") as f:
        json.dump(out, f)
    print(f"frames={out['frames']} tempo_env={tempo_env:.3f} tempo_audio={tempo_audio:.3f}")


if __name__ == "__main__":
    main()
