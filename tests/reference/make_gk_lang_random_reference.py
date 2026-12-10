"""Golden edit lists for gk-lang `pick random` and `backwards P` (docs/language.md, Determinism).

Independent of gk-lang: splitmix64 written out here from its published constants. Script:
`seed 7 | grid 2 | pick random | backwards P`, beat 500 ms, source 8000 ms, so 8 grains at
0, 1000, ..., 7000 ms. Draws: one splitmix64 value per grain for `pick random` (src = value mod
total_ms), then one per grain for `backwards` (u = (value >> 11) / 2^53, reversed = u < P), in list order.
Run with `python3 -I`; the TSV goes to stdout.
Columns: p, index, place_ms, src_ms, reversed (1 or 0).
"""
import sys

MASK = (1 << 64) - 1
SEED = 7
BEAT_MS = 500
TOTAL_MS = 8000
GRAINS = 8
WINDOW = 2 * BEAT_MS  # grid 2
PROBS = ["0.5", "1"]


def splitmix64(state):
    """Return (next_state, output) for the splitmix64 generator."""
    state = (state + 0x9E3779B97F4A7C15) & MASK
    z = state
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
    return state, z ^ (z >> 31)


def golden_rows(p):
    state = SEED
    src = []
    for _ in range(GRAINS):
        state, out = splitmix64(state)
        src.append(out % TOTAL_MS)
    reversed_flags = []
    for _ in range(GRAINS):
        state, out = splitmix64(state)
        u = (out >> 11) / float(1 << 53)
        reversed_flags.append(1 if u < float(p) else 0)
    return [
        (p, i, i * WINDOW, src[i], reversed_flags[i]) for i in range(GRAINS)
    ]


def main():
    out = sys.stdout
    out.write("# p\tindex\tplace_ms\tsrc_ms\treversed\n")
    for p in PROBS:
        for row in golden_rows(p):
            out.write("\t".join(str(x) for x in row) + "\n")


if __name__ == "__main__":
    main()
