"""Oracle golden for the series combination label (automixer/series.py describe_combination).

Writes tests/reference/series_label_golden.tsv: one line per case, `<tokens joined by space>\t<label>`.
Tokens are split on single spaces, exactly as the Rust test splits them. Regenerate with:

    .venv/bin/python -I tests/reference/make_series_label_reference.py

Tolerance: exact string equality. Cases are fixed before any Rust comparison; do not edit a case to
match a failing Rust result.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, ROOT)

from automixer.series import describe_combination, SERIES_PARAMS  # noqa: E402

CASES = [
    "amc l 120 w 4 s 0.9",
    "amc",
    "amc m rw l 250 env 8",
    "l 1/2",
    "amc seed 3 l 250 l *2",
    "amc c raw w 4",
    "amc l w 4",
    "w 1e3 s 0.5",
    "amc l 120 sw 2.0",
    "amc seed",
    "l",
    "amc pat +2;2;3 cyc 4 rot 1",
    "amc lib sim lk 6",
    "amc lib con",
    "amc ek 0.1 en 0.2 fg 3 ss 1.5",
    "amc rv 0.5 env 0.25 seed 42",
    "amc s 0.8 l 100 s 1.0",
    "amc src2 a.wav l 200",
    "amc l",
    "amc w 4 w 8",
    "amc w w w",
    "",
]


def main():
    out_path = os.path.join(HERE, "series_label_golden.tsv")
    lines = [
        "# generator: tests/reference/make_series_label_reference.py",
        "# command: .venv/bin/python -I tests/reference/make_series_label_reference.py",
        "# tokens (space-separated) \\t label; exact string equality",
    ]
    for case in CASES:
        tokens = case.split(" ") if case else []
        lines.append(f"{case}\t{describe_combination(tokens)}")
    with open(out_path, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    print(f"wrote {out_path} ({len(CASES)} cases; SERIES_PARAMS has {len(SERIES_PARAMS)} keys)")


if __name__ == "__main__":
    main()
