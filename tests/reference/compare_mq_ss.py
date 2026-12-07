"""Compare a Rust `amc m q ... ss` render with the Python golden (oracle, parity row "amc m q with ss").

Owned by oracle. Golden: tests/reference/<case>_golden.json from make_mq_ss_reference.py (cases mq_ss2_env0,
mq_ss2_env8). The CLI WAV is the LEVELLED mix (Python _save_mix calls normalize_loudness before export), so the checker
compares it with the cli_* fields (cli_frames, cli_head_i16le). The raw fields (frames, head_i16le) are for the
raw render_q check (cargo test mq_ss_golden), not for a CLI WAV. Checks on the WAV the Rust CLI writes:
  - frame_rate, channel count and frame count equal the golden (exact),
  - the first `head_samples` int16 samples are within 4 LSB of the golden (tests/reference/TOLERANCES.md).
Prints one verdict line. The full-length max absolute difference is printed for information.

Usage (repo root):  .venv/bin/python -I tests/reference/compare_mq_ss.py <case> <rust.wav>
Exit 0 GREEN, 2 RED, 3 UNKNOWN (missing golden or WAV, or unreadable WAV).
"""
import json
import os
import sys
import wave

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
TOL = 4


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 3
    case, wav_path = argv[1], argv[2]
    gold_path = os.path.join(HERE, f"{case}_golden.json")
    if not os.path.isfile(gold_path):
        print(f"UNKNOWN missing golden: {gold_path}")
        return 3
    if not os.path.isfile(wav_path):
        print(f"UNKNOWN missing Rust WAV: {wav_path}")
        return 3
    gold = json.load(open(gold_path))
    try:
        with wave.open(wav_path, "rb") as w:
            if w.getsampwidth() != 2:
                print(f"RED {case}: sample width {w.getsampwidth()} bytes, expected 2")
                return 2
            rate, ch, frames = w.getframerate(), w.getnchannels(), w.getnframes()
            raw = w.readframes(frames)
    except (wave.Error, EOFError) as e:
        print(f"UNKNOWN unreadable WAV {wav_path}: {e}")
        return 3
    samples = np.frombuffer(raw, dtype="<i2").astype(np.int32)
    gold_head = np.array(gold["cli_head_i16le"], dtype=np.int32)
    gold_frames = gold["cli_frames"]
    problems = []
    if rate != gold["frame_rate"]:
        problems.append(f"frame_rate {rate} != {gold['frame_rate']}")
    if ch != gold["channel_count"]:
        problems.append(f"channels {ch} != {gold['channel_count']}")
    if frames != gold_frames:
        problems.append(f"frames {frames} != {gold_frames}")
    head = samples[: gold["head_samples"]]
    if head.shape != gold_head.shape:
        problems.append(f"head length {head.shape[0]} != {gold_head.shape[0]}")
    else:
        d = int(np.max(np.abs(head - gold_head))) if head.size else 0
        if d > TOL:
            problems.append(f"head max |diff| {d} > {TOL} LSB")
    head_diff = int(np.max(np.abs(head - gold_head))) if head.shape == gold_head.shape and head.size else "n/a"
    print(f"{'RED' if problems else 'GREEN'} {case}: frames {frames} (golden {gold['frames']}), "
          f"head max |diff| {head_diff}" + (f"; {'; '.join(problems)}" if problems else ""))
    return 2 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
