"""Golden for `amc m q pat bembe snap seed 0` on a STEREO clip (oracle, ethnic-grind gap: m q snap on a stereo source).

Reuses the m q generator (make_mq_reference.py) for the export format and the compare routine; only the case
list and the golden path differ. Input: the committed 1 s stereo fixture `cut_fixture_stereo_22050.wav`.
Tolerance: TOLERANCES.md, "`amc m q pat bembe snap seed 0` on a stereo clip (snap stereo)". Exact shape, every
sample within 4 LSB, per channel interleaved as the Python export writes it.

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_snap_stereo_reference.py
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_snap_stereo_reference.py --compare <rust-cli>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_snap_stereo_golden.json")
mq.CASES = {
    "SNAP_ST": ("tests/reference/cut_fixture_stereo_22050.wav", "amc m q pat bembe snap seed 0"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(mq.compare(os.path.abspath(sys.argv[2])))
    mq.generate()
