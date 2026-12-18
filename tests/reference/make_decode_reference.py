"""Decode golden for mp3, ogg, flac, m4a, webm and the newer WAV/ALAC/Opus layouts.

Owned by oracle. Tolerances: tests/reference/TOLERANCES.md section "Decode mp3, ogg, flac, m4a, webm",
written before any Rust decode is compared. Never regenerate this golden to match a Rust result.

Steps:
  1. Encode the F1 fixture (tests/reference/m1/m1_F1_canonical.wav) once with ffmpeg into
     tests/reference/decode/F1.mp3 (libmp3lame), F1.ogg (libvorbis), F1.flac, F1.m4a (aac),
     F1.webm (libopus). Encoding is deterministic for a given ffmpeg build; the files are
     committed so the golden does not depend on re-encoding.
  2. For the layouts added 2026-12-18, a deterministic 0.5 s synthetic clip (22050 Hz mono,
     200 Hz tone plus an 8 Hz square envelope) is encoded or written into
     tests/reference/decode/alac.m4a (ffmpeg alac), opus_trim.ogg (ffmpeg libopus),
     pcm_f64le.wav (64-bit float WAV) and pcm32_fmtex18.wav (32-bit PCM with an 18-byte
     WAVEFORMATEX fmt chunk).
  3. Decode each file with the reference reader: pydub `AudioSegment.from_file` (ffmpeg
     underneath) at its native rate, int16, for the compressed formats; soundfile 0.14.0
     `read(dtype="float32")` followed by round(x * 32768) clipped to int16 for the two WAV
     layouts pydub cannot read.
  4. Write tests/reference/decode_golden.json: per file frame_rate, channels, frames (exact),
     first 4096 int16 samples (4 LSB tolerance), sha256 of the head and of the full file
     (human reader only).

Run from the repo root:  .venv/bin/python tests/reference/make_decode_reference.py
"""
import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile

import numpy as np

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)

from pydub import AudioSegment  # noqa: E402
import soundfile as sf  # noqa: E402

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

# New layouts (oracle, 2026-12-18). The synthetic clip is deterministic: no random seed needed.
NEW_ENCODES = {
    "alac.m4a": ["-codec:a", "alac"],
    "opus_trim.ogg": ["-codec:a", "libopus", "-b:a", "64k"],
}
NEW_FORMAT = {"alac.m4a": "m4a", "opus_trim.ogg": "ogg", "pcm_f64le.wav": "wav", "pcm32_fmtex18.wav": "wav"}


def synthetic_source():
    sr = 22050
    n = 11025
    t = np.arange(n, dtype=np.float64) / sr
    pulses = np.where((np.arange(n) % 500) < 20, 1.0, -1.0)
    x = np.clip(0.5 * np.sin(2 * np.pi * 200 * t) + 0.2 * pulses, -1.0, 1.0)
    return sr, x


def encode_inputs():
    os.makedirs(DIR, exist_ok=True)
    for name, codec in ENCODES.items():
        out = os.path.join(DIR, name)
        if os.path.exists(out):
            continue
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", SRC, "-vn", *codec, out],
                       check=True)


def write_new_inputs():
    os.makedirs(DIR, exist_ok=True)
    sr, x = synthetic_source()
    pcm16 = (np.clip(x, -1.0, 1.0) * 32767.0).round().astype("<i2")
    with tempfile.TemporaryDirectory() as td:
        src = os.path.join(td, "src.wav")
        raw = pcm16.tobytes()
        hdr = (b"RIFF" + struct.pack("<I", 36 + len(raw)) + b"WAVEfmt " +
               struct.pack("<IHHIIHH", 16, 1, 1, sr, sr * 2, 2, 16) +
               b"data" + struct.pack("<I", len(raw)))
        with open(src, "wb") as f:
            f.write(hdr + raw)
        for name, codec in NEW_ENCODES.items():
            out = os.path.join(DIR, name)
            if os.path.exists(out):
                continue
            subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", src, "-vn", *codec, out],
                           check=True)
    f64 = os.path.join(DIR, "pcm_f64le.wav")
    if not os.path.exists(f64):
        raw = x.astype("<f8").tobytes()
        hdr = (b"RIFF" + struct.pack("<I", 36 + len(raw)) + b"WAVEfmt " +
               struct.pack("<IHHIIHH", 16, 3, 1, sr, sr * 8, 8, 64) +
               b"data" + struct.pack("<I", len(raw)))
        with open(f64, "wb") as f:
            f.write(hdr + raw)
    pcm32 = os.path.join(DIR, "pcm32_fmtex18.wav")
    if not os.path.exists(pcm32):
        raw = (np.clip(x, -1.0, 1.0) * 2147483647.0).round().astype("<i4").tobytes()
        fmt = struct.pack("<HHIIHH", 1, 1, sr, sr * 4, 4, 32) + struct.pack("<H", 0)
        hdr = (b"RIFF" + struct.pack("<I", 4 + 8 + len(fmt) + 8 + len(raw)) +
               b"WAVEfmt " + struct.pack("<I", len(fmt)) + fmt +
               b"data" + struct.pack("<I", len(raw)))
        with open(pcm32, "wb") as f:
            f.write(hdr + raw)


def decode_pydub(path, fmt):
    """Decode with pydub. pydub's ogg path yields 32-bit samples (sample_width 4) while mp3 and flac yield 16-bit;
    the golden is 16-bit for all, so a 32-bit decode is converted with pydub's set_sample_width(2) (a
    right shift by 16 bits, i.e. truncation). Casting the 32-bit array to int16 directly would wrap and corrupt
    the reference, which an earlier version of this generator did; the original width is recorded."""
    seg = AudioSegment.from_file(path, fmt)
    original_width = seg.sample_width
    if seg.sample_width != 2:
        seg = seg.set_sample_width(2)
    samples = np.array(seg.get_array_of_samples(), dtype="<i2")
    return seg.frame_rate, seg.channels, samples, original_width


def decode_wav_layout(path):
    """Decode a WAV layout pydub cannot read (64-bit float, 18-byte WAVEFORMATEX PCM32) with soundfile,
    the seam-1 reference reader. soundfile yields float32; scale to int16 the same way the Rust dump does."""
    data, rate = sf.read(path, dtype="float32", always_2d=False)
    if data.ndim == 1:
        data = data[:, None]
    channels = data.shape[1]
    samples = np.clip(np.round(data.astype(np.float64) * 32768.0), -32768, 32767).astype("<i2").reshape(-1)
    return rate, channels, samples, 4


def main():
    encode_inputs()
    write_new_inputs()
    golden = {
        "generator": "tests/reference/make_decode_reference.py",
        "command": ".venv/bin/python tests/reference/make_decode_reference.py",
        "tolerance": "tests/reference/TOLERANCES.md section 'Decode mp3, ogg, flac, m4a, webm'",
        "head_samples": HEAD,
        "files": {},
    }
    names = list(ENCODES) + list(NEW_ENCODES) + ["pcm_f64le.wav", "pcm32_fmtex18.wav"]
    for name in names:
        path = os.path.join(DIR, name)
        fmt = FORMAT.get(name) or NEW_FORMAT[name]
        if name in ("pcm_f64le.wav", "pcm32_fmtex18.wav"):
            rate, channels, samples, original_width = decode_wav_layout(path)
        else:
            rate, channels, samples, original_width = decode_pydub(path, fmt)
        if not np.any(samples):
            raise RuntimeError(f"{name}: decoded silence; the golden would be meaningless")
        head = samples[:HEAD]
        golden["files"][name] = {
            "format": fmt,
            "frame_rate": rate,
            "channels": channels,
            "sample_width": 2,
            "decoded_sample_width": original_width,
            "frames": int(len(samples) // channels),
            "head_sha256_i16le": hashlib.sha256(head.tobytes()).hexdigest(),
            "full_sha256_i16le": hashlib.sha256(samples.tobytes()).hexdigest(),
            "head_i16le": head.tolist(),
        }
        print(f"{name}: rate={rate} ch={channels} frames={golden['files'][name]['frames']} "
              f"head_sha={golden['files'][name]['head_sha256_i16le'][:16]}")
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
