"""Capture measurement golden (oracle): Python `capture/mic.py` `measure()` and `describe()`.

Each case is a WAV built from a small recipe (rate, channels, frames, loud or silent, declared data size,
the holders list), written to a temp directory, measured by `mic.measure` and described by `mic.describe`.
The Rust side (`crates/gk-capture/tests/measure_golden.rs`) rebuilds the same bytes from the same recipe and
compares `measure_wav` and `describe` field by field. The recipe is the input, so the golden stays small.

Loud samples: 12000 for frames whose index // 50 is even, -12000 otherwise (a 16-bit square wave).
Silent samples: 0. Declared data size "streamed" is 0xFFFFFFFF in both the RIFF and data sizes, the placeholder
a backend writes before a clean exit; Python's `repair_wav_header` must fix it from the bytes on disk.

Run: .venv/bin/python -I tests/reference/make_capture_measure_reference.py
Regenerate only from this script, never to match a Rust result.
"""
import json
import os
import struct
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
import capture.mic as mic  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "capture_measure_golden.json")

CASES = [
    {"name": "loud_mono_44100_1s", "rate": 44100, "channels": 1, "frames": 44100,
     "loud": True, "declared": "true", "holders": []},
    {"name": "silent_mono_44100_1s", "rate": 44100, "channels": 1, "frames": 44100,
     "loud": False, "declared": "true", "holders": []},
    {"name": "silent_with_a_holder_mono_44100_1s", "rate": 44100, "channels": 1, "frames": 44100,
     "loud": False, "declared": "true",
     "holders": [
         {"device": "pcm0D0c", "pid": 4242, "command": "arecord -D hw:0,0 -f S16_LE /tmp/x.wav"},
         {"device": "pcm0D0c", "pid": 9, "command": "/usr/bin/grainneukeln-cli --record 3"},
     ]},
    {"name": "short_loud_stereo_16000_0.4s", "rate": 16000, "channels": 2, "frames": 6400,
     "loud": True, "declared": "true", "holders": []},
    {"name": "empty_data_mono_44100", "rate": 44100, "channels": 1, "frames": 0,
     "loud": True, "declared": "true", "holders": []},
    {"name": "streamed_header_loud_mono_44100_1s", "rate": 44100, "channels": 1, "frames": 44100,
     "loud": True, "declared": "streamed", "holders": []},
]


def samples(case):
    out = bytearray()
    for i in range(case["frames"]):
        for _ch in range(case["channels"]):
            if case["loud"]:
                v = 12000 if (i // 50) % 2 == 0 else -12000
            else:
                v = 0
            out += struct.pack("<h", v)
    return bytes(out)


def wav_bytes(case):
    data = samples(case)
    if case["declared"] == "streamed":
        riff_size = data_size = 0xFFFFFFFF
    else:
        riff_size = 36 + len(data)
        data_size = len(data)
    rate, ch = case["rate"], case["channels"]
    head = b"RIFF" + struct.pack("<I", riff_size) + b"WAVE"
    fmt = b"fmt " + struct.pack("<IHHIIHH", 16, 1, ch, rate, rate * ch * 2, ch * 2, 16)
    return head + fmt + b"data" + struct.pack("<I", data_size) + data


def main():
    cases = []
    with tempfile.TemporaryDirectory() as tmp:
        for case in CASES:
            path = os.path.join(tmp, case["name"] + ".wav")
            with open(path, "wb") as fh:
                fh.write(wav_bytes(case))
            m = mic.measure(path)
            holders = case["holders"]
            cases.append({
                "name": case["name"],
                "recipe": {k: case[k] for k in ("rate", "channels", "frames", "loud", "declared")},
                "holders": holders,
                "measure": {
                    "duration_s": m["duration_s"],
                    "rate": m["rate"],
                    "channels": m["channels"],
                    "frames": m["frames"],
                    "rms": m["rms"],
                    "peak": m["peak"],
                    "silent": m["silent"],
                    "too_short": m["too_short"],
                },
                "describe": mic.describe(m, holders),
            })
    out = {
        "generator": "tests/reference/make_capture_measure_reference.py",
        "command": ".venv/bin/python -I tests/reference/make_capture_measure_reference.py",
        "constants": {"SILENCE_RMS": mic.SILENCE_RMS, "MIN_USEFUL_SECONDS": mic.MIN_USEFUL_SECONDS},
        "cases": cases,
        "tolerance": "exact equality of every field and of the describe line",
    }
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(out, fh, indent=1, ensure_ascii=False)
        fh.write("\n")
    print(f"wrote {OUT} ({len(cases)} cases)")


if __name__ == "__main__":
    main()
