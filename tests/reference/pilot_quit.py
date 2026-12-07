"""Pilot run of the Python quit keys, compared with the Rust quit keys.

Oracle-owned check for parity-matrix row 60 (Quit: `q` or `ctrl+q`). Runs the real GrainTUI in a
headless Textual pilot, presses each quit key, and records whether the app stopped running. The Rust
side is read from crates/gk-tui/src/keys.rs: both `q` and `ctrl+q` must map to `Action::Quit`, and the
Rust unit test `keys::tests::q_and_ctrl_q_both_quit` must be green (run by the caller, not here).
Exact equality, no tolerance.

    .venv/bin/python -I tests/reference/pilot_quit.py

Exit 0 GREEN (Python quits on both keys and Rust maps both keys to Quit), 2 RED (a key does not quit
on one side), 1 UNKNOWN (Textual, the TUI or the Rust source cannot be read).
"""

import asyncio
import os
import re
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
RUST_KEYS = os.path.join(ROOT, "crates", "gk-tui", "src", "keys.rs")

try:
    sys.path.insert(0, ROOT)
    from tui.app import GrainTUI
except Exception as e:  # missing venv or import error: UNKNOWN, not green
    print(f"UNKNOWN import: {e}")
    sys.exit(1)


def rust_quit_keys():
    """Keys that map to Action::Quit in keys.rs, read as text."""
    try:
        with open(RUST_KEYS, encoding="utf-8") as f:
            src = f.read()
    except OSError as e:
        raise ValueError(f"cannot read {RUST_KEYS}: {e}")
    keys = set()
    for m in re.finditer(r'key:\s*"([^"]+)",\s*action:\s*Action::Quit', src):
        keys.add(m.group(1))
    return keys


async def python_quits_on(key):
    tmp = tempfile.mkdtemp(prefix="pilot_quit_")
    app = GrainTUI(output_dir=os.path.join(tmp, "out"),
                   session_path=os.path.join(tmp, "session.json"))
    async with app.run_test(size=(150, 40)) as pilot:
        await pilot.pause()
        # `q` typed into a focused Input is text, not quit (both sides). Take focus off the inputs first,
        # the state where the Rust key table applies.
        app.set_focus(None)
        await pilot.pause()
        await pilot.press(key)
        await pilot.pause()
        return not app.is_running


async def main():
    try:
        rust = rust_quit_keys()
    except ValueError as e:
        print(f"UNKNOWN rust: {e}")
        return 1
    py = {}
    for key in ("q", "ctrl+q"):
        py[key] = await python_quits_on(key)
    print(f"python quits: {py}")
    print(f"rust Action::Quit keys: {sorted(rust)}")
    if not all(py.values()):
        print("RED: a quit key does not stop the Python app")
        return 2
    if rust != {"q", "ctrl+q"}:
        print("RED: Rust Action::Quit keys differ from q and ctrl+q")
        return 2
    print("GREEN: q and ctrl+q quit on both sides")
    return 0


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
