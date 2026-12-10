"""Golden edit list for gk-lang `mirror` (docs/language.md, mirror row).

Independent of gk-lang: the rule written out here. Script `grid 1 | pat tresillo | mirror`, beat 500 ms,
source 2000 ms.
- `pat tresillo` is the reference: library cycle 2 beats = 1000 ms, 8 slots of 125 ms, hits x..x..x.
  at slots 0, 3, 6, so grains at 0, 375, 750 and again at 1000, 1375, 1750.
- `mirror` reverses the hits inside each cycle: a hit in slot s moves to slot 8 - 1 - s. So slots 0, 3, 6
  become 7, 4, 1 (.x..x..x), i.e. places 875, 500, 125 in each cycle, and 1875, 1500, 1125 in the second.
- The list is sorted by output time. Places are whole ms, rounded half up.
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, speed_milli (1000 = 1.0, no ss).
"""
import math
import sys

BEAT_MS = 500
TOTAL_MS = 2000
SPEED_MILLI = 1000
PATTERN = "x..x..x."
CYCLE_BEATS = 2


def main():
    cycle_ms = CYCLE_BEATS * BEAT_MS
    slots = len(PATTERN)
    slot_ms = cycle_ms / slots
    hit_slots = [i for i, c in enumerate(PATTERN) if c == "x"]
    mirrored_slots = [slots - 1 - s for s in hit_slots]
    places = []
    cycle = 0
    while cycle * cycle_ms < TOTAL_MS:
        for s in mirrored_slots:
            t = cycle * cycle_ms + s * slot_ms
            if t < TOTAL_MS:
                places.append(math.floor(t + 0.5))
        cycle += 1
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    for p in sorted(places):
        out.write(f"{p}\t{SPEED_MILLI}\n")


if __name__ == "__main__":
    main()
