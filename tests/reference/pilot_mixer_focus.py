"""Pilot run of the Python mixer panel's Tab order, compared with the Rust mixer focus stops.

Oracle-owned check for parity-matrix row 48 (mixer panel on screen). Runs the real Textual `ModePanel`
(tui/widgets/mode_panel.py) in a headless App, presses Tab once per stop, and records which widget has
focus. Then reads crates/gk-tui/src/app.rs `MIXER_FIELDS` and `MIXER_STOPS` as text and builds the Rust
focus sequence. The two sequences must be equal, element for element. Exact equality, no tolerance.

    .venv/bin/python -I tests/reference/pilot_mixer_focus.py

Run from the repo root with the venv (-I drops the repo root from sys.path, so the script inserts it).
Exit 0 GREEN, 2 RED (sequences differ), 1 UNKNOWN (Textual or the Rust source cannot be read).
"""

import asyncio
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
RUST = os.path.join(ROOT, "crates", "gk-tui", "src", "app.rs")

try:
    sys.path.insert(0, ROOT)
    from textual.app import App, ComposeResult
    from tui.state import SessionState
    from tui.widgets.mode_panel import ModePanel
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)


class _Host(App):
    def __init__(self, state):
        super().__init__()
        self._state = state

    def compose(self) -> ComposeResult:
        yield ModePanel(self._state)


def rust_focus_sequence():
    """Focus stops from app.rs: MIXER_FIELDS names and the MIXER_STOPS variant order."""
    with open(RUST, encoding="utf-8") as f:
        src = f.read()
    m = re.search(r"pub const MIXER_FIELDS: \[&str; \d+\] = \[(.*?)\];", src, re.S)
    if not m:
        raise ValueError("MIXER_FIELDS not found")
    fields = re.findall(r'"([a-z_]+)"', m.group(1))
    s = re.search(r"pub const MIXER_STOPS: \[MixerStop; \d+\] = \[(.*?)\];", src, re.S)
    if not s:
        raise ValueError("MIXER_STOPS not found")
    stops = []
    for tok in re.findall(r"MixerStop::(\w+)(?:\((\d+)\))?", s.group(1)):
        name, idx = tok
        if name == "Text":
            stops.append(fields[int(idx)])
        elif name == "Mode":
            stops.append("mode")
        elif name == "LibPolicy":
            stops.append("lib_policy")
        elif name == "Snap":
            stops.append("snap")
        elif name == "Fill":
            stops.append("fill")
        else:
            raise ValueError(f"unknown stop {name}")
    return stops


async def python_focus_sequence(n):
    app = _Host(SessionState())
    seq = []
    async with app.run_test() as pilot:
        await pilot.pause()
        first = app.focused
        seq.append(first.id if first is not None else None)
        for _ in range(n - 1):
            await pilot.press("tab")
            await pilot.pause()
            seq.append(app.focused.id if app.focused is not None else None)
        # One more Tab must wrap to the first stop.
        await pilot.press("tab")
        await pilot.pause()
        wrap = app.focused.id if app.focused is not None else None
    return seq, wrap


async def python_key_probe():
    """Probe, printed only (not gated): the Rust key test's steps on the Python widget."""
    app = _Host(SessionState())
    out = {}
    async with app.run_test() as pilot:
        await pilot.pause()
        panel = app.query_one(ModePanel)
        app.set_focus(panel.query_one("#mode"))
        await pilot.pause()
        out["mode_before_down"] = panel.query_one("#mode").value
        await pilot.press("down")
        await pilot.pause()
        out["mode_after_down"] = panel.query_one("#mode").value
        out["mode_expanded_after_down"] = panel.query_one("#mode").expanded
        await pilot.press("down")
        await pilot.press("enter")
        await pilot.pause()
        out["mode_after_down_down_enter"] = panel.query_one("#mode").value
        for _ in range(12):
            await pilot.press("tab")
        await pilot.pause()
        out["focus_at_12_tabs"] = app.focused.id if app.focused is not None else None
        out["snap_before_space"] = panel.query_one("#snap").value
        await pilot.press("space")
        await pilot.pause()
        out["snap_after_space"] = panel.query_one("#snap").value
        await pilot.press("tab")
        await pilot.pause()
        out["focus_at_13_tabs"] = app.focused.id if app.focused is not None else None
        out["fill_before_enter"] = panel.query_one("#fill").value
        await pilot.press("enter")
        await pilot.pause()
        out["fill_after_enter"] = panel.query_one("#fill").value
    return out


async def python_run_probe():
    """The Rust mixer test's full key sequence, then Run (apply_to_state). Gated: Run's state must equal Rust apply_params."""
    app = _Host(SessionState())
    out = {}
    async with app.run_test() as pilot:
        await pilot.pause()
        panel = app.query_one(ModePanel)
        app.set_focus(panel.query_one("#mode"))
        await pilot.pause()
        keys = ["down", "down", "enter", "down", "down", "down", "enter", "down", "down", "enter"]
        for k in keys:
            await pilot.press(k)
            await pilot.pause()
        out["mode_pick"] = panel.query_one("#mode").value
        await pilot.press("tab")
        await pilot.pause()
        out["focus_after_tab"] = app.focused.id if app.focused is not None else None
        for k in ["down", "down", "enter", "down", "down", "enter", "down", "down", "enter"]:
            await pilot.press(k)
            await pilot.pause()
        out["lib_policy_after_down"] = panel.query_one("#lib_policy").value
        for _ in range(11):
            await pilot.press("tab")
            await pilot.pause()
        out["focus_at_snap"] = app.focused.id if app.focused is not None else None
        await pilot.press("space")
        await pilot.pause()
        await pilot.press("tab")
        await pilot.pause()
        await pilot.press("enter")
        await pilot.pause()
        out["apply_errors"] = panel.apply_to_state()
        out["state"] = {"mode": panel.state.mode, "lib_policy": panel.state.lib_policy,
                        "snap": panel.state.snap, "fill": panel.state.fill}
    return out


def main():
    try:
        probe = asyncio.run(python_key_probe())
        print("key probe (not gated):", probe)
    except Exception as e:
        print(f"key probe failed: {e}")
    try:
        print("run probe (not gated):", asyncio.run(python_run_probe()))
    except Exception as e:
        print(f"run probe failed: {e}")
    try:
        rust = rust_focus_sequence()
    except Exception as e:
        print(f"UNKNOWN rust source: {e}")
        return 1
    try:
        py, wrap = asyncio.run(python_focus_sequence(len(rust)))
    except Exception as e:
        print(f"UNKNOWN pilot run: {e}")
        return 1
    print("python:", py)
    print("rust:  ", rust)
    print(f"python wrap after last stop: {wrap}")
    run = asyncio.run(python_run_probe())
    # Rust apply_params assertions in mixer_selects_and_checkboxes_take_keys_and_run_applies_them
    want = {"mode": "rw", "lib_policy": "contrast", "snap": True, "fill": False}
    ok_run = run.get("state") == want and run.get("apply_errors") == [] and run.get("focus_at_snap") == "snap"
    print("run state:", run)
    if py == rust and wrap == rust[0] and ok_run:
        print(f"GREEN mixer focus order: {len(rust)} stops equal, wraps to first; run state {want}")
        return 0
    diverge = [i for i, (a, b) in enumerate(zip(py, rust)) if a != b]
    print(f"RED mixer focus order differs at stops {diverge or 'length/wrap'}")
    return 2


if __name__ == "__main__":
    sys.exit(main())
