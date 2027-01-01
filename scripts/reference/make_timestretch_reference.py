"""Generate the time-stretch golden (phase vocoder) for the Rust port.

Owned by oracle. Run with the repo venv:
  .venv/bin/python scripts/reference/make_timestretch_reference.py
Writes into tests/reference/timestretch/ only:
  - input_sine440_1s_44100.wav      (float32 WAV, 440 Hz sine, 1 s, 44100 Hz, amplitude 0.5)
  - input_grain120ms_44100.wav      (float32 WAV, 120 ms slice of the sine from 0.25 s)
  - input_boundary10240_44100.wav   (float32 WAV, 10240 samples: (i * 0.01).sin() * 0.5)
  - stretch_<input>_rate<r>.wav     (float32 WAV, librosa.effects.time_stretch output)
  - manifest.json                   (sha256 of the float32 samples, lengths, parameters, versions)

Python semantics reproduced: automixer/effects/change_tempo.py calls
librosa.effects.time_stretch(y, rate=speed) with librosa defaults. The stft parameters are pinned here
explicitly to the librosa 0.11 defaults (n_fft=2048, hop_length=512, window='hann', center=True) so the
golden does not drift if the default changes. Output length must be round(len_in / rate).

`boundary10240` at rate 1.4 (added 2027-01-01 after the gk-stretch past-end panic fix de0487b) hits
the vocoder step whose analysis frame index is one past the spectrogram's last column: 21 frames,
ceil(21 / 1.4) = 16 time steps, step 15 * 1.4 = 21. librosa pads the spectrogram and reads silence
there; the golden pins that behavior.

Tolerances are fixed in tests/reference/TOLERANCES.md ("Seam 5 — time stretch") BEFORE any Rust is
compared. Never regenerate the golden to make a failing Rust result pass.
"""
import hashlib
import json
import os

import numpy as np
import librosa
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.normpath(os.path.join(HERE, "..", "..", "tests", "reference", "timestretch"))
SR = 44100
FREQ = 440.0
AMP = 0.5
N_FFT = 2048
HOP = 512
GRAIN_START_S = 0.25
GRAIN_MS = 120
BOUNDARY_LEN = 10240


def sine_1s():
    t = np.arange(SR, dtype=np.float64) / SR
    return (AMP * np.sin(2.0 * np.pi * FREQ * t)).astype(np.float32)


def grain(y):
    start = int(round(GRAIN_START_S * SR))
    n = int(round(GRAIN_MS * SR / 1000.0))
    return np.ascontiguousarray(y[start:start + n], dtype=np.float32)


def boundary10240():
    i = np.arange(BOUNDARY_LEN, dtype=np.float32)
    return (np.sin(i * np.float32(0.01)) * np.float32(0.5)).astype(np.float32)


def sha256_f32(a):
    return hashlib.sha256(np.ascontiguousarray(a, dtype="<f4").tobytes()).hexdigest()


def main():
    os.makedirs(OUT, exist_ok=True)
    inputs = {
        "sine440_1s": (sine_1s(), [0.5, 2.0]),
    }
    inputs["grain120ms"] = (grain(inputs["sine440_1s"][0]), [0.5, 2.0])
    inputs["boundary10240"] = (boundary10240(), [1.4])

    manifest = {
        "generator": "scripts/reference/make_timestretch_reference.py",
        "command": ".venv/bin/python scripts/reference/make_timestretch_reference.py",
        "librosa_version": librosa.__version__,
        "numpy_version": np.__version__,
        "sample_rate": SR,
        "dtype": "float32",
        "stft": {"n_fft": N_FFT, "hop_length": HOP, "window": "hann", "center": True},
        "cases": [],
    }

    for name, (x, rates) in inputs.items():
        sf.write(os.path.join(OUT, f"input_{name}_{SR}.wav"), x, SR, subtype="FLOAT")
        manifest["cases"].append({
            "kind": "input",
            "name": name,
            "file": f"input_{name}_{SR}.wav",
            "samples": int(x.shape[0]),
            "sha256_f32le": sha256_f32(x),
        })
        for rate in rates:
            y = librosa.effects.time_stretch(
                x, rate=rate, n_fft=N_FFT, hop_length=HOP
            ).astype(np.float32)
            expected_len = int(round(x.shape[0] / rate))
            fname = f"stretch_{name}_rate{rate:g}.wav"
            sf.write(os.path.join(OUT, fname), y, SR, subtype="FLOAT")
            manifest["cases"].append({
                "kind": "stretch",
                "input": name,
                "rate": rate,
                "file": fname,
                "samples": int(y.shape[0]),
                "expected_samples": expected_len,
                "length_ok": bool(y.shape[0] == expected_len),
                "peak_abs": float(np.max(np.abs(y))),
                "sha256_f32le": sha256_f32(y),
            })

    with open(os.path.join(OUT, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2, sort_keys=True)
        f.write("\n")

    bad = [c for c in manifest["cases"] if c["kind"] == "stretch" and not c["length_ok"]]
    if bad:
        raise SystemExit(f"length mismatch: {bad}")
    print(json.dumps(manifest["cases"], indent=2))


if __name__ == "__main__":
    main()
