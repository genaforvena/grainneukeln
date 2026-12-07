"""cutter `aminf` golden (oracle): Python `cutter/sample_cut_tool.py` `SampleCutter.flip_self_feed`.

Owned by oracle. `flip_self_feed` only toggles `_self_feed` and prints it, so the method is called on a
stand-in object with the single attribute it reads, starting from the Python default (False). Run with
the scratch venv interpreter under `-I`, from the repository root:

    /mnt/mishe-scratch/oracle-q/venv/bin/python -I tests/reference/make_cutter_aminf_reference.py

It writes tests/reference/cutter_aminf_golden.txt: the stdout of three consecutive `aminf` commands
(True, False, True). Tolerance: exact bytes. Never regenerate to match a Rust result.
"""
import contextlib
import io
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "tests", "reference", "cutter_aminf_golden.txt")

sys.path.insert(0, ROOT)
from cutter.sample_cut_tool import SampleCutter  # noqa: E402

stub = types.SimpleNamespace(_self_feed=False)
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    for _ in range(3):
        SampleCutter.flip_self_feed(stub, "aminf")
text = buf.getvalue()
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(text)} chars)")
print(text, end="")
