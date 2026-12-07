#!/usr/bin/env python3
"""Golden for the gong grind preset table (parity row 'Gong grinds and closed loop').

Reads the RECIPES array of scripts/grinds/gong_grind.sh as written (no bash run, no render) and
writes tests/reference/gong_grind_presets_golden.json: one entry per recipe with the slug, the
source basename as written (the script renders `$FULL/$source.wav`), and the amc parameter tokens
split as the shell splits them, with `$FULL` in the tokens resolved. The count is checked against an independent count of quoted recipe lines, not a
hard-coded number, so a recipe added or dropped in the script fails here instead of silently.

usage: python3 -I tests/reference/make_gong_grind_presets_reference.py
"""
import json
import os
import re
import shlex

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
SCRIPT = os.path.join(ROOT, "scripts", "grinds", "gong_grind.sh")
OUT = os.path.join(HERE, "gong_grind_presets_golden.json")
FULL = "downloads/ethnic/gong/full"  # the script's FULL= line, resolved here


def recipe_block(text):
    return text.split("RECIPES=(", 1)[1].split("\n)\n", 1)[0]


def recipes(text):
    rows = []
    for line in recipe_block(text).splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        m = re.match(r'^"(.*)"$', line)
        assert m, f"unexpected recipe line: {line!r}"
        slug, source, params = [part.strip() for part in m.group(1).split("|")]
        params = params.replace("$FULL", FULL)
        source = source.replace("$FULL", FULL)
        rows.append({
            "slug": slug,
            "source": source,
            "amc_tokens": shlex.split(params),
        })
    return rows


def main():
    with open(SCRIPT, encoding="utf-8") as f:
        text = f.read()
    assert f"FULL={FULL}\n" in text, "FULL line changed: update FULL here"
    rows = recipes(text)
    quoted = [l for l in recipe_block(text).splitlines() if re.match(r'^\s*"', l)]
    assert len(rows) == len(quoted) and rows, f"recipe count mismatch: {len(rows)} parsed, {len(quoted)} quoted"
    golden = {"script": "scripts/grinds/gong_grind.sh", "count": len(rows), "recipes": rows}
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print(f"wrote {os.path.relpath(OUT, ROOT)}: {len(rows)} recipes")


if __name__ == "__main__":
    main()
