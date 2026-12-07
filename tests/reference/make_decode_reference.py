"""Decode golden for mp3, ogg and flac (oracle, parity row "mp3, ogg, flac, m4a, webm decode").

Owned by oracle. Tolerances: tests/reference/TOLERANCES.md section "Decode mp3, ogg, flac", written before
any Rust decode is compared. Never regenerate this golden to match a Rust result.

Steps:
  1. Encode the F1 fixture (tests/reference/m1/m1_F1_canonical.wav) once with ffmpeg into
     tests/reference/decode/F1.mp3 (libmp3lame), F1.ogg (libvorbis), F1.flac, F1.m4a (aac), F1.webm (libopus). Encoding is deterministic for
     a given ffmpeg build; the files are committed so the golden does not depend on re-encoding.
  2. Decode each file with the Python product path (pydub `AudioSegment.from_file`, ffmpeg underneath) at its
     native rate, int16.
  3. Write tests/reference/decode_golden.json: per file frame_rate, channels, frames (exact), first 4096
     int16 samples (4 LSB tolerance), sha256 of the head and of the full file (human reader only).

Run from the repo root:  .venv/bin/python tests/reference/make_decode_reference.py
"""
import hashlib
import json
import os
import subprocess
import sys

import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)

from pydub import AudioSegment  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "m1", "m1_F1_canonical.wav")
DIR = os.path.join(HERE, "decode")
GOLDEN = os.path.join(HERE, "decode_golden.json")
HEAD = 4096

ENCODES = {
    "F1.mp3": ["-codec:a", "libmp3lame", "-b:a", "128k"],
    "F1.ogg": ["-codec:a", "libvorbis", "-q:a", "4"],
    "F1.flac": ["-codec:a", "flac"],
    "F1.m4a": ["-codec:a", "aac", "-b:a", "128k"],
    "F1.webm": ["-codec:a", "libopus", "-b:a", "96k"],
}
FORMAT = {"F1.mp3": "mp3", "F1.ogg": "ogg", "F1.flac": "flac", "F1.m4a": "m4a", "F1.webm": "webm"}


def encode_inputs():
    os.makedirs(DIR, exist_ok=True)
    for name, codec in ENCODES.items():
        out = os.path.join(DIR, name)
        if os.path.exists(out):
            continue
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", SRC, "-vn", *codec, out],
                       check=True)


def decode(path, fmt):
    """Decode with pydub. pydub's ogg path yields 32-bit samples (sample_width 4) while mp3 and flac yield 16-bit;
    the golden is 16-bit for all three, so a 32-bit decode is converted with pydub's set_sample_width(2) (a
    right shift by 16 bits, i.e. truncation). Casting the 32-bit array to int16 directly would wrap and corrupt
    the reference, which an earlier version of this generator did; the original width is recorded."""
    seg = AudioSegment.from_file(path, fmt)
    original_width = seg.sample_width
    if seg.sample_width != 2:
        seg = seg.set_sample_width(2)
    samples = np.array(seg.get_array_of_samples(), dtype="<i2")
    return seg, samples, original_width


def main():
    encode_inputs()
    golden = {
        "generator": "tests/reference/make_decode_reference.py",
        "command": ".venv/bin/python tests/reference/make_decode_reference.py",
        "tolerance": "tests/reference/TOLERANCES.md section 'Decode mp3, ogg, flac'",
        "head_samples": HEAD,
        "files": {},
    }
    for name in ENCODES:
        seg, samples, original_width = decode(os.path.join(DIR, name), FORMAT[name])
        if not np.any(samples):
            raise RuntimeError(f"{name}: decoded silence; the golden would be meaningless")
        head = samples[:HEAD]
        golden["files"][name] = {
            "format": FORMAT[name],
            "frame_rate": seg.frame_rate,
            "channels": seg.channels,
            "sample_width": seg.sample_width,
            "decoded_sample_width": original_width,
            "frames": int(len(samples) // seg.channels),
            "head_sha256_i16le": hashlib.sha256(head.tobytes()).hexdigest(),
            "full_sha256_i16le": hashlib.sha256(samples.tobytes()).hexdigest(),
            "head_i16le": head.tolist(),
        }
        print(f"{name}: rate={seg.frame_rate} ch={seg.channels} frames={golden['files'][name]['frames']} "
              f"head_sha={golden['files'][name]['head_sha256_i16le'][:16]}")
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
