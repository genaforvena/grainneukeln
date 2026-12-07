"""Keyboard pilot of the Python RECORD button, compared with the Rust TUI's Enter-on-RECORD contract.

Oracle-owned check for parity-matrix row 64 (Record button in TUI). Runs the real Textual `SourcePanel`
(tui/widgets/source_panel.py) in a headless App with an injected fake recorder (no sound card). The record
button is focused and Enter is pressed through the pilot, the same key the Rust test
`enter_on_the_record_button_starts_a_take_and_reports_its_outcome` presses (crates/gk-tui/src/app.rs).

Three cases, each reduced to the STATE the contract names (not screen text):
  start_then_stop   Enter starts a take (recording true, status "● Recording", button "■ STOP");
                    a second Enter stops it (recording false, recorder stopped).
  start_refused     the recorder cannot start: Enter leaves recording false and the status starts with
                    "Record failed to start" (a press must never be silent).

Exact equality of every field, no tolerance. Exit 0 GREEN, 2 RED (a field differs), 1 UNKNOWN (import or
the pilot could not run). Run from the repo root:

    .venv/bin/python -I tests/reference/pilot_record_button.py
"""

import asyncio
import os
import sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, ROOT)

try:
    from textual.app import App, ComposeResult
    from textual.widgets import Button
    from tui.state import SessionState
    from tui.widgets.source_panel import SourcePanel
    from tui.test_record import FakeRecorder, measurement
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)


class _Host(App):
    def __init__(self, recorder):
        super().__init__()
        self._recorder = recorder

    def compose(self) -> ComposeResult:
        yield SourcePanel(lambda v: None, state=SessionState(output_dir="/tmp/gk-oracle-record-button"),
                          recorder_factory=lambda out_dir, device: self._recorder)


class _BrokenRecorder(FakeRecorder):
    def start(self):
        raise RuntimeError("no capture backend found")


async def _run(recorder, presses):
    app = _Host(recorder)
    states = []
    async with app.run_test() as pilot:
        panel = app.query_one(SourcePanel)
        app.query_one("#record_btn", Button).focus()
        await pilot.pause()
        for _ in range(presses):
            await pilot.press("enter")
            await pilot.pause(0.4)  # the press animation clears, as in tui/test_record.py
            await app.workers.wait_for_complete()
            await pilot.pause()
            states.append({
                "recording": panel.recording,
                "status": panel.status_text or "",
                "button": str(app.query_one("#record_btn", Button).label),
            })
        await pilot.pause()
    return states, recorder


async def main():
    results = {}
    rec = FakeRecorder("/tmp", measurement=measurement())
    states, rec = await _run(rec, 2)
    results["start_then_stop"] = {
        "after_enter": states[0],
        "after_second_enter": states[1],
        "recorder_started": rec.started,
        "recorder_stopped": rec.stopped,
    }
    states, _ = await _run(_BrokenRecorder("/tmp"), 1)
    results["start_refused"] = {"after_enter": states[0]}
    return results


EXPECT = {
    "start_then_stop": {
        "after_enter": {"recording": True, "status_startswith": "● Recording via ", "button": "■ STOP"},
        "after_second_enter": {"recording": False, "button": "● REC"},
        "recorder_started": True,
        "recorder_stopped": True,
    },
    "start_refused": {
        "after_enter": {"recording": False, "status_startswith": "Record failed to start", "button": "● REC"},
    },
}


def _diff(got, want, path=""):
    out = []
    if isinstance(want, dict):
        for k in want:
            if k == "status_startswith":
                status = got.get("status", "") if isinstance(got, dict) else ""
                if not status.startswith(want[k]):
                    out.append((f"{path}.status", status, f"startswith {want[k]!r}"))
                continue
            out += _diff(got.get(k) if isinstance(got, dict) else None, want[k], f"{path}.{k}")
    elif got != want:
        out.append((path, got, want))
    return out


if __name__ == "__main__":
    try:
        got = asyncio.run(main())
    except Exception as e:
        print(f"UNKNOWN pilot could not run: {type(e).__name__}: {e}")
        sys.exit(1)
    diffs = _diff(got, EXPECT)
    for case, state in got.items():
        print(f"{case}: {state}")
    if diffs:
        for path, g, w in diffs:
            print(f"RED {path}: got {g!r}, want {w!r}")
        sys.exit(2)
    print("GREEN record button: Enter starts, stops and names a failed start, equal to the contract")
    sys.exit(0)
