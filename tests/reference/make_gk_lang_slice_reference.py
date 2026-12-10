"""Golden edit list for gk-lang `slice` (docs/language.md, slice row).

Independent of gk-lang: the rule written out here. Script `slice /2 env 12% | grid 2`, beat 500 ms,
source 8000 ms: one grain per 2-beat window at 0, 1000, ..., 7000 ms. Each grain is one half beat
long (250 ms) with a 12 % edge taper; a slice set before the grid reaches every grain. Identity
source: no pick, so the source time is the slot time (not written here). Run with `python3 -I`; the
TSV goes to stdout. Columns: place_ms, len_ms, env_pct.
"""
import sys

BEAT_MS = 500
TOTAL_MS = 8000
WINDOW = 2 * BEAT_MS  # grid 2
LEN_MS = BEAT_MS // 2  # slice /2
ENV_PCT = 12  # env 12%


def main():
    out = sys.stdout
    out.write("# place_ms\tlen_ms\tenv_pct\n")
    for i in range(TOTAL_MS // WINDOW):
        out.write(f"{i * WINDOW}\t{LEN_MS}\t{ENV_PCT}\n")


if __name__ == "__main__":
    main()
