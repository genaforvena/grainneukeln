"""TUI key and help golden (oracle): Python `tui/app.py` GrainTUI.BINDINGS, `tui/screens.py` HELP_TEXT
and the modal's BINDINGS, read from the source with `ast` so that no Textual import is needed.

Owned by oracle. Written from Python's own source; nothing here is derived from Rust. The Rust TUI
does not exist yet (parity-matrix section B, W3). A scripted-keys check will compare against this file
when the screen lands.

    python3 -I tests/reference/make_tui_keys_reference.py

It writes tests/reference/tui_keys_golden.json. Tolerance: exact equality of every field.
Never regenerate to match a Rust result.
"""
import ast
import json
import os

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
APP = os.path.join(ROOT, "tui", "app.py")
SCREENS = os.path.join(ROOT, "tui", "screens.py")
OUT = os.path.join(ROOT, "tests", "reference", "tui_keys_golden.json")


def _const(v):
    if isinstance(v, ast.Constant):
        return v.value
    if isinstance(v, ast.Call):  # Binding(key, action, description, show=False)
        args = [_const(a) for a in v.args]
        kw = {k.arg: _const(k.value) for k in v.keywords}
        return {"key": args[0], "action": args[1], "description": args[2],
                "show": kw.get("show", True)}
    if isinstance(v, ast.Tuple):  # (key, action, description)
        key, action, desc = [_const(e) for e in v.elts]
        return {"key": key, "action": action, "description": desc, "show": True}
    raise ValueError(f"unsupported binding node {ast.dump(v)}")


def _class_bindings(path, class_name):
    tree = ast.parse(open(path, encoding="utf-8").read(), path)
    for node in tree.body:
        if isinstance(node, ast.ClassDef) and node.name == class_name:
            for stmt in node.body:
                if isinstance(stmt, ast.Assign) and any(getattr(t, "id", "") == "BINDINGS" for t in stmt.targets):
                    return [_const(e) for e in stmt.value.elts]
    raise SystemExit(f"no {class_name}.BINDINGS in {path}")


# GrainTUI(App) inherits Textual's App.BINDINGS. The class body does not list them, but the live app binds
# them, so the golden must carry the user-facing ones. Verified 2026-12-07 on the .venv Textual:
# App.BINDINGS = [Binding("ctrl+q", "quit", "Quit", show=False, priority=True), Binding("ctrl+c", "help_quit",
# ..., system=True)]. ctrl+c is system=True (Textual internal help, not an app key) and is left out on purpose.
INHERITED_APP_BINDINGS = [
    {"key": "ctrl+q", "action": "quit", "description": "Quit", "show": False},
]


def _help_text(path):
    tree = ast.parse(open(path, encoding="utf-8").read(), path)
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(getattr(t, "id", "") == "HELP_TEXT" for t in node.targets):
            return node.value.value
    raise SystemExit("no HELP_TEXT in screens.py")


help_text = _help_text(SCREENS)
golden = {
    "source": {"app": "tui/app.py GrainTUI.BINDINGS", "screens": "tui/screens.py HELP_TEXT, _Modal.BINDINGS"},
    "app_bindings": _class_bindings(APP, "GrainTUI") + INHERITED_APP_BINDINGS,
    "modal_bindings": _class_bindings(SCREENS, "_Modal"),
    "help_text": help_text,
    "help_text_lines": help_text.split("\n"),
}
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    json.dump(golden, fh, ensure_ascii=False, indent=1)
    fh.write("\n")
print(f"wrote {OUT}: {len(golden['app_bindings'])} app bindings, "
      f"{len(golden['modal_bindings'])} modal bindings, {len(golden['help_text_lines'])} help lines")
