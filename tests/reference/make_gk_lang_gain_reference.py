"""Golden edit gain for the gk-lang `gain` operator (docs/language.md, gain row).

Independent of gk-lang: the rule written out here. Scripts are evaluated at beat 500 ms and
source 2000 ms. The rules:
- `gain R` sets the gain of the grains already placed (setter, last gain wins), not a
  placement; R is a finite linear factor > 0, else the statement is dropped and the list
  is unchanged.
- `pat tresillo` (cycle 2 beats = 1000 ms, 8 slots of 125 ms, x..x..x. hits at slots 0, 3, 6)
  tiles two cycles in 2000 ms: places 0, 375, 750, 1000, 1375, 1750.
- `pat bembe` (cycle 4 beats = 2000 ms, 12 slots of 166.67 ms, x.xx.x.xx.x. hits at slots
  0, 2, 3, 5, 7, 8, 10): places 0, 333, 500, 833, 1167, 1333, 1667 (whole ms, half up).
- `mix "SCRIPT"` appends the inner list, sorted stably by place (outer hits first on a tie).
- `mix "gain R | pat bembe"` is a no-op gain: pat replaces the empty list, so the bembe grains
  keep the default gain 1.0.
Run with `python3 -I`; the TSV goes to stdout. Columns: script, place_ms, gain.
"""
import math
import sys

BEAT_MS = 500
TOTAL_MS = 2000


def hits_places(pattern, cycle_beats):
    cycle_ms = cycle_beats * BEAT_MS
    slot_ms = cycle_ms / len(pattern)
    places = []
    cycle = 0
    while cycle * cycle_ms < TOTAL_MS:
        for i, c in enumerate(pattern):
            t = cycle * cycle_ms + i * slot_ms
            if c == "x" and t < TOTAL_MS:
                places.append(math.floor(t + 0.5))
        cycle += 1
    return places


def main():
    tresillo = hits_places("x..x..x.", 2)
    bembe = hits_places("x.xx.x.xx.x.", 4)
    # Stable sort by place: outer (tresillo) first on a tie, then inner (bembe).
    merged = sorted([(p, 1.0) for p in tresillo] + [(p, 0.5) for p in bembe],
                    key=lambda row: row[0])
    cases = [
        ("grid 1 | pat tresillo | gain 0.5", [(p, 0.5) for p in tresillo]),
        ("grid 1 | pat tresillo | gain 0.5 | gain 2", [(p, 2.0) for p in tresillo]),
        ("grid 1 | pat tresillo | gain 0", [(p, 1.0) for p in tresillo]),
        ("grid 1 | pat tresillo | gain 0.5 | gain -2", [(p, 0.5) for p in tresillo]),
        ('grid 1 | pat tresillo | mix "pat bembe | gain 0.5"', merged),
        ('grid 1 | pat tresillo | mix "pat bembe" | gain 0.5',
         [(p, 0.5) for p, _ in merged]),
        ('grid 1 | pat tresillo | mix "gain 0.5 | pat bembe"',
         [(p, 1.0) for p, _ in merged]),
    ]
    out = sys.stdout
    out.write("# script\tplace_ms\tgain\n")
    for script, rows in cases:
        for place, gain in rows:
            out.write(f"{script}\t{place}\t{gain:g}\n")


if __name__ == "__main__":
    main()
