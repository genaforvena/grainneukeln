"""Golden edit list for gk-lang `grid 1 | slice 250 | pat tresillo | snap` (docs/language.md, snap row).

Independent of gk-lang: the rule written out here. One beat = 500 ms. `pat tresillo` is the library cycle of
2 beats = 1000 ms with 8 slots of 125 ms, hits x..x..x. at slots 0, 3, 6, so places 0, 375, 750 (the places
are unchanged by snap). snap sets speed = grain length / slot = 250 / 125 = 2.0, pitch kept.
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, speed_milli (1000 = 1.0).
"""
import math
import sys

BEAT_MS = 500
CYCLE_MS = 2 * BEAT_MS
PATTERN = "x..x..x."
GRAIN_MS = 250
SLOT_MS = CYCLE_MS / len(PATTERN)


def main():
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    speed_milli = math.floor(GRAIN_MS / SLOT_MS * 1000 + 0.5)
    for s, c in enumerate(PATTERN):
        if c == "x":
            out.write(f"{math.floor(s * SLOT_MS + 0.5)}\t{speed_milli}\n")


if __name__ == "__main__":
    main()
