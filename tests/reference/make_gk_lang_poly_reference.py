"""Golden edit list for gk-lang `poly A against B` (docs/language.md, poly row).

Independent of gk-lang: the rule written out here. Script `poly 4 against 3`, beat 500 ms, source 1000 ms.
- Each stream divides every beat evenly into its count of hits: 4 at 0, 125, 250, 375; 3 at 0, 166.67, 333.33
  (offsets inside each beat, the cycle is one beat).
- The streams are merged; a time hit by both streams is one grain (the beat itself, 0, 500).
- Places are whole ms, rounded half up. Nothing at or after the total length.
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, speed_milli (1000 = 1.0, no ss).
"""
import math
import sys

BEAT_MS = 500
TOTAL_MS = 1000
SPEED_MILLI = 1000
STREAMS = (4, 3)


def main():
    times = set()
    for count in STREAMS:
        step = BEAT_MS / count
        beat = 0
        while beat * BEAT_MS < TOTAL_MS:
            for j in range(count):
                t = beat * BEAT_MS + j * step
                if t < TOTAL_MS:
                    times.add(math.floor(t + 0.5))
            beat += 1
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    for p in sorted(times):
        out.write(f"{p}\t{SPEED_MILLI}\n")


if __name__ == "__main__":
    main()
