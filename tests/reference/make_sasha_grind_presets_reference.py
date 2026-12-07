#!/usr/bin/env python3
"""Golden for the Sasha grind preset tables (parity row 'Sasha Vnov grind batches (3 scripts)').

Reads the PARAMS array of scripts/grinds/sasha_vnov_grind.sh, sasha_vnov_c_grind.sh and
sasha_dontbesad_grind.sh as written (no bash run, no render). Each PARAMS entry is
`<label><TAB><amc tokens>`; the script's worker takes `${PARAMS[$i]#*$'\\t'}`, so the tokens are
everything after the first tab and the label is documentation only. The golden keeps both, split as
the shell splits the tokens. The batch size N is read from each script and checked against the
PARAMS count, so a short or long table fails here instead of silently.

Writes tests/reference/sasha_grind_presets_golden.json.

usage: python3 -I tests/reference/make_sasha_grind_presets_reference.py
"""
import json
import os
import re
import shlex

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
SCRIPTS = ["sasha_vnov_grind", "sasha_vnov_c_grind", "sasha_dontbesad_grind"]
OUT = os.path.join(HERE, "sasha_grind_presets_golden.json")


def params_block(text):
    return text.split("PARAMS=(", 1)[1].split("\n)\n", 1)[0]


def read_script(name):
    path = os.path.join(ROOT, "scripts", "grinds", name + ".sh")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    n = int(re.search(r"^N=(\d+)$", text, re.M).group(1))
    entries = []
    for line in params_block(text).splitlines():
        line = line.strip()
        if not line:
            continue
        m = re.match(r"^'(.*)'$", line)
        assert m, f"{name}: unexpected PARAMS line: {line!r}"
        label, _, rest = m.group(1).partition("\t")
        assert rest, f"{name}: entry has no tab-separated tokens: {line!r}"
        entries.append({"label": label, "amc_tokens": shlex.split(rest)})
    assert len(entries) == n, f"{name}: N={n} but {len(entries)} PARAMS entries"
    return {"script": f"scripts/grinds/{name}.sh", "count": n, "entries": entries}


def main():
    golden = {name: read_script(name) for name in SCRIPTS}
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=2, ensure_ascii=False)
        f.write("\n")
    total = sum(g["count"] for g in golden.values())
    print(f"wrote {os.path.relpath(OUT, ROOT)}: {total} entries in {len(SCRIPTS)} scripts")


if __name__ == "__main__":
    main()
