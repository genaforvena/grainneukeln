#!/usr/bin/env python3
"""Compare Rust read_wav output with audio_io_layouts_golden.tsv (exact count and sha256).

Usage: python3 -I compare_audio_io_layouts.py <dump_dir>
The dump dir is filled by `GK_LAYOUT_DUMP_DIR=<dump_dir> cargo test -p gk-audio --test audio_io_layouts`.
Exit 0 when every row matches exactly, 1 on any mismatch, 2 when a dump is missing.
"""
import hashlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def main():
    dump_dir = sys.argv[1]
    rows = open(os.path.join(HERE, "audio_io_layouts_golden.tsv")).read().splitlines()[1:]
    status = 0
    for row in rows:
        name, want_count, want_sha = row.split("\t")
        path = os.path.join(dump_dir, name + ".f32")
        if not os.path.exists(path):
            print(f"MISSING {name}")
            status = 2 if status == 0 else status
            continue
        data = open(path, "rb").read()
        count = len(data) // 4
        sha = hashlib.sha256(data).hexdigest()
        ok = count == int(want_count) and sha == want_sha
        print(f"{'PASS' if ok else 'FAIL'} {name} count {count}/{want_count} sha {'match' if sha == want_sha else 'differs'}")
        if not ok and status == 0:
            status = 1
    return status


if __name__ == "__main__":
    sys.exit(main())
