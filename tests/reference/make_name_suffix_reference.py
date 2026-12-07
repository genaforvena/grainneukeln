"""Oracle golden for the series label in the output file name (tui/engine.py run, name_suffix).

Writes tests/reference/name_suffix_golden.tsv: one line per case, `<label as hex UTF-8>\t<safe as hex UTF-8>`.
The sanitiser expression is copied from tui/engine.py (the line marked below); the generator refuses to
run if that expression no longer appears verbatim in the Python source, so drift stops generation.
Regenerate with:

    .venv/bin/python -I tests/reference/make_name_suffix_reference.py

Tolerance: exact string equality. Cases are fixed before any Rust comparison; do not edit a case to
match a failing Rust result.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
ENGINE = os.path.join(ROOT, "tui", "engine.py")
EXPR = 'safe = "".join(c if c.isalnum() or c in "-_." else "_" for c in name_suffix)[:80]'


def python_safe(name_suffix):
    # Same expression as tui/engine.py run(), line 229.
    safe = "".join(c if c.isalnum() or c in "-_." else "_" for c in name_suffix)[:80]
    return safe


CASES = [
    "l1/2",
    "w2 s0.9",
    "",
    "a" * 100,
    "a" * 80,
    "a" * 81,
    "amc l 120 w 4 s 0.9",
    "C:\\temp\\x",
    "../../etc",
    "-_.",
    "tab\there",
    "new\nline",
    "\u00e9\u00fc\u00df",          # accented letters, alnum in both
    "\u65e5\u672c",                 # CJK, alnum in both
    "a\u0301b",                     # combining acute: not alnum, becomes _
    "\U0001F600x",                  # emoji: not alnum, becomes _
    "\u00bd",                       # vulgar fraction half: not alnum (No category)
    "x" * 78 + "\U0001F600" + "yz",  # emoji lands on the 80-char cut boundary
    "   ",
    "l1/2 w2\\s0.9:x*y?",
]


def main():
    with open(ENGINE, encoding="utf-8") as fh:
        if EXPR not in fh.read():
            sys.exit("tui/engine.py no longer contains the sanitiser expression; update the generator and the golden")
    lines = [
        "# generator: tests/reference/make_name_suffix_reference.py",
        "# command: .venv/bin/python -I tests/reference/make_name_suffix_reference.py",
        "# label_hex \\t safe_hex; exact byte equality of the sanitised suffix (tui/engine.py run, name_suffix)",
    ]
    for label in CASES:
        lines.append(f"{label.encode('utf-8').hex()}\t{python_safe(label).encode('utf-8').hex()}")
    out_path = os.path.join(HERE, "name_suffix_golden.tsv")
    with open(out_path, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    print(f"wrote {len(CASES)} cases to {out_path}")


if __name__ == "__main__":
    main()
