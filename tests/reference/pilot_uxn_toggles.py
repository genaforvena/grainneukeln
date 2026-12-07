"""Pilot run of the Python Uxn panel's two toggles, driven by key presses.

Oracle-owned check for parity-matrix row 52 (Uxn panel), toggle part. The panel has two
checkboxes: "Drive from ROM" (`opt_uxn_enabled` -> state.uxn_enabled) and "Closed-loop"
(`opt_uxn_feedback` -> state.uxn_feedback). This probe focuses each one, presses Space, and
reads the state back. Each must start off, turn on with one Space, and turn off with a second
Space, and the other toggle must not move. Exact equality, no tolerance.

    .venv/bin/python -I tests/reference/pilot_uxn_toggles.py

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
    from tui.widgets.uxn_panel import UxnPanel
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)

OPTIONS = (
    ("opt_uxn_enabled", "uxn_enabled"),
    ("opt_uxn_feedback", "uxn_feedback"),
)


class _Host(App):
    def __init__(self, state):
        super().__init__()
        self._state = state

    def compose(self) -> ComposeResult:
        yield UxnPanel(self._state)


def _snapshot(state):
    return {attr: getattr(state, attr) for _, attr in OPTIONS}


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
            other_before = {a: getattr(state, a) for _, a in OPTIONS if a != attr}
            await pilot.press("space")
            await pilot.pause()
            after_one = getattr(state, attr)
            await pilot.press("space")
            await pilot.pause()
            after_two = getattr(state, attr)
            other_after = {a: getattr(state, a) for a in other_before}
            good = (start is False) and (after_one is True) and (after_two is False) \
                and other_after == other_before
            ok = ok and good
            lines.append(f"{cid}: start={start} space={after_one} space={after_two} "
                         f"others_unchanged={other_after == other_before} {'ok' if good else 'DIFF'}")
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
