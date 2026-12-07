#!/usr/bin/env python3
"""Golden for the ethnic grind preset table (parity row 'Ethnic grind').

Reads the RECIPES array of scripts/grinds/ethnic_grind.sh as written (no bash run, no render) and
writes tests/reference/ethnic_grind_presets_golden.json: one entry per recipe with the slug, the
source clip path (with the script's $CLIPS resolved), and the amc parameter tokens split as the shell
splits them. A Rust series preset must reproduce these entries exactly.

usage: python3 -I tests/reference/make_ethnic_grind_presets_reference.py
"""
import json
import os
import re
import shlex

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
SCRIPT = os.path.join(ROOT, "scripts", "grinds", "ethnic_grind.sh")
OUT = os.path.join(HERE, "ethnic_grind_presets_golden.json")
CLIPS = "downloads/ethnic/clips"  # the script's CLIPS= line, resolved here


def recipes(text):
    body = text.split("RECIPES=(", 1)[1].split("\n)\n", 1)[0]
    rows = []
    for line in body.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        m = re.match(r'^"(.*)"$', line)
        assert m, f"unexpected recipe line: {line!r}"
        slug, source, params = [part.strip() for part in m.group(1).split("|")]
        params = params.replace("$CLIPS", CLIPS)
        rows.append({
            "slug": slug,
            "source": source,
            "amc_tokens": shlex.split(params),
        })
    return rows


def main():
    with open(SCRIPT, encoding="utf-8") as f:
        text = f.read()
    assert 'CLIPS=downloads/ethnic/clips' in text, "CLIPS line changed: update CLIPS here"
    rows = recipes(text)
    assert len(rows) == 21, f"expected 21 recipes, got {len(rows)}"
    golden = {"script": "scripts/grinds/ethnic_grind.sh", "count": len(rows), "recipes": rows}
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print(f"wrote {os.path.relpath(OUT, ROOT)}: {len(rows)} recipes")


if __name__ == "__main__":
    main()
