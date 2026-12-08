"""Golden for the stereo `src2` band with `snap` (oracle, parity row 186 Ethnic grind).

The ethnic-grind graft recipes (`scripts/grinds/ethnic_grind.sh`, graft-tabla-x-djembe and graft-doira-x-balafon) run
`amc m q ... src2 <clip> c <band>;2:<band> snap seed N` on a stereo primary. The stereo golden in
`make_mq_src2_band_stereo_reference.py` covers `ss 0.9` only, so this golden adds the `snap` case on the same stereo
primary and the same `2:` band shape. Two cases: a mono sine second source and a stereo second source (committed
fixtures only).

Tolerance: TOLERANCES.md, "`amc m q ... src2 ... c 0,600;2:600,11000 snap seed 0` on a stereo primary". Exact shape,
every sample within 4 LSB, per channel interleaved as the Python export writes it. Do not loosen it.

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_src2_band_stereo_snap_reference.py   (repo root)
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_src2_band_stereo_snap_reference.py --compare <release-cli>
"""
import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_src2_band_stereo_snap_golden.json")
mq.CASES = {
    "SRC2_SNAP_ST": ("tests/reference/cut_fixture_stereo_22050.wav",
                     "amc m q pat bembe src2 tests/reference/src2/src2_sine440_22050.wav c 0,600;2:600,11000 snap seed 0"),
    "SRC2_SNAP_STST": ("tests/reference/cut_fixture_stereo_22050.wav",
                       "amc m q pat bembe src2 tests/reference/cut_fixture_spikes_stereo_22050.wav c 0,600;2:600,11000 snap seed 0"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        # Same absolute-path handling as make_mq_src2_band_stereo_reference.py: the CLI runs in a temp dir.
        golden = json.load(open(mq.GOLDEN))
        ref_dir = os.path.join(mq.ROOT, "tests", "reference", "")
        for case in golden["cases"].values():
            case["amc"] = case["amc"].replace("tests/reference/", ref_dir)
        with tempfile.TemporaryDirectory() as tmp:
            mq.GOLDEN = os.path.join(tmp, "golden.json")
            with open(mq.GOLDEN, "w") as f:
                json.dump(golden, f)
            sys.exit(mq.compare(os.path.abspath(sys.argv[2])))
    mq.generate()
