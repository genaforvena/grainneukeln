"""Statistical check of `rv` on the library mixer (oracle, parity row 180 neighbourhood: `m lib rv`).

Python's `m lib` reverse gate draws from an unseeded `random.Random()` (automixer/mixers/library_mixer.py
`_render_grain`), so a reversed render is not byte-reproducible. The owner's stats-oracle rule covers this:
the claim is about the RATE of reversed grains and about the GRID, not the bytes.

BOUND (written before any run; never loosen after a failing result):
  1. Rate: over N = 20000 draws of `maybe_reverse(seg, p, random.Random())`, the reversed fraction must lie
     within 4 standard errors of p, i.e. |rate - p| <= 4 * sqrt(p * (1 - p) / N), for p in {0.25, 0.5, 0.75}.
  2. Rate in the mixer: over the seeds below, `m lib lk 6 env 0 seed S lib sim rv 0.5` renders must reverse
     between 40% and 60% of all grains (the grain count is in the hundreds, so this is a loose sanity band
     around 0.5; it is not a tolerance on the bytes).
  3. Grid: for each seed, the grain positions, cluster sequence and labels with `rv 0.5` equal those with
     `rv 0` exactly. Reversal must not move a grain on the grid.
  4. Off-switch: `rv 0` reverses zero grains.

Source:  tests/reference/seam2_click_120bpm_22050.wav (mono, 22050 Hz, ~12 s, 120 BPM click; long enough for many grains).
Run 1 (first attempt, same bound) used cut_fixture_stereo_22050.wav: 8 grains per render, per-seed rates 0.500/0.125/0.750/0.750/0.500, RED by sample size, not by the reverse gate.
Generate / compare: PYTHONPATH=. .venv/bin/python -I tests/reference/make_lib_rv_stats_reference.py
Exit 0 = GREEN on all four parts; exit 2 = RED with the failing line printed.
"""
import math
import os
import random
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = "tests/reference/seam2_click_120bpm_22050.wav"
BASE = "amc l 120 m lib lk 6 env 0 lib sim"
SEEDS = [0, 1, 2, 3, 4]
N_DRAWS = 20000
PROBS = (0.25, 0.5, 0.75)


class _Seg:
    """Minimal stand-in for an AudioSegment: maybe_reverse only needs len() and reverse()."""

    def __len__(self):
        return 1

    def reverse(self):
        return _Seg()


def part_rate_of_gate():
    from automixer.effects.grain_shape import maybe_reverse

    fails = []
    for p in PROBS:
        seg = _Seg()
        rng = random.Random()
        hits = sum(1 for _ in range(N_DRAWS) if maybe_reverse(seg, p, rng) is not seg)
        rate = hits / N_DRAWS
        bound = 4 * math.sqrt(p * (1 - p) / N_DRAWS)
        ok = abs(rate - p) <= bound
        print(f"gate p={p}: rate {rate:.4f} bound +-{bound:.4f} {'ok' if ok else 'RED'}")
        if not ok:
            fails.append(p)
    return fails


def _mix(SampleCutter, LibraryAutoMixer, dest, cmd, reversed_log):
    cutter = SampleCutter(os.path.join(ROOT, SRC), dest)
    if not cutter.config_automix(cmd):
        raise SystemExit(f"Python refused {cmd}")
    _out, dbg = LibraryAutoMixer().mix(cutter.auto_mixer_config, return_debug=True)
    return dbg


def part_mixer():
    import automixer.mixers.library_mixer as lm
    from automixer.effects.grain_shape import maybe_reverse as real
    from automixer.mixers.library_mixer import LibraryAutoMixer
    from cutter.sample_cut_tool import SampleCutter

    counts = {"n": 0, "rev": 0}

    def counting(seg, prob, rng):
        out = real(seg, prob, rng)
        counts["n"] += 1
        counts["rev"] += out is not seg
        return out

    fails = []
    lm.maybe_reverse = counting
    try:
        for seed in SEEDS:
            with tempfile.TemporaryDirectory() as d0, tempfile.TemporaryDirectory() as d1:
                counts.update(n=0, rev=0)
                dbg0 = _mix(SampleCutter, LibraryAutoMixer, d0, f"{BASE} seed {seed} rv 0", None)
                rev0 = counts["rev"]
                counts.update(n=0, rev=0)
                dbg5 = _mix(SampleCutter, LibraryAutoMixer, d1, f"{BASE} seed {seed} rv 0.5", None)
                n5, rev5 = counts["n"], counts["rev"]
            rate5 = rev5 / n5 if n5 else float("nan")
            grid_same = all(
                [list(map(float, dbg0[k])) == list(map(float, dbg5[k])) for k in ("positions",)]
            ) and [int(x) for x in dbg0["sequence"]] == [int(x) for x in dbg5["sequence"]] and [
                int(x) for x in dbg0["labels"]
            ] == [int(x) for x in dbg5["labels"]]
            rate_ok = 0.40 <= rate5 <= 0.60
            print(f"seed {seed}: grains {n5}, reversed at rv 0.5 {rev5} ({rate5:.3f}) "
                  f"{'ok' if rate_ok else 'RED'}; rv 0 reversed {rev0}; grid equal {grid_same}")
            if rev0 != 0:
                fails.append(f"seed {seed} rv 0 reversed {rev0}")
            if not rate_ok:
                fails.append(f"seed {seed} rate {rate5:.3f}")
            if not grid_same:
                fails.append(f"seed {seed} grid differs")
    finally:
        lm.maybe_reverse = real
    return fails


def main():
    sys.path.insert(0, ROOT)
    os.chdir(ROOT)
    fails = part_rate_of_gate()
    fails += part_mixer()
    if fails:
        print("RED:", fails)
        return 2
    print("GREEN: rv gate rate, mixer rate band, grid equal, rv 0 reverses none")
    return 0


if __name__ == "__main__":
    sys.exit(main())
