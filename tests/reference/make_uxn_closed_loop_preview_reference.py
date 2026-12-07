"""Golden for the TUI Uxn closed-loop preview (row 39, TUI half).

Feedback bytes are taken from uxn_feedback_golden.json (Python-measured on the varied clip), then each
tick line is ticked through the real ROM with automixer.uxn_stream.uxn_tick. The Rust TUI preview must
produce these exact lines when loaded with the same source. Regenerate:
    PYTHONPATH=. .venv/bin/python -I tests/reference/make_uxn_closed_loop_preview_reference.py
"""
import json
import os
import sys

sys.path.insert(0, os.getcwd())
from automixer.uxn_stream import uxn_tick  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
TICKS = 8
fb_golden = json.load(open(os.path.join(HERE, "uxn_feedback_golden.json")))["clips"]["varied"]
feedback = fb_golden["feedback"][:TICKS]
lines = [uxn_tick(t, feedback=feedback[t]) for t in range(TICKS)]
out = {
    "source": "tests/reference/uxn_feedback_varied_22050.wav",
    "rom": "uxn_ctrl/paramgen.rom (DEFAULT_ROM)",
    "ticks": TICKS,
    "feedback": feedback,
    "lines": lines,
}
with open(os.path.join(HERE, "uxn_closed_loop_preview_golden.json"), "w") as f:
    json.dump(out, f, indent=2)
    f.write("\n")
print("wrote", len(lines), "lines")
