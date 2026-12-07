"""pattern golden (oracle): Python `automixer/iterators/patterns.py` resolver values.

Owned by oracle. Run from the repository root with the system interpreter under `-I`:

    python3 -I tests/reference/make_pattern_reference.py

It writes tests/reference/pattern_golden.json. For every name in NAMED_PATTERNS (38) and for
rot 0 and rot 2 it records what `resolve_pattern(name, cyc=None, rot=rot, acc=None)` returns:
  - pattern: the 0/1 slot list (after rotation),
  - cycle_beats: the float cycle length,
  - accents: the per-slot dB list after rotation, or null when the entry has no `acc`.

Tolerance: exact equality. Slot lists and cycle_beats are exact; accents are dB floats compared
by exact value after JSON round-trip (the Python source only holds short decimal literals). Never
regenerate this to match a Rust result. A Rust mismatch means the Rust side is wrong.
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "tests", "reference", "pattern_golden.json")

sys.path.insert(0, ROOT)
from automixer.iterators.patterns import NAMED_PATTERNS, resolve_pattern  # noqa: E402

cases = []
for name in sorted(NAMED_PATTERNS):
    for rot in (0, 2):
        pattern, cycle_beats, accents = resolve_pattern(name, cyc=None, rot=rot, acc=None)
        cases.append({
            "name": name,
            "rot": rot,
            "pattern": list(pattern),
            "cycle_beats": cycle_beats,
            "accents": None if accents is None else [float(a) for a in accents],
        })

golden = {
    "source": "automixer/iterators/patterns.py resolve_pattern(name, cyc=None, rot, acc=None)",
    "tolerance": "exact equality for pattern and cycle_beats; exact float equality for accents",
    "count": len(NAMED_PATTERNS),
    "cases": cases,
}

text = json.dumps(golden, indent=2, ensure_ascii=False) + "\n"
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(text)
print(f"wrote {OUT} ({len(cases)} cases)")
