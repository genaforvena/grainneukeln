"""cutter beat-grid golden (oracle): Python `cutter/sample_cut_tool.py` `SampleCutter` beat chain
(`_detect_beats` -> `calculate_step` -> `beat_interval` -> `sample_length`), on a fixed clip.

Owned by oracle. Run with the repository venv interpreter, under `-I`, from the repository root:

    .venv/bin/python -I tests/reference/make_cutter_beats_reference.py

Fixture: tests/reference/seam2_click_120bpm_22050.wav (a 120 BPM click track, mono 22050 Hz).
Output: tests/reference/cutter_beats_golden.json. Tolerance: exact integers (milliseconds and
sample counts), exact list equality for beats. Never regenerate to match a Rust result.
"""
import contextlib
import io
import json
import os
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FIXTURE = "tests/reference/seam2_click_120bpm_22050.wav"
OUT = os.path.join(ROOT, "tests", "reference", "cutter_beats_golden.json")

sys.path.insert(0, ROOT)
os.chdir(ROOT)

from cutter.sample_cut_tool import SampleCutter  # noqa: E402

with tempfile.TemporaryDirectory() as dest:
    with contextlib.redirect_stdout(io.StringIO()):
        cutter = SampleCutter(FIXTURE, dest)

record = {
    "fixture": FIXTURE,
    "tolerance": "exact integers; beats compared as exact lists",
    "beats_ms": [int(b) for b in cutter.beats],
    "step": int(cutter.step),
    "beat": int(cutter.beat),
    "sample_length": int(cutter.sample_length),
    "generator": "tests/reference/make_cutter_beats_reference.py",
}
with open(OUT, "w", encoding="utf-8") as fh:
    json.dump(record, fh, indent=2)
    fh.write("\n")
print(f"wrote {OUT}: {len(record['beats_ms'])} beats, step {record['step']}, beat {record['beat']}")
