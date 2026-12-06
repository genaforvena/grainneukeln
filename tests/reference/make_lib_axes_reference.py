"""Library-mixer axis golden (oracle): measure_grain -> calibrate -> cluster, for two fixtures.

Owned by oracle. Requested by porter (DM #116): per-axis measure values for fixed grains, the
rank-calibrated matrix, and the k-means labels, so the Rust `calibrate` / `cluster` can be pinned
without librosa at test time. Grains: 24 evenly spaced 120 ms windows per fixture, fixtures
tests/reference/m1/m1_F1_canonical.wav and m1_F3_click90_44k.wav, pooled (48 grains) as one corpus,
which is how the library mixer calibrates. Seed 0 for k-means (np.random.seed(0) before cluster).

Run from the repo root:  .venv/bin/python tests/reference/make_lib_axes_reference.py
Writes tests/reference/lib_axes_golden.json. Never regenerate to match a Rust result.
"""
import json
import os
import sys

import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)

import librosa  # noqa: E402
from pydub import AudioSegment  # noqa: E402

from automixer.features import AXES, calibrate, cluster, measure_grain  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURES = [
    "tests/reference/m1/m1_F1_canonical.wav",
    "tests/reference/m1/m1_F3_click90_44k.wav",
]
GRAINS_PER_FIXTURE = 24
GRAIN_MS = 120
K = 6
SEED = 0


def main():
    feats = []
    grains = []
    for rel in FIXTURES:
        src = AudioSegment.from_wav(os.path.join(ROOT, rel))
        span = len(src) - GRAIN_MS
        for i in range(GRAINS_PER_FIXTURE):
            start = int(round(i * span / (GRAINS_PER_FIXTURE - 1)))
            seg = src[start:start + GRAIN_MS]
            f = measure_grain(seg)
            feats.append(f)
            grains.append({"fixture": rel, "start_ms": start, "len_ms": GRAIN_MS})
    norm = calibrate(feats)
    np.random.seed(SEED)
    labels, centroids = cluster(norm, K)
    golden = {
        "generator": "tests/reference/make_lib_axes_reference.py",
        "command": "tests/reference/make_lib_axes_reference.py",
        "librosa_version": librosa.__version__,
        "seed": SEED,
        "k": K,
        "axes": list(AXES),
        "grains": grains,
        "raw": [[f[a] for a in AXES] for f in feats],
        "calibrated": norm.tolist(),
        "labels": labels.tolist(),
        "centroids": np.asarray(centroids).tolist(),
        "tolerance_note": "raw: rel 1e-4 vs librosa 0.11.0; calibrated: exact ranks; labels: exact up to the cluster numbering the Rust reproduces",
    }
    with open(os.path.join(HERE, "lib_axes_golden.json"), "w") as fh:
        json.dump(golden, fh, indent=1)
        fh.write("\n")
    counts = np.bincount(labels, minlength=K).tolist()
    print(f"grains={len(grains)} k={K} cluster_sizes={counts}")


if __name__ == "__main__":
    main()
