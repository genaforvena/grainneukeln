"""Golden edit lists for gk-lang `pick onset` (docs/language.md, pick row).

Independent of gk-lang: the rule written out here. Script `grid 2 | pick onset`, beat 500 ms, source
8000 ms: 8 grains at 0, 1000, ..., 7000 ms, identity source (source time = slot time). Each grain
takes the first onset at or after its own source time; a grain with no onset after it keeps its
source time. Onsets are a fixed list, passed straight to the evaluator (no detector involved).
Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, src_ms.
"""
import sys

BEAT_MS = 500
TOTAL_MS = 8000
WINDOW = 2 * BEAT_MS  # grid 2
ONSETS = [250, 1700, 3100, 5000, 7600]


def expected(place):
    later = [o for o in ONSETS if o >= place]
    return min(later) if later else place


def main():
    out = sys.stdout
    out.write("# place_ms\tsrc_ms\n")
    for i in range(TOTAL_MS // WINDOW):
        place = i * WINDOW
        out.write(f"{place}\t{expected(place)}\n")


if __name__ == "__main__":
    main()
