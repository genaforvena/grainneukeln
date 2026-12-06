"""Golden for librosa onset_detect on F1 (oracle; requested by porter, message #102).

Run from the repo root:  .venv/bin/python tests/reference/make_onset_detect_reference.py
Writes tests/reference/onset_detect_f1_golden.json.

Input: tests/reference/m1/m1_F1_canonical.wav, mono, loaded with librosa.load(sr=22050).
Call: librosa.onset.onset_detect(y=y, sr=22050, units='samples') with default arguments
(no backtrack). Also records units='time' seconds for the human reader.

Tolerance (fixed before any Rust is compared): onset sample indices must match exactly.
Never regenerate to match a Rust result.
"""
import hashlib
import json
import os
import sys

import librosa
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, "m1", "m1_F1_canonical.wav")
SR = 22050
OUT = os.path.join(HERE, "onset_detect_f1_golden.json")


def main():
    y, sr = librosa.load(FIXTURE, sr=SR, mono=True)
    samples = librosa.onset.onset_detect(y=y, sr=sr, units="samples")
    times = librosa.onset.onset_detect(y=y, sr=sr, units="time")
    golden = {
        "generator": "tests/reference/make_onset_detect_reference.py",
        "command": ".venv/bin/python tests/reference/make_onset_detect_reference.py",
        "librosa_version": librosa.__version__,
        "numpy_version": np.__version__,
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "fixture_sha256": hashlib.sha256(open(FIXTURE, "rb").read()).hexdigest(),
        "sr": sr,
        "n_samples": int(len(y)),
        "call": "librosa.onset.onset_detect(y, sr, units=...) default args, no backtrack",
        "tolerance": "exact: onset sample indices must match",
        "onset_samples": [int(v) for v in samples],
        "onset_times_s": [round(float(v), 9) for v in times],
    }
    with open(OUT, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print(f"onsets={len(samples)} n_samples={len(y)} sr={sr}")


if __name__ == "__main__":
    main()
