"""cutter filename clamp golden (oracle): Python `cutter/sample_cut_tool.py` `_clamp_file_name`.

Owned by oracle. Each case is written from Python's own output. Stems and outputs are stored as
lowercase hex of their UTF-8 bytes so the Rust side can compare bytes without a JSON dependency.

    python3 -I tests/reference/make_cutter_clamp_reference.py

It writes tests/reference/cutter_clamp_golden.tsv: columns `ext_bytes`, `stem_hex`, `out_hex`.
Tolerance: exact byte equality. Never regenerate to match a Rust result.
"""
import hashlib
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "cutter", "sample_cut_tool.py")
OUT = os.path.join(ROOT, "tests", "reference", "cutter_clamp_golden.tsv")

# Loading the whole cutter pulls in audio libraries (pydub) that the clamp does not use. Extract only
# the NAME_MAX constant and `_clamp_file_name` from the source, exactly as written there.
import ast
tree = ast.parse(open(SRC, encoding="utf-8").read(), SRC)
keep = [n for n in tree.body
        if (isinstance(n, ast.Assign) and any(getattr(t, "id", "") == "NAME_MAX" for t in n.targets))
        or (isinstance(n, ast.FunctionDef) and n.name == "_clamp_file_name")]
assert len(keep) == 2, "expected NAME_MAX and _clamp_file_name in cutter/sample_cut_tool.py"
ns = {"hashlib": hashlib}
exec(compile(ast.Module(body=keep, type_ignores=[]), SRC, "exec"), ns)
S = types.SimpleNamespace(_clamp_file_name=ns["_clamp_file_name"])

CASES = [
    ("a_b_c_2026_12_07_0241", 4),
    ("x" * 251, 4),                      # exactly at the limit with ext 4
    ("x" * 252, 4),                      # one over
    ("y" * 256, 4),
    ("y" * 256, 0),
    ("é" * 200, 4),                      # 400 bytes, two-byte chars: budget may split a char
    ("ü" * 127 + "a", 4),                # boundary falls mid-character
    ("🎵" * 70, 4),                      # four-byte chars
    ("mix_" + "_".join(f"band{i}_lo{i*37}_hi{i*91}" for i in range(40)) + "_2026_12_07_0241", 4),
    ("p" * 100 + "_" + "q" * 100 + "_" + "r" * 100 + "_2026_12_07_0241", 4),
    ("", 4),
]


def hexs(s):
    return s.encode("utf-8").hex()


rows = ["ext_bytes\tstem_hex\tout_hex"]
for stem, ext in CASES:
    out = S._clamp_file_name(stem, ext)
    rows.append(f"{ext}\t{hexs(stem)}\t{hexs(out)}")

with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write("\n".join(rows) + "\n")
print(f"wrote {OUT} ({len(CASES)} cases), sha256 {hashlib.sha256(open(OUT,'rb').read()).hexdigest()}")
