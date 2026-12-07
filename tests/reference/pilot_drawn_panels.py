"""Pilot dump of what the Python Params and Run panels draw at launch, read back from Textual.

Oracle check for parity-matrix rows 47 (Params panel) and 52 (Run panel): the drawn text the
Rust side must match, not the widget state. Prints JSON: each Params input's label and value
(Textual's `Label.render()`, `Input.value`, `Input.placeholder`), and the Run panel's button
label, its series label and the series placeholder. Same default state as the Rust
`App::new()`: `SessionState(cutter=object())`.

    .venv/bin/python -I tests/reference/pilot_drawn_panels.py

Run from the repo root (-I drops the repo root from sys.path, so the script inserts it).
Exit 0 with the JSON on stdout; exit 1 UNKNOWN when Textual or the panels cannot be imported or driven.
"""

import asyncio
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))

try:
    sys.path.insert(0, ROOT)
    from textual.app import App, ComposeResult
    from textual.widgets import Button, Input, Label
    from tui.state import SessionState
    from tui.widgets.params_panel import ParamsPanel
    from tui.widgets.run_panel import RunPanel
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)


class _Host(App):
    def __init__(self, state):
        super().__init__()
        self._state = state

    def compose(self) -> ComposeResult:
        yield ParamsPanel(self._state)
        yield RunPanel(self._state, lambda *a, **k: None)


async def probe():
    state = SessionState(cutter=object())
    app = _Host(state)
    async with app.run_test():
        params = []
        for inp in app.query_one(ParamsPanel).query(Input):
            params.append({"id": inp.id, "value": inp.value, "placeholder": inp.placeholder})
        labels = [str(lab.render()) for lab in app.query_one(ParamsPanel).query(Label)]
        run = app.query_one(RunPanel)
        button = str(run.query_one("#run_btn", Button).label)
        series_label = str(run.query_one("#series_label", Label).render())
        series = run.query_one("#series_spec", Input)
        out = {
            "params_labels": labels,
            "params_inputs": params,
            "run_button": button,
            "run_series_label": series_label,
            "run_series": {"value": series.value, "placeholder": series.placeholder},
        }
    print(json.dumps(out, indent=1, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(asyncio.run(probe()))
    except Exception as e:
        print(f"UNKNOWN pilot: {e!r}")
        sys.exit(1)
