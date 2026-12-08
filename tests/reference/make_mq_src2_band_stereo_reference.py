"""Golden for `amc m q pat bembe src2 <sine> c 0,600;2:600,11000 ss 0.9 seed 0` on a STEREO primary (oracle, porter ask #638).

Primary: the committed 1 s stereo fixture `cut_fixture_stereo_22050.wav` (22050 Hz, 2 channels). Second source: the
committed mono 440 Hz sine `src2/src2_sine440_22050.wav`, same rate. The real graft clips (graft-tabla-x-djembe) are not
committed (no licence-clean copy in the repo), so this golden covers the stereo `m q` `2:` band path with ss on
committed material only. Band shape and ss value: the ethnic-grind graft recipes use `2:` with `ss 0.9`.
Tolerance: TOLERANCES.md, "`amc m q ... src2 ... c 0,600;2:600,11000 ss 0.9` on a stereo primary".

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_src2_band_stereo_reference.py   (repo root)
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_src2_band_stereo_reference.py --compare <release-cli>
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_mq_reference as mq  # noqa: E402

mq.GOLDEN = os.path.join(mq.ROOT, "tests", "reference", "mq_src2_band_stereo_golden.json")
mq.CASES = {
    "SRC2_ST": ("tests/reference/cut_fixture_stereo_22050.wav",
                "amc m q pat bembe src2 tests/reference/src2/src2_sine440_22050.wav c 0,600;2:600,11000 ss 0.9 seed 0"),
    # Stereo second source (same channels and rate as the primary): the case the Rust CLI can accept today.
    "SRC2_STST": ("tests/reference/cut_fixture_stereo_22050.wav",
                  "amc m q pat bembe src2 tests/reference/cut_fixture_spikes_stereo_22050.wav c 0,600;2:600,11000 ss 0.9 seed 0"),
}

if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        # The release CLI runs in a temp dir, so the src2 path must be absolute there. The committed golden keeps the
        # repo-relative path (Python generates from the repo root); only the compare copy is made absolute.
        import json
        import tempfile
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
