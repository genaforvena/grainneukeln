"""Golden edit list for gk-lang `ss` (docs/language.md, ss row).

Independent of gk-lang: the rule written out here. Script `grid 2 | ss 0.9`, beat 500 ms, source
8000 ms: one grain per 2-beat window at 0, 1000, ..., 7000 ms. `ss R` sets every grain's speed to
R in thousandths (0.9 gives 900; 1000 is 1.0, pitch kept) and moves no grain. Run with `python3 -I`;
the TSV goes to stdout. Columns: place_ms, speed_milli.
"""
import sys

BEAT_MS = 500
TOTAL_MS = 8000
WINDOW = 2 * BEAT_MS  # grid 2
SPEED_MILLI = round(0.9 * 1000)  # ss 0.9


def main():
    out = sys.stdout
    out.write("# place_ms\tspeed_milli\n")
    for i in range(TOTAL_MS // WINDOW):
        out.write(f"{i * WINDOW}\t{SPEED_MILLI}\n")


if __name__ == "__main__":
    main()
