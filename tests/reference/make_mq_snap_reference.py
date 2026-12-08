"""Golden for `amc m q pat bembe snap seed 0` on the seam2 click fixture (oracle, ethnic-grind gap for m q snap).

Reuses the m q generator (make_mq_reference.py) for the export format and the compare routine; only the case
list and the golden path differ. Tolerance is the same as the m q golden: exact shape, every sample within 4 LSB
(TOLERANCES.md, "`amc m q pat bembe snap seed 0` on seam2 click").

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_snap_reference.py
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_snap_reference.py --compare <rust-cli>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_snap_golden.json")
mq.CASES = {
    "SNAP": ("tests/reference/seam2_click_120bpm_22050.wav", "amc m q pat bembe snap seed 0"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(mq.compare(os.path.abspath(sys.argv[2])))
    mq.generate()
