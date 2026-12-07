#!/usr/bin/env python3
"""Probe: does the Rust `amc` accept every grind treatment's amc tokens?

Reads the grind preset goldens (obscura, sasha, gong), and for each treatment
runs the Rust CLI on the M1 F1 fixture with `amc <tokens>` and a fixed seed
already inside the tokens. Each treatment is ACCEPTED (exit 0, WAV written) or
REFUSED (any other exit, with the first stderr line kept). This is a token
coverage probe, not a bit comparison: a render that succeeds is not compared
against Python audio.

Usage: python3 -I tests/reference/grind_token_probe.py <path-to-grainneukeln-cli>
Exit 0 GREEN: every treatment accepted. Exit 2 RED: at least one refused.
Exit 3 UNKNOWN: binary or golden missing, or no treatments found.
"""
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
FIXTURE = os.path.join(HERE, "m1", "m1_F1_canonical.wav")
GOLDENS = [
    "obscura_grind_presets_golden.json",
    "sasha_grind_presets_golden.json",
    "gong_grind_presets_golden.json",
]
TIMEOUT_S = 180


LIST_KEYS = ("treatments", "entries", "recipes")


def treatments(golden):
    """Yield (section, index, tokens) for every item that carries amc_tokens.

    Obscura keeps its rows under `treatments`, Sasha under `entries`, and the
    gong goldens list `recipes` at top level.
    """
    for section, value in golden.items():
        if isinstance(value, list) and section in LIST_KEYS:
            containers = [(section, value)]
        elif isinstance(value, dict):
            containers = [(section, value.get(k) or []) for k in LIST_KEYS]
            containers = [(section, items) for _, items in containers]
        else:
            continue
        for label, items in containers:
            for i, t in enumerate(items):
                if isinstance(t, dict) and isinstance(t.get("amc_tokens"), list):
                    yield label, i, [str(x) for x in t["amc_tokens"]]


def main():
    if len(sys.argv) != 2:
        print("UNKNOWN grind-token-probe: usage: grind_token_probe.py <grainneukeln-cli>")
        return 3
    binary = os.path.abspath(sys.argv[1])
    if not os.path.isfile(binary) or not os.access(binary, os.X_OK):
        print(f"UNKNOWN grind-token-probe: no executable at {binary}")
        return 3
    if not os.path.isfile(FIXTURE):
        print(f"UNKNOWN grind-token-probe: fixture missing {FIXTURE}")
        return 3

    rows = []
    for name in GOLDENS:
        path = os.path.join(HERE, name)
        if not os.path.isfile(path):
            print(f"UNKNOWN grind-token-probe: golden missing {name}")
            return 3
        with open(path, encoding="utf-8") as fh:
            golden = json.load(fh)
        for section, i, tokens in treatments(golden):
            rows.append((name, section, i, tokens))
    if not rows:
        print("UNKNOWN grind-token-probe: no treatments with amc_tokens found")
        return 3

    accepted, refused = 0, []
    with tempfile.TemporaryDirectory(prefix="grind-probe-") as out:
        for name, section, i, tokens in rows:
            argv = [binary, FIXTURE, out + os.sep, "amc"] + tokens
            try:
                proc = subprocess.run(argv, capture_output=True, text=True,
                                      timeout=TIMEOUT_S, cwd=REPO)
                code = proc.returncode
                err = (proc.stderr or proc.stdout).strip().splitlines()
                first = err[0] if err else ""
            except subprocess.TimeoutExpired:
                code, first = "timeout", f"no exit within {TIMEOUT_S}s"
            if code == 0:
                accepted += 1
            else:
                refused.append((name, section, i, code, first))

    total = len(rows)
    print(f"grind-token-probe: {accepted} of {total} treatments accepted by Rust amc")
    for name, section, i, code, first in refused:
        print(f"  REFUSED {name} {section}[{i}] exit={code}: {first}")
    if refused:
        print("RED grind-token-probe: "
              f"{len(refused)} of {total} treatments refused")
        return 2
    print("GREEN grind-token-probe: all treatments accepted")
    return 0


if __name__ == "__main__":
    sys.exit(main())
