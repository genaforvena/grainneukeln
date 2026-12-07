"""amc stray-token golden (oracle): Python `tui/amc.py` `parse_amc` on lines with stray tokens.

Owned by oracle. Answers porter's question about `l 120 /7`: the TUI parser reports the stray token.
`tui/amc.py` imports automixer and tui.state, which need pydub (not installed here). Only the names
this golden exercises are needed, so the module is exec'd from its file with stub modules for the
imports. The stubs are never reached by the cases below (they use only the `l`, `s`, `w`, `env` keys
and unknown tokens), and the script asserts that.

    python3 -I tests/reference/make_amc_stray_reference.py

Writes tests/reference/amc_stray_golden.json. Tolerance: exact equality of the dict and error strings.
Never regenerate to match a Rust result.
"""
import hashlib
import json
import os
import sys
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = os.path.join(ROOT, "tui", "amc.py")
OUT = os.path.join(ROOT, "tests", "reference", "amc_stray_golden.json")


def _stub(name, **attrs):
    m = types.ModuleType(name)
    for k, v in attrs.items():
        setattr(m, k, v)
    sys.modules[name] = m
    return m


def _unreached(*_a, **_k):
    raise AssertionError("stub reached: this golden must not use that path")


class SeriesError(Exception):
    pass


for name in ("automixer", "automixer.iterators", "automixer.mixers", "tui"):
    _stub(name)
_stub("automixer.config", parse_stream_spec=_unreached)
_stub("automixer.iterators.patterns", parse_accents=_unreached, resolve_pattern=_unreached)
_stub("automixer.series", parse_series_token=_unreached, SeriesError=SeriesError)
_stub("tui.state", MODES=("rw",), LIB_POLICIES=("sim", "con"), TrackSpec=dict)

ns = {"__name__": "tui_amc_under_test", "__file__": SRC}
exec(compile(open(SRC, encoding="utf-8").read(), SRC, "exec"), ns)
parse_amc = ns["parse_amc"]

CASES = [
    # (line, base_length_ms)
    ("amc l 120 /7", 240),          # porter's question: stray '/7' after an absolute length
    ("amc l /7", 240),              # relative op resolves against base
    ("amc l 120 /7 env 8 w 4", 240),
    ("amc l 120 bogus", 240),       # unknown token, no value after it
    ("amc l 120 zzz 1", 240),       # unknown key swallows its value: one error
    ("amc l 120 l", 240),           # missing value for the second l
    ("amc s 2 /7", 240),            # stray after a non-length key
    ("amc env 8 w 4 /7 snap", 240),
]

results = []
for line, base in CASES:
    updates, errors = parse_amc(line, base_length=base)
    # JSON cannot hold the set/tuple-free updates unless they are plain; assert that.
    json.dumps(updates)
    results.append({"line": line, "base_length_ms": base, "updates": updates, "errors": errors})

text = json.dumps(results, indent=2, ensure_ascii=False, sort_keys=True) + "\n"
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(CASES)} cases), sha256 {hashlib.sha256(text.encode('utf-8')).hexdigest()}")
