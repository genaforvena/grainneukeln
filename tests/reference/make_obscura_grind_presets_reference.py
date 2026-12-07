#!/usr/bin/env python3
"""Golden for the obscura grind treatment tables (parity row 'Obscura grinds and redeliver').

Reads the TREATMENTS arrays of scripts/grinds/obscura_grind.sh (20 rows, "amc args | feed_ms | caption")
and scripts/grinds/sc_obscura_grind.sh (20 rows, "amc args | caption") as written: no bash run, no
render. The arrays are literal in both scripts (not generated at run time), so the golden is read
from the script text. Each entry gives the amc parameter tokens as the shell splits them, the feed
length (obscura only), and the caption. The row count is checked against an independent count of
quoted lines, so a row added or dropped in the script fails here instead of silently.

usage: python3 -I tests/reference/make_obscura_grind_presets_reference.py
"""
import json
import os
import re
import shlex

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(HERE, "obscura_grind_presets_golden.json")
SCRIPTS = {
    "obscura_grind": "scripts/grinds/obscura_grind.sh",
    "sc_obscura_grind": "scripts/grinds/sc_obscura_grind.sh",
}


def treatment_block(text):
    return text.split("TREATMENTS=(", 1)[1].split("\n)\n", 1)[0]


def rows(text, has_feed):
    out = []
    block = treatment_block(text)
    quoted = [l for l in block.splitlines() if re.match(r'^\s*"', l)]
    for line in block.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        m = re.match(r'^"(.*)"$', line)
        assert m, f"unexpected treatment line: {line!r}"
        parts = m.group(1).split("|")
        if has_feed:
            assert len(parts) == 3, f"expected amc|feed|caption: {line!r}"
            params, feed, caption = parts
            feed_ms = int(feed.strip())
        else:
            assert len(parts) == 2, f"expected amc|caption: {line!r}"
            params, caption = parts
            feed_ms = None
        entry = {"amc_tokens": shlex.split(params.strip()), "caption": caption.strip()}
        if has_feed:
            entry["feed_ms"] = feed_ms
        out.append(entry)
    assert out and len(out) == len(quoted), f"count mismatch: {len(out)} parsed, {len(quoted)} quoted"
    return out


def main():
    golden = {}
    for key, rel in SCRIPTS.items():
        with open(os.path.join(ROOT, rel), encoding="utf-8") as f:
            text = f.read()
        treatments = rows(text, has_feed=(key == "obscura_grind"))
        golden[key] = {"script": rel, "count": len(treatments), "treatments": treatments}
        print(f"{key}: {len(treatments)} treatments")
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print(f"wrote {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
