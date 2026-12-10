"""Golden edit list for gk-lang `grid 1 | slice /2 | euclid 3 8 | stretch 0.5` (docs/language.md, worked example
and the stretch row).

Independent of gk-lang: the rule written out here. One beat = 500 ms, so one window is 500 ms and `slice /2`
makes 250 ms grains. `euclid 3 8` hits slots 0, 3, 6 of 8 slots of 62.5 ms, so the hits are at 0, 187.5, 375 ms.
- Each placement is rounded once, half a millisecond away from zero, before stretch: 0, 188, 375.
- `stretch R` divides each out_ms by R once, after rounding: 0, 376, 750 for R = 0.5.
- Speed is not set (no ss or snap): 1000 (1.0). src_ms is not stretched and is not in this golden.
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, speed_milli (1000 = 1.0).
"""
import math
import sys

BEAT_MS = 500
SLOTS = 8
HITS = (0, 3, 6)
STRETCH = 0.5
SPEED_MILLI = 1000


def main():
    slot_ms = BEAT_MS / SLOTS
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    for s in HITS:
        placed = math.floor(s * slot_ms + 0.5)  # rounded once, before stretch
        out.write(f"{math.floor(placed / STRETCH + 0.5)}\t{SPEED_MILLI}\n")


if __name__ == "__main__":
    main()
