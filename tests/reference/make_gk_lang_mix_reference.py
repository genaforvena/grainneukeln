"""Golden edit list for gk-lang `mix` (docs/language.md, mix row).

Independent of gk-lang: the rule written out here. Script `grid 1 | pat tresillo | mix "pat bembe"`,
beat 500 ms, source 2000 ms.
- `pat tresillo` (library cycle 2 beats = 1000 ms, 8 slots of 125 ms, x..x..x. hits at slots 0, 3, 6)
  replaces the grid list: hits at 0, 375, 750 in each cycle, two cycles in 2000 ms.
- `mix "pat bembe"` runs bembe from an empty list (library cycle 4 beats = 2000 ms, 12 slots of
  166.67 ms, x.xx.x.xx.x. hits at slots 0, 2, 3, 5, 7, 8, 10) and appends its grains. Coincident hits
  are kept (mix does not merge them, unlike poly).
- The merged list is sorted by output time. Places are whole ms, rounded half up.
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, speed_milli (1000 = 1.0, no ss).
"""
import math
import sys

BEAT_MS = 500
TOTAL_MS = 2000
SPEED_MILLI = 1000


def hits_places(pattern, cycle_beats):
    """Places of the 'x' hits, the pattern tiled over the whole source."""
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
    merged = sorted(tresillo + bembe)
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    for p in merged:
        out.write(f"{p}\t{SPEED_MILLI}\n")


if __name__ == "__main__":
    main()
