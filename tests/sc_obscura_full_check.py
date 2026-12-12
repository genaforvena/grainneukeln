#!/usr/bin/env python3
"""Full-track pin for the 20 sc_obscura_grind treatments (no behaviour change).

scripts/grinds/sc_obscura_grind.sh grinds the WHOLE source (downloads/sc_obscura_src.mp3, host-local and
gitignored) with `main.py SRC OUT amc <tokens>`, one render per treatment. This check does the same through
the gk binary and pins the WAV sha256 per treatment, so a change in the full-track path (beat grid over a
332s track, long renders, rw's source-length bound) is a DIFF, not a silent drift.

The golden (tests/reference/sc_obscura_render_golden.json) also pins the source sha256: a missing or
different source is a failed observation, never a pass. A treatment the gk refuses (tick 19: `c` band lists
on `m rw`) is pinned as `"unsupported": "<stderr line>"` and must keep refusing with the same line; if the
porter makes it run, this check reports DIFF and the golden is regenerated with a real sha256.

The script leaves the seed unset, so each real run picks grains from the clock. The pin appends `seed 0`
to every treatment that carries no seed token, so the bytes are reproducible; the seed only chooses grains,
it changes no parameter. Two seed-0 runs of tick 1 gave the same WAV sha256.

Tolerance: none. A differing render is a behaviour change; do not edit the golden to pass.

Usage:
  python3 -I tests/sc_obscura_full_check.py --gk PATH [--only N]   # exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/sc_obscura_full_check.py --write-from DIR       # golden from DIR/N/*_rw.wav (no re-render)
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
TREATMENTS = os.path.join(REPO, "tests", "reference", "obscura_grind_presets_golden.json")
GOLDEN = os.path.join(REPO, "tests", "reference", "sc_obscura_render_golden.json")
SRC = os.path.join(REPO, "downloads", "sc_obscura_src.mp3")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def recipes():
    treats = json.load(open(TREATMENTS))["sc_obscura_grind"]["treatments"]
    out = []
    for i, t in enumerate(treats, 1):
        amc = list(t["amc_tokens"])
        if "seed" not in amc:
            amc += ["seed", "0"]
        out.append({"tick": i, "amc": amc})
    return out


def check_src(want):
    if not os.path.exists(SRC):
        raise RuntimeError(f"source {SRC} is missing")
    got = sha256(SRC)
    if want is not None and got != want:
        raise RuntimeError(f"source sha256 {got} is not the pinned {want}")


def render_one(gk, r, tmp):
    outdir = os.path.join(tmp, "out") + "/"
    os.makedirs(outdir)
    proc = subprocess.run([gk, SRC, outdir, "amc", *r["amc"]],
                          stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=1800)
    if proc.returncode != 0:
        err = (proc.stderr.strip() or proc.stdout.strip()).splitlines()[-1:] or [""]
        return {"refused": err[0][:300]}
    wavs = [f for f in os.listdir(outdir) if f.endswith("_rw.wav")]
    if len(wavs) != 1:
        raise RuntimeError(f"tick {r['tick']}: expected one *_rw.wav, found {len(wavs)}")
    return {"sha256": sha256(os.path.join(outdir, wavs[0]))}


def write_from(root):
    check_src(None)
    out = {"source_sha256": sha256(SRC), "recipes": []}
    for r in recipes():
        d = os.path.join(root, str(r["tick"]))
        wavs = [f for f in os.listdir(d) if f.endswith("_rw.wav")] if os.path.isdir(d) else []
        refused = os.path.join(d, "unsupported.txt")
        if len(wavs) == 1:
            out["recipes"].append({"tick": r["tick"], "amc": r["amc"], "sha256": sha256(os.path.join(d, wavs[0]))})
        elif not wavs and os.path.exists(refused):
            line = open(refused).read().strip().splitlines()[-1]
            out["recipes"].append({"tick": r["tick"], "amc": r["amc"], "unsupported": line[:300]})
        else:
            print(f"error: tick {r['tick']}: expected one *_rw.wav or unsupported.txt in {d}", file=sys.stderr)
            return 1
    with open(GOLDEN, "w") as f:
        json.dump(out, f, indent=1, sort_keys=True)
        f.write("\n")
    print(f"wrote {GOLDEN} ({len(out['recipes'])} recipes)")
    return 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", default=None)
    ap.add_argument("--only", type=int, default=None, help="tick number")
    ap.add_argument("--write-from", default=None, metavar="DIR")
    args = ap.parse_args()
    if args.write_from:
        return write_from(args.write_from)
    if args.gk is None:
        ap.error("--gk is required unless --write-from is given")
    try:
        golden = {r["tick"]: r for r in json.load(open(GOLDEN))["recipes"]}
        check_src(json.load(open(GOLDEN))["source_sha256"])
    except (RuntimeError, OSError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    differ = []
    try:
        for r in recipes():
            if args.only is not None and r["tick"] != args.only:
                continue
            want = golden.get(r["tick"])
            if want is None:
                raise RuntimeError(f"tick {r['tick']} is not in the golden")
            with tempfile.TemporaryDirectory(prefix="sc-obscura-pin-") as tmp:
                got = render_one(args.gk, r, tmp)
            same = got.get("sha256") == want.get("sha256") and \
                (got.get("refused", "")[:300] == want.get("unsupported", "")[:300])
            print(("SAME " if same else "DIFF ") + str(r["tick"]))
            if not same:
                differ.append(r["tick"])
    except (RuntimeError, OSError, subprocess.SubprocessError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    if differ:
        print(f"DIFF {len(differ)} recipe(s): {differ}")
        return 2
    print("SAME all recipes" if args.only is None else f"SAME tick {args.only}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
