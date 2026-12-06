"""Generate the WAV encode reference (seam 1, encode side). Owned by oracle.

Input is a deterministic float32 ramp computed with IEEE single arithmetic, so Rust can rebuild the
exact same samples without a random generator. It deliberately overshoots [-1, 1] so clipping is tested.

  x[i] = f32(((i * 7919) % 2001) - 1000) / f32(1000) * f32(1.2),  i in 0..4410

Golden (audio_encode_golden.json):
  - float_roundtrip_sha256: sha256 of the input float32 LE bytes after soundfile FLOAT write + read
    (lossless expected; clipping is not applied to FLOAT).
  - pcm16_readback_sha256 / pcm16_readback_count: sha256 of float32 LE samples after soundfile PCM_16
    write (clip to [-1, 1], libsndfile scaling) + soundfile read.

Tolerance (fixed BEFORE any Rust is compared; see tests/reference/TOLERANCES.md): both sha256 values
must match exactly. Never loosen after a failing result.
"""
import hashlib
import json
import os
import tempfile

import numpy as np
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
N = 4410
RATE = 44100


def ramp():
    i = np.arange(N, dtype=np.int64)
    k = ((i * 7919) % 2001 - 1000).astype(np.float32)
    return (k / np.float32(1000.0) * np.float32(1.2)).astype(np.float32)


def sha_f32(a):
    return hashlib.sha256(np.ascontiguousarray(a, dtype="<f4").tobytes()).hexdigest()


def main():
    x = ramp()
    with tempfile.TemporaryDirectory() as td:
        p_f = os.path.join(td, "f.wav")
        p_i = os.path.join(td, "i.wav")
        sf.write(p_f, x, RATE, subtype="FLOAT")
        back_f, _ = sf.read(p_f, dtype="float32")
        sf.write(p_i, x, RATE, subtype="PCM_16")
        back_i, _ = sf.read(p_i, dtype="float32")
    golden = {
        "seed_rule": "x[i] = f32(((i*7919) % 2001) - 1000) / f32(1000) * f32(1.2)",
        "count": N,
        "samplerate": RATE,
        "reader": f"soundfile {sf.__version__} (libsndfile {sf.__libsndfile_version__})",
        "input_sha256": sha_f32(x),
        "float_roundtrip_sha256": sha_f32(back_f),
        "pcm16_readback_count": int(back_i.size),
        "pcm16_readback_sha256": sha_f32(back_i),
    }
    with open(os.path.join(HERE, "audio_encode_golden.json"), "w") as fh:
        json.dump(golden, fh, indent=2, sort_keys=True)
        fh.write("\n")
    # Plain TSV for the Rust oracle (no JSON parser in the harness): key, value
    with open(os.path.join(HERE, "audio_encode_golden.tsv"), "w") as fh:
        fh.write("key\tvalue\n")
        for key in ("count", "input_sha256", "float_roundtrip_sha256",
                    "pcm16_readback_count", "pcm16_readback_sha256"):
            fh.write(f"{key}\t{golden[key]}\n")
    print(json.dumps(golden, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
