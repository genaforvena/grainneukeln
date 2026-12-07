"""cutter help text golden (oracle): Python `cutter/sample_cut_tool.py` `print_help`.

Owned by oracle. The function is extracted by AST (importing the cutter needs pydub) and executed with
stdout captured, so the golden is exactly what Python prints. No Rust exists yet for the cutter; this
golden is the target for the Rust `help` command (matrix row 112).

    python3 -I tests/reference/make_cutter_help_reference.py

Writes tests/reference/cutter_help_golden.txt (exact bytes, LF line endings).
Tolerance: exact byte equality. Never regenerate to match a Rust result.
"""
import ast
import contextlib
import hashlib
import io
import os

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "cutter", "sample_cut_tool.py")
OUT = os.path.join(ROOT, "tests", "reference", "cutter_help_golden.txt")

tree = ast.parse(open(SRC, encoding="utf-8").read(), SRC)
fns = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "print_help"]
assert len(fns) == 1, "expected one top-level print_help in cutter/sample_cut_tool.py"
ns = {}
exec(compile(ast.Module(body=fns, type_ignores=[]), SRC, "exec"), ns)

buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    ns["print_help"]()
text = buf.getvalue()

with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
lines = text.count("\n")
print(f"wrote {OUT} ({lines} lines), sha256 {hashlib.sha256(text.encode('utf-8')).hexdigest()}")
