"""cutter `amchelp` text golden (oracle): Python `cutter/sample_cut_tool.py` `show_automix_help`.

Owned by oracle. The method is extracted by AST (importing the cutter needs pydub and automixer) and run
with stdout captured, so the golden is exactly the bytes Python prints for `amchelp`. The Rust target is
`gk_cutter::AMC_HELP_TEXT` (crates/gk-cutter/src/amc_help.txt), checked by
crates/gk-cutter/tests/amc_help_golden.rs. Tolerance: exact bytes. Never regenerate to match Rust.

    python3 -I tests/reference/make_cutter_amc_help_reference.py

Writes tests/reference/cutter_amc_help_golden.txt.
"""
import ast
import contextlib
import io
import os

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "cutter", "sample_cut_tool.py")
OUT = os.path.join(ROOT, "tests", "reference", "cutter_amc_help_golden.txt")

tree = ast.parse(open(SRC, encoding="utf-8").read(), SRC)
cls = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == "SampleCutter")
meth = next(n for n in cls.body if isinstance(n, ast.FunctionDef) and n.name == "show_automix_help")
ns = {}
exec(compile(ast.Module(body=[meth], type_ignores=[]), SRC, "exec"), ns)
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ns["show_automix_help"](None, "amchelp")
text = buf.getvalue()
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(text)} chars)")
