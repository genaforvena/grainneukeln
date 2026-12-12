"""Levelled-export comparator for `amc m q seed 0` (oracle).

Golden: mq_seed0_golden.json. Criteria and limits: TOLERANCES.md, section
"`amc m q seed 0` on F1 and F3 (levelled export, mono, default channels)".

The golden stores the whole levelled Python export per case (zlib + base64 of int16), so this
script only compares: it renders each case with the Rust CLI and checks the shape exactly and every
sample within 4 LSB. Regenerating the golden is a separate, Python-only job and is deliberately not
offered here (`--write` would let a failing Rust render become the reference).

Usage: make_mq_reference.py --compare <rust-cli>
Prints one verdict line per case. Exit: 0 GREEN, 2 RED (any case fails), 3 UNKNOWN (missing golden,
missing CLI, a render that fails, or an unreadable WAV).
"""
import base64
import json
import os
import subprocess
import sys
import tempfile
import wave
import zlib

import numpy as np

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "mq_seed0_golden.json")
MAX_LSB = 4  # TOLERANCES.md, not loosened after a failing result


def _read_i16(path):
    with wave.open(path) as w:
        frames, rate, channels, width = w.getnframes(), w.getframerate(), w.getnchannels(), w.getsampwidth()
        raw = w.readframes(frames)
    if width != 2:
        raise ValueError(f"{path}: sample width {width}, expected 16-bit")
    return np.frombuffer(raw, dtype=np.int16).astype(np.int32), rate, channels


def main(argv):
    if len(argv) != 3 or argv[1] != "--compare":
        print("UNKNOWN usage: make_mq_reference.py --compare <rust-cli>")
        return 3
    cli = argv[2]
    try:
        cases = json.load(open(GOLDEN))["cases"]
    except (OSError, KeyError, ValueError) as error:
        print(f"UNKNOWN golden: {error}")
        return 3
    if not os.access(cli, os.X_OK):
        print(f"UNKNOWN CLI {cli} is not executable")
        return 3
    verdicts = []
    with tempfile.TemporaryDirectory() as tmp:
        for name, case in cases.items():
            want = np.frombuffer(zlib.decompress(base64.b64decode(case["i16_zlib_b64"])), dtype=np.int16).astype(np.int32)
            out = os.path.join(tmp, f"{name}.wav")
            try:
                run = subprocess.run([cli, case["source"], out, *case["amc"].split()], capture_output=True, text=True)
            except OSError as error:
                print(f"UNKNOWN {name}: cannot run {cli}: {error}")
                return 3
            if run.returncode != 0:
                print(f"UNKNOWN {name}: gk exited {run.returncode}: {run.stderr.strip()[:200]}")
                return 3
            try:
                got, rate, channels = _read_i16(out)
            except (OSError, wave.Error, ValueError) as error:
                print(f"UNKNOWN {name}: cannot read {out}: {error}")
                return 3
            shape = (len(got) == case["frames"] == len(want) and rate == case["rate"]
                     and channels == case["channels"])
            if not shape:
                verdicts.append((name, False,
                                 f"shape: frames {len(got)} vs golden {case['frames']}, "
                                 f"rate {rate} vs {case['rate']}, channels {channels} vs {case['channels']}"))
                continue
            diff = np.abs(got - want)
            worst = int(diff.max())
            verdicts.append((name, worst <= MAX_LSB,
                             f"{len(got)} frames, rate {rate}, channels {channels}; "
                             f"max |diff| {worst} LSB <= {MAX_LSB}, {(diff > MAX_LSB).sum()} over"))
    for name, good, detail in verdicts:
        print(f"{'GREEN' if good else 'RED'} {name}: {detail}")
    return 0 if all(good for _, good, _ in verdicts) else 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
