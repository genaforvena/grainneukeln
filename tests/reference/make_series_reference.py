"""Series expansion golden (oracle, W1 seam "series expansion"). Deterministic, so checked EXACTLY.

Owned by oracle. Records what the Python series parser returns for a fixed input table, including the
error cases (error class name). Run from the repo root:  .venv/bin/python tests/reference/make_series_reference.py
Writes tests/reference/series_golden.json (committed). Tolerance: exact equality, see TOLERANCES.md
("Series expansion"). Never regenerate to match a Rust result.
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)

from automixer.series import parse_series_token, expand_amc_series  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
PARSE_INPUTS = ["[100:300:50]", "[300:100:50]", "[0.8:1.2:0.2]", "[100:300:100]",
                "[rw,q,poly]", "[/2,/3,/4]", "[ 100 , 200 , 300 ]", "[100,200,300]",
                "120", "rw", "0,250", "[]", "[100]", "[100:200:0]"]
EXPAND_INPUTS = [
    ["amc", "l", "120", "w", "8"],
    ["amc", "l", "[/2,/3,/4]"],
    ["amc", "s", "[0.8,1.0,1.2]", "ss", "[1.0,1.5]"],
    ["amc", "l", "[100:200:50]"],
    ["amc", "w", "4", "l", "[100,200]"],
]


def _run(fn, arg):
    try:
        return {"ok": fn(arg)}
    except Exception as e:  # recorded by class name; the golden states the class, not the message
        return {"error": type(e).__name__}


def main():
    golden = {
        "generator": "tests/reference/make_series_reference.py",
        "command": ".venv/bin/python tests/reference/make_series_reference.py",
        "parse_series_token": {t: _run(parse_series_token, t) for t in PARSE_INPUTS},
        "expand_amc_series": {" ".join(t): _run(expand_amc_series, t) for t in EXPAND_INPUTS},
    }
    with open(os.path.join(HERE, "series_golden.json"), "w") as f:
        json.dump(golden, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(json.dumps(golden["parse_series_token"], ensure_ascii=False)[:400])


if __name__ == "__main__":
    main()
