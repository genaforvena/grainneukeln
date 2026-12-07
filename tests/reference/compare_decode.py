#!/usr/bin/env python3
"""Compare Rust decode dumps with decode_golden.json (tolerances: TOLERANCES.md "Decode mp3, ogg, flac").

Usage: python3 -I compare_decode.py <dump_dir>
The dump dir is filled by `GK_DECODE_DUMP_DIR=<dump_dir> cargo test -p gk-audio --test decode_formats`.
Per file: frame count exact (frames = samples / channels); first 4096 samples |rust - python| <= 4 LSB.
Exit 0 when every file passes, 1 on any failure, 2 when a dump is missing.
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
    status = 0
    for name, want in golden["files"].items():
        path = os.path.join(dump_dir, name + ".i16")
        if not os.path.exists(path):
            print(f"{name}: MISSING dump {path}")
            return 2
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
        status |= 0 if ok else 1
        print(f"{name}: {'PASS' if ok else 'FAIL'} frames rust={got_frames} golden={want['frames']} "
              f"head max diff={diff} (tolerance {TOL})")
    return status


if __name__ == "__main__":
    sys.exit(main())
