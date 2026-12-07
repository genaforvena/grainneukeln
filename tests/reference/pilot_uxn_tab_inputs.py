"""Pilot run of the Python Uxn panel's Tab order and its two inputs, driven by key presses.

Oracle-owned check for parity-matrix row 52 (Uxn panel), Tab and input part. Rust is `uxn_key` in
crates/gk-tui/src/app.rs: a cursor 0..4 (0 ROM, 1 ticks, 2 Drive from ROM, 3 Closed-loop, 4 Preview), Tab
moves it forward and wraps. Python is the DOM order of tui/widgets/uxn_panel.py: Drive, Closed-loop, ROM,
Ticks, Preview. Two checks, exact equality:

  1. Cycle: the focus cycle the Python panel produces when Tab is pressed five times from its first control.
     The Rust cycle is printed for comparison. The two are compared as cyclic sequences, starting from each
     side's first control; a difference is reported, not hidden.
  2. Inputs: typing in the ROM path edits the path; in the ticks field, Backspace then "12" gives 12, and a
     trailing "x" keeps the last valid value 12 while the field shows "12x" (the Rust test expects the same).

    .venv/bin/python -I tests/reference/pilot_uxn_tab_inputs.py

Exit 0 GREEN (inputs match and the cycle matches), 2 RED (an input or the cycle differs), 1 UNKNOWN
(Textual or the Python widget cannot be imported or driven).
"""

import asyncio
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

try:
    sys.path.insert(0, ROOT)
    from textual.app import App, ComposeResult
    from textual.widgets import Input
    from tui.state import SessionState
    from tui.widgets.uxn_panel import UxnPanel
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)

# Rust cursor order, as crates/gk-tui/src/app.rs uxn_key names it.
RUST_CYCLE = ["uxn_rom_path", "uxn_ticks", "opt_uxn_enabled", "opt_uxn_feedback", "uxn_preview"]
PY_CONTROLS = ["opt_uxn_enabled", "opt_uxn_feedback", "uxn_rom_path", "uxn_ticks", "uxn_preview"]


class _Host(App):
    def __init__(self, state):
        super().__init__()
        self._state = state

    def compose(self) -> ComposeResult:
        yield UxnPanel(self._state)


def _same_cycle(a, b):
    """True when a and b are the same cyclic sequence (rotation allowed)."""
    if len(a) != len(b):
        return False
    return any(a == b[i:] + b[:i] for i in range(len(b)))


async def probe():
    state = SessionState(cutter=object(), sample_length_ms=300)
    app = _Host(state)
    lines = []
    ok = True
    async with app.run_test() as pilot:
        # 1. cycle: start from the first control, then Tab five times and record each focus.
        app.query_one("#opt_uxn_enabled").focus()
        await pilot.pause()
        seen = [app.focused.id if app.focused else None]
        for _ in range(5):
            await pilot.press("tab")
            await pilot.pause()
            seen.append(app.focused.id if app.focused else None)
        py_seq = seen[:5]
        cycle_ok = _same_cycle(py_seq, RUST_CYCLE)
        ok = ok and cycle_ok
        lines.append(f"python tab cycle: {py_seq}")
        lines.append(f"rust cursor cycle: {RUST_CYCLE}")
        lines.append(f"cycle as cyclic sequences: {'same' if cycle_ok else 'DIFF'}")

        # 2. inputs: ROM path typed, then ticks Backspace, 1, 2, x.
        rom = app.query_one("#uxn_rom_path", Input)
        rom.focus()
        await pilot.pause()
        rom.value = ""
        await pilot.pause()
        for ch in "a.rom":
            await pilot.press(ch if ch != "." else "full_stop")
            await pilot.pause()
        rom_ok = state.uxn_rom_path == "a.rom" and rom.value == "a.rom"
        ok = ok and rom_ok
        lines.append(f"rom typed: value={rom.value!r} state={state.uxn_rom_path!r} "
                     f"{'ok' if rom_ok else 'DIFF'}")

        ticks = app.query_one("#uxn_ticks", Input)
        ticks.focus()
        await pilot.pause()
        ticks.value = "8"
        state.uxn_ticks = 8
        await pilot.pause()
        await pilot.press("backspace")
        await pilot.pause()
        after_bs = (ticks.value, state.uxn_ticks)
        await pilot.press("1")
        await pilot.pause()
        await pilot.press("2")
        await pilot.pause()
        after_12 = (ticks.value, state.uxn_ticks)
        await pilot.press("x")
        await pilot.pause()
        after_x = (ticks.value, state.uxn_ticks)
        ticks_ok = after_bs == ("", 8) and after_12 == ("12", 12) and after_x == ("12x", 12)
        ok = ok and ticks_ok
        lines.append(f"ticks: after backspace {after_bs}, after 1,2 {after_12}, after x {after_x} "
                     f"{'ok' if ticks_ok else 'DIFF'}")
    for line in lines:
        print(line)
    return ok


if __name__ == "__main__":
    try:
        green = asyncio.run(probe())
    except Exception as e:
        print(f"UNKNOWN pilot: {e!r}")
        sys.exit(1)
    print("GREEN" if green else "RED")
    sys.exit(0 if green else 2)
