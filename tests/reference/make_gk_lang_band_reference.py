"""Golden band settings for gk-lang `band` (docs/language.md, band row).

Independent of gk-lang: the rule written out here. `band LOW HIGH` sets the one band-pass of the
render to (LOW, HIGH) in Hz; a later band replaces it (last wins, it does not multiply); `band raw`
turns it off. A malformed band (not two positive finite numbers with low < high, or one word that
is not raw) is dropped and the earlier band stays. A `mix "SCRIPT"` shares the whole-mix settings,
so a band inside it is the band of the outer render. Band changes no edit-list position, so this
setting is the whole checkable rule.

Run with `python3 -I`; the TSV goes to stdout. Columns: script, band (low_ms high, or `none`).
"""
import sys

SCRIPTS = [
    ("grid 2", "none"),
    ("grid 2 | band 300 4000", "300 4000"),
    ("band 300 4000 | band raw", "none"),
    ("band 300 4000 | band 3000 200", "300 4000"),
    ("band 300 4000 | band 0 3000", "300 4000"),
    ("band 300 4000 | band 3000", "300 4000"),
    ("band 500 4000 | band 100 2000", "100 2000"),
    ("band 300 4000 | band 4000 300", "300 4000"),
    ('mix "band 300 4000"', "300 4000"),
    ('band 300 4000 | mix "band raw"', "none"),
    ("band 1e3 4e3", "1000 4000"),
    ("band -300 4000", "none"),
    ("band inf 4000", "none"),
    ("band 300", "none"),
]


def main():
    out = sys.stdout
    out.write("# script\tband\n")
    for script, band in SCRIPTS:
        out.write(f"{script}\t{band}\n")


if __name__ == "__main__":
    main()
