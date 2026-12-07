"""Compare the Rust TUI key table with the Python oracle golden (tui_keys_golden.json).

Oracle-owned check. Reads crates/gk-tui/src/keys.rs `BINDINGS` as text (no Rust build needed) and
compares every app binding with tests/reference/tui_keys_golden.json `app_bindings`:
key string, footer label (description), show flag, and the action name after mapping Rust's
`Action::X` to Python's action string. Tolerance: exact equality. Never edit the golden to match Rust.

    python3 -I tests/reference/compare_tui_keys.py

Exit 0 GREEN (all fields equal, same count), 2 RED, 1 UNKNOWN (file missing or unparsable).
"""

import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
RUST = os.path.join(ROOT, "crates", "gk-tui", "src", "keys.rs")
GOLDEN = os.path.join(HERE, "tui_keys_golden.json")

# Rust Action variant -> Python action string in tui/app.py BINDINGS.
ACTION_MAP = {
    "Run": "run",
    "FocusAmc": "focus_amc",
    "FocusSource": "focus_source",
    "Record": "record",
    "Info": "info",
    "Help": "help",
    "OpenCrashLog": "open_crash_log",
    "Quit": "quit",
}


def parse_rust(path):
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    table = text.split("pub const BINDINGS", 1)[1].split("];", 1)[0]
    rows = []
    for block in re.findall(r"Binding\s*\{(.*?)\}", table, re.S):
        key = re.search(r'key:\s*"([^"]*)"', block).group(1)
        label = re.search(r'label:\s*"([^"]*)"', block).group(1)
        show = re.search(r"show:\s*(true|false)", block).group(1) == "true"
        act = re.search(r"action:\s*Action::(\w+)(?:\('(.)'\))?", block)
        if act.group(2):
            action = "focus_panel('%s')" % act.group(2)
        else:
            action = ACTION_MAP[act.group(1)]
        rows.append({"key": key, "action": action, "description": label, "show": show})
    return rows


def main():
    if not os.path.exists(RUST) or not os.path.exists(GOLDEN):
        print("UNKNOWN: missing %s or %s" % (RUST, GOLDEN))
        return 1
    try:
        rust = parse_rust(RUST)
        with open(GOLDEN, encoding="utf-8") as fh:
            gold = json.load(fh)["app_bindings"]
    except (OSError, ValueError, AttributeError, KeyError) as exc:
        print("UNKNOWN: could not parse: %s" % exc)
        return 1
    if not rust:
        print("UNKNOWN: no Binding rows parsed from keys.rs")
        return 1
    bad = 0
    if len(rust) != len(gold):
        print("RED count: rust %d vs golden %d" % (len(rust), len(gold)))
        bad += 1
    for i, (r, g) in enumerate(zip(rust, gold)):
        for field in ("key", "action", "description", "show"):
            if r[field] != g[field]:
                print("RED row %d field %s: rust %r vs golden %r" % (i, field, r[field], g[field]))
                bad += 1
    if bad:
        return 2
    print("GREEN %d of %d app bindings exact (key, action, description, show)" % (len(rust), len(gold)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
