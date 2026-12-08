"""Golden for whole-track speed `s` with `m q` (oracle, parity row "Pattern grammar in amc" / `amc m q ... s <x>`).

Two cases on fixture F1 (tests/reference/m1/m1_F1_canonical.wav, 22050 Hz mono), the same base as mq_seed0_golden:
  S13: `amc m q seed 0 s 1.3`   (whole-track speed 1.3, the value the TUI and the grinds use)
  S05: `amc m q seed 0 s 0.5`   (slower, doubles the length)
Python applies `s` to the finished mix (AutoMixerRunner.run) and levels it with normalize_loudness, as in make_mq_reference.
Tolerance: TOLERANCES.md, "`amc m q seed 0 s <x>` on F1". Golden: tests/reference/mq_speed_golden.json.

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_speed_reference.py   (repo root)
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_speed_reference.py --compare <release-cli>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_speed_golden.json")
mq.CASES = {
    "S13": ("tests/reference/m1/m1_F1_canonical.wav", "amc m q seed 0 s 1.3"),
    "S05": ("tests/reference/m1/m1_F1_canonical.wav", "amc m q seed 0 s 0.5"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(mq.compare(os.path.abspath(sys.argv[2])))
    mq.generate()
