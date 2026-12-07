"""Pilot run of the Python Run panel's four render-option checkboxes, driven by key presses.

Oracle-owned check for parity-matrix row 51 (Run panel). The existing Python test
(`tui/test_run_panel.py::test_render_option_checkboxes_sync_to_state`) sets `Checkbox.value`
directly; this probe focuses each option and presses Space, the way the operator does, and
reads the state back. Each option must start off, turn on with one Space, and turn off with a
second Space. Exact equality, no tolerance.

    .venv/bin/python -I tests/reference/pilot_run_options.py

Run from the repo root with the venv (-I drops the repo root from sys.path, so the script inserts it).
Exit 0 GREEN, 2 RED (a Space did not toggle the option the way the contract says), 1 UNKNOWN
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
    from textual.widgets import Checkbox
    from tui.state import SessionState
    from tui.widgets.run_panel import RunPanel
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)

OPTIONS = (
    ("opt_wav", "wav_export"),
    ("opt_verbose", "verbose"),
    ("opt_self_feed", "self_feed"),
    ("opt_low_memory", "low_memory"),
)


class _Host(App):
    def __init__(self, state):
        super().__init__()
        self._state = state

    def compose(self) -> ComposeResult:
        yield RunPanel(self._state, lambda *a, **k: None)


async def probe():
    state = SessionState(cutter=object(), sample_length_ms=300)
    app = _Host(state)
    lines = []
    ok = True
    async with app.run_test() as pilot:
        for cid, attr in OPTIONS:
            cb = app.query_one(f"#{cid}", Checkbox)
            cb.focus()
            await pilot.pause()
            start = getattr(state, attr)
            await pilot.press("space")
            await pilot.pause()
            after_one = getattr(state, attr)
            await pilot.press("space")
            await pilot.pause()
            after_two = getattr(state, attr)
            good = (start is False) and (after_one is True) and (after_two is False)
            ok = ok and good
            lines.append(f"{cid}: start={start} space={after_one} space={after_two} {'ok' if good else 'DIFF'}")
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
