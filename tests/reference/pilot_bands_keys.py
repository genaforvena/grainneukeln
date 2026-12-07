"""Pilot run of the Python Bands panel's key path: Tab order, typed band edits, Enter and Set.

Oracle-owned check for parity-matrix row 50 (Bands panel, keys and inputs). It drives the real
TracksPanel with key presses and reads the result back. Three checks, exact equality:

1. Tab order from the table is low, high, Set button (the Rust port's Tab order, row 50).
2. Typed low band then Enter on the low input applies the band to the selected track.
3. Typed high band then Tab to the Set button and Enter applies it too.
   A low >= high band is refused with a status line and leaves the track unchanged.
4. With two tracks, Down moves the table selection to the second row and Up moves it back.

    .venv/bin/python -I tests/reference/pilot_bands_keys.py

Exit 0 GREEN, 2 RED (a key path did not do what the contract says), 1 UNKNOWN (import or driver error).
"""

import asyncio
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

try:
    sys.path.insert(0, ROOT)
    from textual.app import App, ComposeResult
    from textual.widgets import DataTable, Input, Label
    from tui.state import TrackSpec
    from tui.widgets.tracks_panel import TracksPanel
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)


class _Host(App):
    def __init__(self, tracks):
        super().__init__()
        self._tracks = tracks

    def compose(self) -> ComposeResult:
        yield TracksPanel(self._tracks)


async def _type_over(pilot, app, widget_id, text):
    """Focus an input, clear it with Backspace, and type the new value key by key."""
    app.set_focus(app.query_one(f"#{widget_id}"))
    await pilot.pause()
    for _ in range(12):
        await pilot.press("backspace")
    for ch in text:
        await pilot.press(ch)
    await pilot.pause()


async def probe():
    app = _Host([TrackSpec(0, 15000)])
    lines = []
    ok = True
    async with app.run_test() as pilot:
        panel = app.query_one(TracksPanel)
        table = panel.query_one(DataTable)

        # 1. Tab order from the table.
        table.focus()
        await pilot.pause()
        order = []
        for _ in range(3):
            await pilot.press("tab")
            await pilot.pause()
            order.append(app.focused.id if app.focused is not None else None)
        want_order = ["track_low", "track_high", "track_set"]
        good = order == want_order
        ok = ok and good
        lines.append(f"tab order: {order} want {want_order} {'ok' if good else 'DIFF'}")

        # 2. Typed low band, Enter on the low input.
        await _type_over(pilot, app, "track_low", "300")
        await pilot.press("enter")
        await pilot.pause()
        got = (panel.tracks[0].low, panel.tracks[0].high)
        good = got == (300, 15000)
        ok = ok and good
        lines.append(f"low 300 + Enter: track=({got[0]}, {got[1]}) want (300, 15000) {'ok' if good else 'DIFF'}")

        # 3a. Typed high band, Tab to Set, Enter on Set.
        await _type_over(pilot, app, "track_high", "9000")
        app.set_focus(app.query_one("#track_high", Input))
        await pilot.press("tab")
        await pilot.pause()
        focus_before_set = app.focused.id if app.focused is not None else None
        await pilot.press("enter")
        await pilot.pause()
        got = (panel.tracks[0].low, panel.tracks[0].high)
        good = focus_before_set == "track_set" and got == (300, 9000)
        ok = ok and good
        lines.append(f"high 9000 + Tab + Enter on Set: focus={focus_before_set} "
                     f"track=({got[0]}, {got[1]}) want focus track_set, (300, 9000) {'ok' if good else 'DIFF'}")

        # 3b. Invalid band (low >= high) is refused.
        await _type_over(pilot, app, "track_low", "9000")
        await pilot.press("enter")
        await pilot.pause()
        got = (panel.tracks[0].low, panel.tracks[0].high)
        status = str(panel.query_one("#track_status", Label).render())
        good = got == (300, 9000) and "Invalid band" in status
        ok = ok and good
        lines.append(f"low 9000 >= high 9000: track=({got[0]}, {got[1]}) want unchanged (300, 9000), "
                     f"status refused={'Invalid band' in status} {'ok' if good else 'DIFF'}")
        # 4. Up and Down move the table selection (a second track is added first).
        panel.add_track()
        await pilot.pause()
        table.focus()
        await pilot.pause()
        table.move_cursor(row=0)
        await pilot.pause()
        await pilot.press("down")
        await pilot.pause()
        after_down = table.cursor_row
        await pilot.press("up")
        await pilot.pause()
        after_up = table.cursor_row
        good = (after_down, after_up) == (1, 0)
        ok = ok and good
        lines.append(f"down then up: cursor rows {after_down}, {after_up} want 1, 0 {'ok' if good else 'DIFF'}")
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
