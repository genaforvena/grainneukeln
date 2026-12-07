#!/usr/bin/env python3
"""Golden for the yyCZ full-track mix recipes, OPEN-LOOP preview (parity row 'yyCZ closed loops').

Runs the paramgen-screw.rom sequencer through the vendored uxncli, the same call the Python renders
make (automixer/uxn_stream.uxn_tick), for the 25 ticks of yyCZ_full_closed_loop.sh: tick i is
i * STRIDE with STRIDE=461 (the script's `start=$(( idx * STRIDE ))`), feedback 0. Writes
tests/reference/yycz_full_closed_loop_recipes_golden.json.

Limits, stated in the golden too:
- Feedback 0 only. The script renders closed-loop (`--uxn-feedback`), so its feedback byte is
  measured from the audio of each chunk. That byte is not reproducible from text, so this golden
  pins the open-loop recipe lines the sequencer emits, not the lines a closed-loop render chooses.
- The sequencer is run twice; the two runs must match byte for byte, or the script exits 1 and
  writes nothing (an unstable ROM or uxncli is UNKNOWN, not a golden).
- The script's own claim (in its header) is checked: 25 ticks give 25 distinct lines.

usage: python3 -I tests/reference/make_yycz_full_closed_loop_reference.py
"""
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, ROOT)
from automixer.uxn_stream import tick_numbers, uxn_tick  # noqa: E402

SCRIPT = os.path.join(ROOT, "scripts", "grinds", "yyCZ_full_closed_loop.sh")
ROM = os.path.join(ROOT, "uxn_ctrl", "paramgen-screw.rom")
OUT = os.path.join(HERE, "yycz_full_closed_loop_recipes_golden.json")
TICKS = 25
STRIDE = 461

LINE_RE = re.compile(
    r"^l (\d+) w (\d+) s (\S+) c (\S+) ss (\S+) m (.+)$"
)


def script_constants(text):
    stride = int(re.search(r"^STRIDE=(\d+)$", text, re.M).group(1))
    total = int(re.search(r'TOTAL="\$\{2:-(\d+)\}"', text).group(1))
    return stride, total


def main():
    with open(SCRIPT, encoding="utf-8") as f:
        text = f.read()
    stride, total = script_constants(text)
    assert (stride, total) == (STRIDE, TICKS), f"script says STRIDE={stride} TOTAL={total}"

    ticks = tick_numbers(TICKS, STRIDE, 0)
    first = [uxn_tick(t, feedback=0, rom_path=ROM) for t in ticks]
    second = [uxn_tick(t, feedback=0, rom_path=ROM) for t in ticks]
    if first != second:
        sys.exit("unstable: the two sequencer runs differ; no golden written")
    assert len(set(first)) == TICKS, f"{len(set(first))} distinct lines, the script says {TICKS}"

    recipes = []
    for t, line in zip(ticks, first):
        m = LINE_RE.match(line)
        assert m, f"unparsed sequencer line: {line!r}"
        recipes.append({
            "tick": t,
            "line": line,
            "l_ms": int(m.group(1)),
            "w": int(m.group(2)),
            "s": m.group(3),
            "c": m.group(4),
            "ss": m.group(5),
            "mode": m.group(6),
        })

    golden = {
        "script": "scripts/grinds/yyCZ_full_closed_loop.sh",
        "rom": "uxn_ctrl/paramgen-screw.rom",
        "stride": STRIDE,
        "feedback": 0,
        "limits": "open-loop (feedback 0) only; closed-loop render feedback is audio-measured",
        "count": len(recipes),
        "recipes": recipes,
    }
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print(f"wrote {os.path.relpath(OUT, ROOT)}: {len(recipes)} recipes, stable over two runs")


if __name__ == "__main__":
    main()
