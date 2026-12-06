"""Generate the seam-1 (audio I/O) reference: small synthetic WAVs and their soundfile decode.

Owned by oracle. Run with the repo venv (`.venv/bin/python tests/reference/make_audio_io_reference.py`).
Writes into tests/reference/ only:
  - pcm16_mono_44100.wav, pcm24_mono_44100.wav, pcm16_stereo_22050.wav  (synthetic, seeded, licence-free)
  - audio_io_golden.json  (soundfile float32 decode: sha256 of the float32 little-endian bytes,
                           sample count, and the first 8 and last 8 samples as exact hex floats)

Tolerance (fixed BEFORE any Rust is compared, see tests/reference/TOLERANCES.md): decode must be
bit-identical to soundfile (max abs diff == 0). Never loosen after a failing result.
"""
import hashlib
import json
import os

import numpy as np
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
SEED = 20261206


def synth(n, channels, rng):
    t = np.arange(n) / 44100.0
    out = []
    for c in range(channels):
        sig = 0.6 * np.sin(2 * np.pi * (220.0 + 110.0 * c) * t)
        sig += 0.2 * np.sin(2 * np.pi * 1375.0 * t) * np.exp(-3.0 * t)
        sig += 0.05 * rng.standard_normal(n)
        out.append(np.clip(sig, -1.0, 1.0))
    return np.stack(out, axis=1) if channels > 1 else out[0]


def digest(arr):
    flat = np.ascontiguousarray(arr, dtype="<f4").reshape(-1)
    return {
        "sha256": hashlib.sha256(flat.tobytes()).hexdigest(),
        "count": int(flat.size),
        "head_hex": [float(v).hex() for v in flat[:8]],
        "tail_hex": [float(v).hex() for v in flat[-8:]],
    }


def main():
    rng = np.random.default_rng(SEED)
    cases = [
        ("pcm16_mono_44100.wav", 4410, 1, 44100, "PCM_16"),
        ("pcm24_mono_44100.wav", 4410, 1, 44100, "PCM_24"),
        ("pcm16_stereo_22050.wav", 2205, 2, 22050, "PCM_16"),
    ]
    golden = {"seed": SEED, "reader": f"soundfile {sf.__version__} (libsndfile {sf.__libsndfile_version__})",
              "dtype": "float32", "cases": {}}
    for name, n, ch, rate, subtype in cases:
        path = os.path.join(HERE, name)
        data = synth(n, ch, rng)
        sf.write(path, data, rate, subtype=subtype)
        decoded, got_rate = sf.read(path, dtype="float32", always_2d=False)
        assert got_rate == rate
        golden["cases"][name] = {
            "subtype": subtype,
            "channels": ch,
            "samplerate": rate,
            "file_bytes": os.path.getsize(path),
            "file_sha256": hashlib.sha256(open(path, "rb").read()).hexdigest(),
            **digest(decoded),
        }
    with open(os.path.join(HERE, "audio_io_golden.json"), "w") as fh:
        json.dump(golden, fh, indent=2, sort_keys=True)
        fh.write("\n")
    # Plain TSV for the Rust oracle (no JSON parser in the harness):
    # file, count, sha256 of float32 little-endian samples
    with open(os.path.join(HERE, "audio_io_golden.tsv"), "w") as fh:
        fh.write("file\tcount\tsha256\n")
        for name, case in golden["cases"].items():
            fh.write(f"{name}\t{case['count']}\t{case['sha256']}\n")


if __name__ == "__main__":
    main()


# Other WAV layouts (oracle, parity row "WAV decode of other WAV layouts"). Kept in a separate TSV
# so the existing audio_io_golden.tsv that the gate reads is unchanged until porter's decoder
# handles these layouts; they are wired into the harness only then.
LAYOUT_CASES = [
    ("float32_mono_44100.wav", 4410, 1, 44100, "FLOAT"),
    ("pcm_u8_mono_8000.wav", 800, 1, 8000, "PCM_U8"),
    ("pcm16_3ch_48000.wav", 480, 3, 48000, "PCM_16"),
    ("pcm16_mono_37800.wav", 3780, 1, 37800, "PCM_16"),
]


def main_layouts():
    rng = np.random.default_rng(SEED + 1)
    rows = []
    for name, n, ch, rate, subtype in LAYOUT_CASES:
        path = os.path.join(HERE, name)
        data = synth(n, ch, rng)
        sf.write(path, data, rate, subtype=subtype)
        decoded, got_rate = sf.read(path, dtype="float32", always_2d=False)
        assert got_rate == rate
        rows.append((name, digest(decoded)["count"], digest(decoded)["sha256"]))
    with open(os.path.join(HERE, "audio_io_layouts_golden.tsv"), "w") as fh:
        fh.write("file\tcount\tsha256\n")
        for name, count, sha in rows:
            fh.write(f"{name}\t{count}\t{sha}\n")


if __name__ == "__main__":
    main_layouts()
