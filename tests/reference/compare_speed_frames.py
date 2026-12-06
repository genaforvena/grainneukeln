"""Whole-track speed oracle (parity row "Whole-track speed", `s <rate>`), owned by oracle.

Python semantics: automixer/runner.py applies change_audioseg_tempo(mix, speed) to the finished mix
when speed != 1.0. The golden length is round(len_in / rate) frames (librosa.effects.time_stretch).

Usage (repo venv, from the repo root):
  .venv/bin/python -I tests/reference/compare_speed_frames.py <render_root>

<render_root> must contain:
  u/m1_F1_canonical_rw.wav     Rust unity render, F1, seed 0   (`amc`)
  s05/m1_F1_canonical_rw.wav   Rust render, F1, seed 0         (`amc s 0.5`)
  s2/m1_F1_canonical_rw.wav    Rust render, F1, seed 0         (`amc s 2`)

Verdict per rate: frame count of the Rust render must equal the Python change_audioseg_tempo output
frame count applied to the unity render (and round(len/rate)). Exit 0 GREEN (all equal), 2 RED (any
differs), 3 UNKNOWN (a render is missing or unreadable). Tolerance is exact equality, fixed before
the comparison and not loosened after a result.
"""
import os
import sys

import pydub

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, ROOT)
from automixer.effects.change_tempo import change_audioseg_tempo  # noqa: E402

NAME = "m1_F1_canonical_rw.wav"
CASES = [("s05", 0.5), ("s2", 2.0)]


def frames(seg):
    return len(seg.get_array_of_samples()) // seg.channels


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 3
    root = sys.argv[1]
    paths = {k: os.path.join(root, k, NAME) for k in ["u"] + [c[0] for c in CASES]}
    missing = [p for p in paths.values() if not os.path.isfile(p)]
    if missing:
        print("UNKNOWN missing render(s): " + ", ".join(missing))
        return 3
    base = pydub.AudioSegment.from_wav(paths["u"])
    red = False
    for key, rate in CASES:
        rust = pydub.AudioSegment.from_wav(paths[key])
        py = change_audioseg_tempo(base, rate, verbose=False)
        expect = round(frames(base) / rate)
        ok = frames(rust) == frames(py) == expect
        red = red or not ok
        print(f"speed {rate}: python_frames={frames(py)} rust_frames={frames(rust)} "
              f"round(len/rate)={expect} verdict={'GREEN' if ok else 'RED'}")
    return 2 if red else 0


if __name__ == "__main__":
    sys.exit(main())
