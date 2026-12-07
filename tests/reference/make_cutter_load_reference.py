"""cutter `load` golden (oracle): Python `cutter/sample_cut_tool.py` `SampleCutter._load_audio`, as seen
through the `info` command after a load.

Owned by oracle. Run with the scratch venv interpreter (pydub, numpy, librosa), under `-I`, from the
repository root, so the Python side is exactly what the audio stack produces:

    /mnt/mishe-scratch/oracle-q/venv/bin/python -I tests/reference/make_cutter_load_reference.py

It constructs `SampleCutter` on tests/reference/float32_mono_44100.wav (the constructor calls
`_load_audio`, as `load` does), then captures the stdout of `show_info` (the `info` command). The
captured lines are written to tests/reference/cutter_load_info_golden.txt. Tolerance: exact bytes.
Never regenerate to match a Rust result.
"""
import contextlib
import io
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "tests", "reference", "cutter_load_info_golden.txt")
FIXTURE = "tests/reference/float32_mono_44100.wav"

# -I drops the script directory from sys.path, so the repository root is added explicitly.
sys.path.insert(0, ROOT)
os.chdir(ROOT)

from cutter.sample_cut_tool import SampleCutter  # noqa: E402

with contextlib.redirect_stdout(io.StringIO()):
    cutter = SampleCutter(FIXTURE, "/tmp/oracle-load-dest-unused")
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    cutter.show_info("info")
text = buf.getvalue()
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(text)} chars)")
print(text, end="")
