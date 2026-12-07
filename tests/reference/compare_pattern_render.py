"""Compare a Rust `amc m q pat clave32 rot 4 seed 24204` render with the Python golden (oracle).

Owned by oracle. Tolerance: EXACT. Frame count, frame rate, channel count and every int16 sample of the
full render must equal the raw Python mixer output recorded in pattern_render_golden.json. The Rust CLI
writes the raw mixer output (loudness normalisation on export is parity row "Loudness normalisation on
export", no CLI consumer yet), so the comparison is against `full_sha256_i16le`, not the normalised record.

Usage (from the repository root):

    python3 -I tests/reference/compare_pattern_render.py <rust_render.wav>

Exit 0 = GREEN (exact), 2 = RED (a mismatch, with the first differing sample), other = UNKNOWN.
"""
import array
import hashlib
import json
import os
import sys
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
GOLDEN = os.path.join(HERE, "pattern_render_golden.json")


def main(argv):
    if len(argv) not in (2, 3):
        print("usage: compare_pattern_render.py <rust_render.wav> [golden.json]")
        return 3
    golden_path = argv[2] if len(argv) == 3 else GOLDEN
    with open(golden_path, encoding="utf-8") as fh:
        g = json.load(fh)
    try:
        w = wave.open(argv[1], "rb")
    except (OSError, wave.Error) as exc:
        print(f"UNKNOWN: cannot read {argv[1]}: {exc}")
        return 3
    with w:
        if w.getsampwidth() != 2:
            print(f"RED: sample width {w.getsampwidth()} bytes, golden is 16-bit")
            return 2
        frames = w.getnframes()
        rate = w.getframerate()
        ch = w.getnchannels()
        raw = w.readframes(frames)
    samples = array.array("h")
    samples.frombytes(raw)
    if sys.byteorder == "big":
        samples.byteswap()

    verdicts = []
    verdicts.append(("frames", frames == g["frames"], f"{frames} vs {g['frames']}"))
    verdicts.append(("frame_rate", rate == g["frame_rate"], f"{rate} vs {g['frame_rate']}"))
    verdicts.append(("channels", ch == g["channel_count"], f"{ch} vs {g['channel_count']}"))
    sha = hashlib.sha256(samples.tobytes()).hexdigest()
    verdicts.append(("full_sha256_i16le", sha == g["full_sha256_i16le"], sha[:16] + " vs " + g["full_sha256_i16le"][:16]))
    head = list(samples[: g["head_samples"]])
    diff = next((i for i, (a, b) in enumerate(zip(head, g["head_i16le"])) if a != b), None)
    verdicts.append(("head_first_diff", diff is None, "none" if diff is None else f"sample {diff}"))

    ok = all(v[1] for v in verdicts)
    for name, passed, detail in verdicts:
        print(f"{'GREEN' if passed else 'RED'} {name}: {detail}")
    print("GREEN exact" if ok else "RED")
    return 0 if ok else 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
