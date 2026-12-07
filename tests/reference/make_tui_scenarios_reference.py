"""TUI scripted-key structural golden (oracle): Python Textual app (tui/app.py GrainTUI) driven headless.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_tui_scenarios_reference.py

Each scenario starts a fresh GrainTUI under App.run_test(size=(120, 40)), presses a key sequence with the
pilot, and records STRUCTURE only: the screen stack class names, the focused widget id, and the ids of
visible widgets with their display state. Screen text is not recorded: Textual and ratatui do not render
the same bytes, so text parity is judged on the structure, not the pixels.
Tolerance: exact equality of every field. Never regenerate to match a Rust result.
"""
import asyncio
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
from tui.app import GrainTUI  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "tui_scenarios_golden.json")
SIZE = (120, 40)

SCENARIOS = [
    ("start", []),
    ("focus_amc", ["ctrl+e"]),
    ("focus_source", ["ctrl+l"]),
    ("focus_panel_1", ["ctrl+1"]),
    ("focus_panel_2", ["ctrl+2"]),
    ("focus_panel_6_uxn", ["ctrl+6"]),
    ("focus_panel_o", ["ctrl+o"]),
    ("help_open", ["f1"]),
    ("help_open_then_escape", ["f1", "escape"]),
    ("help_open_then_q_closes_modal", ["f1", "q"]),
    ("info_open", ["i"]),
    ("amc_then_help", ["ctrl+e", "f1"]),
    ("tab_once", ["tab"]),
    ("tab_twice", ["tab", "tab"]),
    ("tab_from_panel_1", ["ctrl+1", "tab"]),
]


def snapshot(app):
    screens = [s.__class__.__name__ for s in app.screen_stack]
    focused = app.focused.id if app.focused is not None else None
    widgets = []
    for w in app.screen.query("*"):
        if w.id is None:
            continue
        widgets.append([w.id, w.__class__.__name__, bool(w.display)])
    widgets.sort()
    return {"screen_stack": screens, "focused": focused, "widgets": widgets}


async def run_one(keys):
    app = GrainTUI()
    async with app.run_test(size=SIZE) as pilot:
        await pilot.pause()
        for k in keys:
            await pilot.press(k)
            await pilot.pause()
        snap = snapshot(app)
        app.exit()
    return snap


def main():
    results = {}
    for name, keys in SCENARIOS:
        results[name] = {"keys": keys, **asyncio.run(run_one(keys))}
        print(f"{name}: stack={results[name]['screen_stack']} focused={results[name]['focused']} "
              f"widgets={len(results[name]['widgets'])}")
    golden = {
        "generator": "tests/reference/make_tui_scenarios_reference.py",
        "command": ".venv/bin/python -I tests/reference/make_tui_scenarios_reference.py",
        "size": list(SIZE),
        "scenario_count": len(SCENARIOS),
        "scenarios": results,
    }
    with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(golden, fh, indent=1)
        fh.write("\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
