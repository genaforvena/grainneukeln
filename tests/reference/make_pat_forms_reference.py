"""pat slot-string and additive-meter render goldens (oracle): Python `amc m q pat ...` on fixture F1.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_pat_forms_reference.py

Two cases, both with no rot and no acc, seed 24204:
  slots    `pat x..x..x.`      -> tests/reference/pat_slots_render_golden.json
  additive `pat +2,2,2,3`      -> tests/reference/pat_additive_render_golden.json
Reuses build_golden() from make_pattern_render_reference.py (the real Python path). Tolerance: exact
(see compare_pattern_render.py). Never regenerate to match a Rust render.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import make_pattern_render_reference as pr  # noqa: E402

CASES = [
    ("pat x..x..x. seed 24204", "pat_slots_render_golden.json",
     "tests/reference/make_pat_forms_reference.py"),
    ("pat +2,2,2,3 seed 24204", "pat_additive_render_golden.json",
     "tests/reference/make_pat_forms_reference.py"),
]


def main():
    for tail, name, gen in CASES:
        golden = pr.build_golden(f"amc m q {tail}")
        golden["generator"] = gen
        golden["command"] = ".venv/bin/python -I tests/reference/make_pat_forms_reference.py"
        pr.write(golden, os.path.join(HERE, name))


if __name__ == "__main__":
    main()
