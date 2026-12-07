"""uxn ticks golden (oracle): Python `automixer/uxn_stream.py` tick list and vendored `uxncli` output.

Owned by oracle. Run with the scratch venv interpreter (or system python3; this module is stdlib-only)
under `-I`, from the repository root:

    python3 -I tests/reference/make_uxn_ticks_reference.py

It writes tests/reference/uxn_ticks_golden.json:
  - tick_numbers: the Python `tick_numbers` output for (12, stride=1), (12, stride=461),
    and (12, stride=461, start=5).
  - lines: the param line the vendored uxn_ctrl/bin/uxncli prints for uxn_ctrl/paramgen.rom with the
    Python `uxn_tick` argv, for ticks 0..11 at stride 1 and stride 461 (feedback 0), and for ticks
    0..3 with feedback 7.

Tolerance: exact string equality per line; exact integer equality per tick number. Never regenerate
to match a Rust result. A Rust mismatch means the Rust side is wrong, not this golden.
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "tests", "reference", "uxn_ticks_golden.json")
ROM = os.path.join(ROOT, "uxn_ctrl", "paramgen.rom")

sys.path.insert(0, ROOT)
from automixer.uxn_stream import tick_numbers, uxn_tick  # noqa: E402


def line_case(tick, feedback, stride):
    return {
        "tick": tick,
        "feedback": feedback,
        "stride": stride,
        "line": uxn_tick(tick, feedback=feedback, rom_path=ROM),
    }


lines = []
for stride in (1, 461):
    for tick in tick_numbers(12, stride):
        lines.append(line_case(tick, 0, stride))
for tick in tick_numbers(4, 1):
    lines.append(line_case(tick, 7, 1))

golden = {
    "rom": "uxn_ctrl/paramgen.rom",
    "tolerance": "exact string equality per line; exact integer equality per tick number",
    "tick_numbers": [
        {"ticks": 12, "stride": 1, "start": 0, "values": tick_numbers(12, 1, 0)},
        {"ticks": 12, "stride": 461, "start": 0, "values": tick_numbers(12, 461, 0)},
        {"ticks": 12, "stride": 461, "start": 5, "values": tick_numbers(12, 461, 5)},
    ],
    "lines": lines,
}

text = json.dumps(golden, indent=2, ensure_ascii=False) + "\n"
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(lines)} line cases)")
