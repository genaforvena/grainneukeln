"""Golden edit list for gk-lang `grid N fill` (docs/language.md, grid fill row).

Independent of gk-lang: the rule written out here. One beat = 500 ms. A fill packs each N-beat
window with evenly spaced cuts no longer than `slice`'s length L: the window is at least L
(a longer grain sets the spacing itself), per_window = ceil(window / L), slot = window /
per_window, and grains start every slot from 0 until the source ends. Each grain runs to the next
slot edge (or the source end), and a grain with no time left is dropped. So the last window has no
tail gap and the grains tile the source.

Run with `python3 -I`; the TSV goes to stdout. Columns: place_ms, len_ms, fill_ms.
"""
import math
import sys

BEAT_MS = 500

# (script settings, total_ms): window beats, slice length in ms (already resolved), source length.
CASES = [
    ("slice /3 | grid 1 fill", 1, round(500 / 3), 1100),
    ("slice *2 | grid 1 fill", 1, 1000, 1000),  # a grain longer than the window sets the spacing
    ("slice /2 | grid 2 fill", 2, 250, 2000),
    ("grid 1 fill", 1, 500, 800),  # default one-beat slice, uneven tail
    ("slice 120 | grid 2 fill", 2, 120, 3000),  # three and a bit grains per window
]


def fill(window_beats, length_ms, total_ms):
    window = max(window_beats * BEAT_MS, length_ms)
    per_window = max(math.ceil(window / length_ms - 1e-9), 1)
    slot = window / per_window
    count = math.ceil(total_ms / slot)
    rows = []
    for i in range(count):
        place = round(i * slot)
        end = min(round((i + 1) * slot), total_ms)
        if end > place:
            rows.append((place, end - place, end - place))
    return rows


def main():
    out = sys.stdout
    out.write("# script\ttotal_ms\tplace_ms\tlen_ms\tfill_ms\n")
    for script, beats, length, total in CASES:
        for place, length_ms, fill_ms in fill(beats, length, total):
            out.write(f"{script}\t{total}\t{place}\t{length_ms}\t{fill_ms}\n")


if __name__ == "__main__":
    main()
