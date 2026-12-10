"""Golden edit list for gk-lang `mute` (docs/language.md, mute row).

Independent of gk-lang: the rule written out here. Script `grid 1 | pat tresillo | mute 1`, beat 500 ms,
source 2000 ms.
- `pat tresillo` is the reference: library cycle 2 beats = 1000 ms, 8 slots of 125 ms, hits x..x..x.
  at slots 0, 3, 6, so grains at 0, 375, 750 and again at 1000, 1375, 1750.
- `grid 1` makes one window per beat, so beat 1 of each window is the window's start: 0, 500, 1000, 1500.
- `mute 1` removes the grains that START on a listed beat of a window. Only 0 and 1000 start there.
  375, 750, 1375 and 1750 are inside a beat, not on its start, and stay.
- Result: the tresillo without its first hit in each cycle, 375, 750, 1375, 1750, all at speed 1.0.
- Draws no random numbers. Places are whole ms.
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, speed_milli (1000 = 1.0, no ss).
"""
import math
import sys

BEAT_MS = 500
TOTAL_MS = 2000
SPEED_MILLI = 1000
PATTERN = "x..x..x."
CYCLE_BEATS = 2
MUTE_BEATS = {1}  # 1-based beat positions in each window; grid 1 has one beat per window


def main():
    cycle_ms = CYCLE_BEATS * BEAT_MS
    slots = len(PATTERN)
    slot_ms = cycle_ms / slots
    hit_slots = [i for i, c in enumerate(PATTERN) if c == "x"]
    places = []
    cycle = 0
    while cycle * cycle_ms < TOTAL_MS:
        for s in hit_slots:
            t = cycle * cycle_ms + s * slot_ms
            if t >= TOTAL_MS:
                continue
            p = math.floor(t + 0.5)
            window_start = (p // BEAT_MS) * BEAT_MS
            beat_pos = (p - window_start) // BEAT_MS + 1  # 1-based
            starts_on_listed_beat = p == window_start and (beat_pos in MUTE_BEATS)
            if not starts_on_listed_beat:
                places.append(p)
        cycle += 1
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    for p in sorted(places):
        out.write(f"{p}\t{SPEED_MILLI}\n")


if __name__ == "__main__":
    main()
