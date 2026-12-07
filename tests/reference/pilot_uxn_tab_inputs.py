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
# Rust side is observed, not hard-coded: the Rust unit test app::uxn_panel_tests::uxn_tab_order_matches_the_python_panel_dom
# drives `uxn_key` Tab from cursor 2 and asserts cursor 3, 0, 1, 4, 2. If that test does not pass, the Rust
# cycle is UNKNOWN and the check is RED. Cursor -> control: 0 ROM, 1 ticks, 2 Drive, 3 Closed-loop, 4 Preview.
RUST_TEST = "uxn_tab_order_matches_the_python_panel_dom"
RUST_CURSOR_TO_CONTROL = {0: "uxn_rom_path", 1: "uxn_ticks", 2: "opt_uxn_enabled", 3: "opt_uxn_feedback", 4: "uxn_preview"}
RUST_ASSERTED_CURSORS = [3, 0, 1, 4, 2]


def rust_cycle_observed():
    """Run the Rust Tab-order test; return the cycle it asserts (as control ids) or None if it fails."""
    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", "/mnt/mishe-scratch/grainneukeln")
    import subprocess
    try:
        r = subprocess.run(["cargo", "test", "-j2", "-p", "gk-tui", "--lib", RUST_TEST],
                           cwd=ROOT, env=env, capture_output=True, text=True, timeout=900)
    except Exception as e:
        print(f"UNKNOWN cargo: {e}")
        sys.exit(1)
    if r.returncode != 0 or f"{RUST_TEST} ... ok" not in r.stdout:
        return None
    # The test starts at cursor 2 (Drive); the asserted sequence is the cycle from there.
    return [RUST_CURSOR_TO_CONTROL[c] for c in [2] + RUST_ASSERTED_CURSORS[:-1]]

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
        rust_seq = rust_cycle_observed()
        cycle_ok = rust_seq is not None and _same_cycle(py_seq, rust_seq)
        ok = ok and cycle_ok
        lines.append(f"python tab cycle: {py_seq}")
        lines.append(f"rust cycle (cargo test {RUST_TEST}): {rust_seq if rust_seq else 'test not passing'}")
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
