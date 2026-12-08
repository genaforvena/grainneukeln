"""Compare a Rust `amc m q pat ...` WAV with a Python pattern-render golden (oracle, row 75).

Owned by oracle. Tolerance: EXACT. The WAV's int16 PCM bytes must hash to the golden's
`normalised_full_sha256_i16le_record_only` (the `_save_mix` loudness-normalised output, which is what
the CLI writes). Frame count, frame rate and channel count must also match.

Goldens are the Python `build_golden()` output of tests/reference/make_pattern_render_reference.py at
tag python-final (the generator is not in HEAD). Never regenerate one to match a Rust render.

Usage (from the repository root):

    python3 -I tests/reference/compare_pattern_render_sha.py <rust_render.wav> <golden.json>

Exit 0 = GREEN (exact), 2 = RED (mismatch), other = UNKNOWN (unreadable input).
"""
import hashlib
import json
import sys
import wave


def main(argv):
    if len(argv) != 3:
        print("usage: compare_pattern_render_sha.py <rust.wav> <golden.json>")
        return 3
    try:
        golden = json.load(open(argv[2]))
        w = wave.open(argv[1], "rb")
        frames = w.getnframes()
        data = w.readframes(frames)
    except (OSError, ValueError, wave.Error, KeyError) as exc:
        print(f"UNKNOWN: cannot read inputs: {exc}")
        return 3
    if w.getsampwidth() != 2:
        print(f"RED: sample width {w.getsampwidth()} bytes, expected 2 (int16)")
        return 2
    problems = []
    if frames != golden["frames"]:
        problems.append(f"frames {frames} != golden {golden['frames']}")
    if w.getframerate() != golden["frame_rate"]:
        problems.append(f"rate {w.getframerate()} != golden {golden['frame_rate']}")
    if w.getnchannels() != golden["channel_count"]:
        problems.append(f"channels {w.getnchannels()} != golden {golden['channel_count']}")
    got = hashlib.sha256(data).hexdigest()
    want = golden["normalised_full_sha256_i16le_record_only"]
    if got != want:
        problems.append(f"sha256 {got[:16]} != golden {want[:16]}")
    if problems:
        print("RED: " + "; ".join(problems))
        return 2
    print(f"GREEN: exact match, {frames} frames, sha256 {got[:16]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
