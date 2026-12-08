"""rot render golden (oracle): Python `amc m q ... cyc N rot K ...` with no `pat`, on fixture F1.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_rot_render_reference.py

Reuses build_golden() from make_pattern_render_reference.py (the real Python path). Writes
tests/reference/rot_render_golden.json. Tolerance: exact (see compare_pattern_render.py).
Never regenerate to match a Rust render.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import make_pattern_render_reference as pr  # noqa: E402

LINE = "amc m q ek 3 en 8 cyc 4 rot 3 seed 24204"


def main():
    golden = pr.build_golden(LINE)
    golden["generator"] = "tests/reference/make_rot_render_reference.py"
    golden["command"] = ".venv/bin/python -I tests/reference/make_rot_render_reference.py"
    pr.write(golden, os.path.join(HERE, "rot_render_golden.json"))


if __name__ == "__main__":
    main()
