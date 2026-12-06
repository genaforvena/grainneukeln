"""H7 oracle (TOLERANCES.md, Rhythm hallucination): every grain start of the Rust M1 render lies on the
floored grid (`beat_grid_floor_ms` in hallucination_golden.json) within 1 ms, and the render is non-empty.

Usage: check_h7.py <gk-cli binary> <scratch_dir>   (renders seed 0 into <scratch_dir>/<stem>/)
Exit: 0 every fixture GREEN, 2 any fixture RED, 3 UNKNOWN (missing golden or binary).
Grain starts come from the renderer's --dump-grains log, so this checks grain onsets, not WAV onsets.
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def main(argv):
    if len(argv) != 3:
        print("UNKNOWN usage: check_h7.py <gk-cli binary> <scratch_dir>")
        return 3
    binary, scratch = argv[1], argv[2]
    try:
        golden = json.load(open(os.path.join(HERE, "hallucination", "hallucination_golden.json")))
    except (OSError, ValueError) as e:
        print(f"UNKNOWN golden: {e}")
        return 3
    if not os.path.exists(binary):
        print(f"UNKNOWN binary missing: {binary}")
        return 3
    red = False
    for fx in golden["fixtures"]:
        name = fx["name"]
        stem = name[:-4]
        d = os.path.join(scratch, stem)
        os.makedirs(d, exist_ok=True)
        src = os.path.join(HERE, "hallucination", name)
        log = os.path.join(d, "grains.tsv")
        r = subprocess.run([binary, src, d, "amc", "--seed", "0", "--dump-grains", log],
                           capture_output=True, text=True)
        if r.returncode != 0:
            print(f"RED H7 {name}: render exit {r.returncode}: {r.stderr.strip()[-160:]}")
            red = True
            continue
        rows = [line.split() for line in open(log) if line.strip()]
        wavs = [f for f in os.listdir(d) if f.endswith("_rw.wav")]
        grid = fx["beat_grid_floor_ms"]
        off = [int(row[1]) for row in rows if min(abs(int(row[1]) - g) for g in grid) > 1]
        if not rows or not wavs or off:
            red = True
            print(f"RED H7 {name}: grains {len(rows)}, wav {len(wavs)}, off-grid starts {off[:5]}")
        else:
            print(f"GREEN H7 {name}: grains {len(rows)} all on the {len(grid)}-point floored grid")
    return 2 if red else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
