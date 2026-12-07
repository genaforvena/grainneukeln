"""acc render goldens (oracle): Python `amc m q ... acc ...` renders on fixture F1.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_acc_render_reference.py

Reuses build_golden() from make_pattern_render_reference.py (the same real Python path: config_automix,
then AutoMixerRunner on the raw mixer output). Writes:
  - tests/reference/pattern_render_acc_golden.json   `amc m q pat clave32 rot 4 acc 0,-6,-3,-9 seed 24204`
  - tests/reference/fill_acc_render_golden.json      `amc m q ek 3 en 8 fill acc -4,0 seed 24204`
Never regenerate to match a Rust render. Tolerance: exact (see compare_pattern_render.py).
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import make_pattern_render_reference as pr  # noqa: E402

CASES = [
    ("amc m q pat clave32 rot 4 acc 0,-6,-3,-9 seed 24204", "pattern_render_acc_golden.json"),
    ("amc m q ek 3 en 8 fill acc -4,0 seed 24204", "fill_acc_render_golden.json"),
]


def main():
    for line, name in CASES:
        golden = pr.build_golden(line)
        golden["generator"] = "tests/reference/make_acc_render_reference.py"
        golden["command"] = ".venv/bin/python -I tests/reference/make_acc_render_reference.py"
        pr.write(golden, os.path.join(HERE, name))


if __name__ == "__main__":
    main()
