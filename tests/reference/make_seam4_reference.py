"""Generate the seam 4 structure golden: rolling windows, step and grains per window.

Owned by oracle. Run with the repo venv:
  .venv/bin/python tests/reference/make_seam4_reference.py
Writes tests/reference/seam4_golden.json only.

Input grid per fixture: `beat_grid_floor_ms` from hallucination/hallucination_golden.json (the same
grid the Rust side receives), so this checks the structure math in isolation, not the tracker.
Dividers: 1 to 10 (the `w <1-10>` flag range). Grain length (sample_length_ms): 120, the value the Rust tests use.

Per case the Python reference records:
- window_count: len(list(automixer.iterators.rolling_window.rolling_window(grid, divider)))
- window_size: length of the first window tuple (0 when there are no windows)
- step_ms: automixer.utils.calculate_step(grid), which must be integer-valued
- grains_per_window: the count the `rw` loop in automixer/mixers/default_mixer.py emits per window,
  simulated with the real loop shape: first grain appended (total = L), then while total < int(step)
  another grain of length L is appended.
- grain_count: window_count * grains_per_window (grains of one render with no target cut).

Tolerance: exact (integers). See tests/reference/TOLERANCES.md, "Seam 4 structure".
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, REPO)

from automixer.iterators.rolling_window import rolling_window  # noqa: E402
from automixer.utils import calculate_step  # noqa: E402

SAMPLE_LENGTH_MS = 120
DIVIDERS = list(range(1, 11))  # the w <1-10> flag range


def grains_per_window(step_int, length):
    total = length
    n = 1
    while total < step_int:
        total += length
        n += 1
    return n


def main():
    with open(os.path.join(HERE, "hallucination", "hallucination_golden.json")) as fh:
        hall = json.load(fh)
    cases = []
    for f in hall["fixtures"]:
        grid = [int(x) for x in f["beat_grid_floor_ms"]]
        step = calculate_step(grid)
        if float(step) != int(step):
            raise SystemExit(f"{f['name']}: non-integer step {step!r}")
        step_int = int(step)
        gpw = grains_per_window(step_int, SAMPLE_LENGTH_MS)
        for d in DIVIDERS:
            windows = list(rolling_window(grid, d))
            count = len(windows)
            size = len(windows[0]) if windows else 0
            cases.append(
                {
                    "fixture": f["name"],
                    "divider": d,
                    "window_count": count,
                    "window_size": size,
                    "step_ms": step_int,
                    "grains_per_window": gpw,
                    "grain_count": count * gpw,
                }
            )
    out = {
        "generator": "make_seam4_reference.py",
        "sample_length_ms": SAMPLE_LENGTH_MS,
        "dividers": DIVIDERS,
        "cases": cases,
    }
    path = os.path.join(HERE, "seam4_golden.json")
    with open(path, "w") as fh:
        json.dump(out, fh, indent=1)
        fh.write("\n")
    print(f"wrote {len(cases)} cases to {path}")


if __name__ == "__main__":
    main()
