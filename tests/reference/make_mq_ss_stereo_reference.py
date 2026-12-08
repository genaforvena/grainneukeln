"""Golden for `amc m q pat bembe ss 1.15 seed 0` on a STEREO clip (oracle, ethnic-grind gap: m q ss on a stereo source).

Reuses the m q generator (make_mq_reference.py) for the export format and the compare routine. Input: the committed
1 s stereo fixture `cut_fixture_stereo_22050.wav`. Tolerance: TOLERANCES.md, "`m q ... ss 1.15` on a stereo clip".
ss 1.15 is the value the ethnic grind uses most (balafon-bell6, qraqeb-aksak5 family).

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_ss_stereo_reference.py
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_ss_stereo_reference.py --compare <rust-cli>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_ss_stereo_golden.json")
mq.CASES = {
    "SS_ST": ("tests/reference/cut_fixture_stereo_22050.wav", "amc m q pat bembe ss 1.15 seed 0"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(mq.compare(os.path.abspath(sys.argv[2])))
    mq.generate()
