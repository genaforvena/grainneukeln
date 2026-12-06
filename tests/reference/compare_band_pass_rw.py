"""Band-pass rw comparator (oracle). Compares one rendered WAV with `band_pass_rw_golden.json`
using the tolerances in TOLERANCES.md, section "Band filter rw".

Usage: compare_band_pass_rw.py <rendered.wav> [golden.json]
Stdlib only. Exit: 0 every metric GREEN, 2 any metric RED, 3 UNKNOWN (missing or unreadable input).
"""
import json
import os
import struct
import sys
import wave

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "band_pass_rw_golden.json")


def main(argv):
    if len(argv) not in (2, 3):
        print("UNKNOWN usage: compare_band_pass_rw.py <rendered.wav> [golden.json]")
        return 3
    wav_path = argv[1]
    golden_path = argv[2] if len(argv) == 3 else GOLDEN
    try:
        g = json.load(open(golden_path))
    except (OSError, ValueError) as e:
        print(f"UNKNOWN golden: {e}")
        return 3
    try:
        w = wave.open(wav_path, "rb")
    except (OSError, wave.Error) as e:
        print(f"UNKNOWN decode {wav_path}: {e}")
        return 3
    with w:
        ch, width, rate, n = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        if width != 2:
            print(f"UNKNOWN sample width {width} (golden is int16)")
            return 3
        raw = w.readframes(n)
    verdicts = []
    fr_ok = n == g["frames"] and rate == g["frame_rate"] and ch == g["channel_count"]
    verdicts.append(("frames", "GREEN" if fr_ok else "RED",
                     f"frames {n} vs {g['frames']}, rate {rate} vs {g['frame_rate']}, channels {ch}"))
    k = g["head_samples"]
    samples = struct.unpack("<%dh" % (len(raw) // 2), raw)[0:k * ch:ch]
    head = g["head_i16le"]
    if len(samples) < len(head):
        verdicts.append(("head", "RED", f"render has {len(samples)} head samples, golden {len(head)}"))
    else:
        diff = max(abs(a - b) for a, b in zip(samples, head))
        verdicts.append(("head", "GREEN" if diff <= 4 else "RED", f"max abs diff {diff} <= 4 LSB"))
    for name, v, detail in verdicts:
        print(f"{name:8s} {v:6s} {detail}")
    return 0 if all(v == "GREEN" for _, v, _ in verdicts) else 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
