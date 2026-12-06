"""Generate the band-pass golden for the Rust port (seam 7, M2).

Owned by oracle. Run with the repo venv:
  .venv/bin/python tests/reference/make_band_pass_reference.py
Writes into tests/reference/band_pass/ only:
  - <case>.wav        (16-bit PCM, Python output, same frame rate and channel count as input)
  - manifest.json     (frame counts, sha256 of little-endian int16 samples, parameters, versions)

Python semantics reproduced: automixer/effects/band_pass.py
  band_pass_filer(low, high, seg) = low_pass_filter(high_pass_filter(seg, low), high)   (pydub 0.25)

Inputs are the committed 16-bit clips tests/reference/pcm16_mono_44100.wav (mono) and
tests/reference/pcm16_stereo_22050.wav (stereo). No third-party audio.

Cases: band_<fixture>_<low>_<high>, for (low, high) in [(200, 3000), (50, 8000)].
Tolerances are fixed in tests/reference/TOLERANCES.md ("Seam 7 - band pass") BEFORE any Rust is
compared. Never regenerate the golden to make a failing Rust result pass.
"""
import hashlib
import json
import os
import sys

import librosa
import numpy as np
import pydub

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, ROOT)

from automixer.effects.band_pass import band_pass_filer  # noqa: E402

OUT = os.path.join(HERE, "band_pass")
FIXTURES = {
    "mono44k": os.path.join(HERE, "pcm16_mono_44100.wav"),
    "stereo22k": os.path.join(HERE, "pcm16_stereo_22050.wav"),
}
CUTOFFS = [(200, 3000), (50, 8000)]


def sha256_i16le(samples):
    return hashlib.sha256(np.ascontiguousarray(samples, dtype="<i2").tobytes()).hexdigest()


def main():
    os.makedirs(OUT, exist_ok=True)
    manifest = {
        "generator": "tests/reference/make_band_pass_reference.py",
        "command": ".venv/bin/python tests/reference/make_band_pass_reference.py",
        "librosa_version": librosa.__version__,
        "numpy_version": np.__version__,
        "pydub_version": getattr(pydub, "__version__", "unknown"),
        "dtype": "int16",
        "cases": [],
    }
    for fix, path in FIXTURES.items():
        seg = pydub.AudioSegment.from_wav(path)
        assert seg.sample_width == 2, f"{fix} is not 16-bit"
        for low, high in CUTOFFS:
            out = band_pass_filer(low, high, seg)
            name = f"band_{fix}_{low}_{high}"
            wav_path = os.path.join(OUT, name + ".wav")
            out.export(wav_path, format="wav")
            samples = np.array(out.get_array_of_samples(), dtype=np.int16)
            frames = len(samples) // out.channels
            manifest["cases"].append({
                "case": name,
                "fixture": fix,
                "file": os.path.relpath(wav_path, ROOT),
                "frame_rate": out.frame_rate,
                "channels": out.channels,
                "sample_width": out.sample_width,
                "in_frames": len(seg.get_array_of_samples()) // seg.channels,
                "out_frames": int(frames),
                "out_ms": int(len(out)),
                "out_peak_abs": int(np.max(np.abs(samples))) if samples.size else 0,
                "out_sha256_i16le": sha256_i16le(samples),
                "params": {"low_hz": low, "high_hz": high},
            })

    with open(os.path.join(OUT, "manifest.json"), "w", encoding="utf-8") as fh:
        json.dump(manifest, fh, indent=2, sort_keys=True)
        fh.write("\n")
    for c in manifest["cases"]:
        print(f"{c['case']:28s} ch={c['channels']} rate={c['frame_rate']} "
              f"in={c['in_frames']} out={c['out_frames']} peak={c['out_peak_abs']} "
              f"sha={c['out_sha256_i16le'][:12]}")


if __name__ == "__main__":
    main()
