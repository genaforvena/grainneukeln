"""cutter `autocut` (no count) golden (oracle): Python `SampleCutter.autocut` without a count. Starts 0, step,
2*step, ... while start + length < len(audio) (ms). Owned by oracle; never regenerated to match a Rust result.

    .venv/bin/python -I tests/reference/make_cutter_autocut_reference.py

Reuses the fixture from make_cutter_cut_reference.py. The `autocut N` form picks random beats and is not golden
here (unseeded in Python; membership only). Writes tests/reference/cutter_autocut_golden.json: for each (step,
length) the start values as Python `repr` (int or float), the exported file names, and the printed stdout with
the destination replaced by `{dest}`. Exact equality.
"""
import contextlib
import io
import json
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, ROOT)

from pydub import AudioSegment  # noqa: E402
from cutter.sample_cut_tool import SampleCutter  # noqa: E402
import make_cutter_cut_reference as base  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "cutter_autocut_golden.json")

CASES = [
    (100, 240),
    (250, 240.0),
    (300, 500),
    (1000, 240),       # one start only: 0 + 240 < 1000, 1000 + 240 is not
    (240, 1000),       # no start: 0 + 1000 < 1000 is false
    (333.5, 240),      # float step: starts 0, 333.5, 667.0
    (400, 100.5),
]


def run_case(step, length, scratch, fixture_path):
    src = os.path.join(scratch, "fixture.wav")
    with open(fixture_path, "rb") as f, open(src, "wb") as g:
        g.write(f.read())
    dest = os.path.join(scratch, "out")
    os.makedirs(dest, exist_ok=True)
    for f in os.listdir(dest):
        os.remove(os.path.join(dest, f))
    cutter = SampleCutter.__new__(SampleCutter)
    cutter.audio_file_path = src
    cutter.audio = AudioSegment.from_wav(src)
    cutter.destination_path = dest
    cutter.step = step
    cutter.sample_length = length
    starts = []
    real = cutter._cut_track

    def record(start_cut, length_arg, adjust_cut_position=False):
        starts.append(repr(start_cut))
        return real(start_cut, length_arg, adjust_cut_position)

    cutter._cut_track = record
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        cutter.autocut("autocut")
    stdout = buf.getvalue().replace(dest, "{dest}")
    files = sorted(os.listdir(dest))
    return {"input": {"step": step, "length": length, "audio_ms": len(cutter.audio)},
            "output": {"starts": starts, "files": files, "stdout": stdout}}


def main():
    if not os.path.exists(base.FIXTURE):
        base.write_fixture(base.FIXTURE)
    scratch = tempfile.mkdtemp(prefix="autocut_")
    cases = [run_case(s, l, scratch, base.FIXTURE) for s, l in CASES]
    golden = {"fixture": "tests/reference/cut_fixture_stereo_22050.wav", "cases": cases}
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=1, ensure_ascii=True)
        f.write("\n")
    for c in cases:
        print(c["input"], c["output"]["starts"], len(c["output"]["files"]))
    print("wrote", OUT)


if __name__ == "__main__":
    main()
