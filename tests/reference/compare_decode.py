#!/usr/bin/env python3
"""Compare Rust decode dumps with decode_golden.json (tolerances: TOLERANCES.md "Decode mp3, ogg, flac, m4a, webm").

Usage: python3 -I compare_decode.py <dump_dir>
The dump dir is filled by `GK_DECODE_DUMP_DIR=<dump_dir> cargo test -p gk-audio --test decode_formats`.
Per file: frame count exact (frames = samples / channels); first 4096 samples |rust - python| <= 4 LSB.
Exit 0 when every file passes, 1 when any file fails, 2 when no file fails but a dump is missing.
"""
import array
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TOL = 4
HEAD = 4096


def main():
    dump_dir = sys.argv[1]
    golden = json.load(open(os.path.join(HERE, "decode_golden.json")))
    failed = False
    missing = False
    for name, want in golden["files"].items():
        path = os.path.join(dump_dir, name + ".i16")
        if not os.path.exists(path):
            # Keep going: a missing dump is reported and counted, the other files still run.
            print(f"{name}: MISSING dump {path} (no Rust decode for this format yet)")
            missing = True
            continue
        a = array.array("h")
        with open(path, "rb") as f:
            a.frombytes(f.read())
        ch = want["channels"]
        got_frames = len(a) // ch
        head = list(a[:HEAD])
        ref = want["head_i16le"]
        n = min(len(head), len(ref))
        diff = max((abs(x - y) for x, y in zip(head[:n], ref[:n])), default=None)
        frames_ok = got_frames == want["frames"]
        head_ok = diff is not None and diff <= TOL and len(head) == len(ref)
        ok = frames_ok and head_ok
        failed |= not ok
        print(f"{name}: {'PASS' if ok else 'FAIL'} frames rust={got_frames} golden={want['frames']} "
              f"head max diff={diff} (tolerance {TOL})")
    if failed:
        return 1
    return 2 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
