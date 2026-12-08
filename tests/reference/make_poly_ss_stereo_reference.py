"""Golden for `amc m poly c 0,600;2500,11000 ss 0.9 seed 0` on a STEREO clip (oracle, porter ask #639).

Reuses the m q generator (make_mq_reference.py) for the export format and the compare routine. Input: the committed
1 s stereo fixture `cut_fixture_stereo_22050.wav`. Band shape and ss value are the ones in the gong probe
(porter-gong-probe/cl3c, tick 1: `ss 0.9 m poly`, bands 0,600;2500,11000). Tolerance: TOLERANCES.md,
"`amc m poly ... ss 0.9` on a stereo clip".

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_poly_ss_stereo_reference.py
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_poly_ss_stereo_reference.py --compare <rust-cli>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_poly_ss_stereo_golden.json")
mq.CASES = {
    "POLY_SS_ST": ("tests/reference/cut_fixture_stereo_22050.wav",
                   "amc m poly c 0,600;2500,11000 ss 0.9 seed 0"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(mq.compare(os.path.abspath(sys.argv[2])))
    mq.generate()
