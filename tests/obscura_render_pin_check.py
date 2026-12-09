#!/usr/bin/env python3
"""Render pin for the 20 obscura_grind treatments (no behaviour change).

The golden (tests/reference/obscura_grind_render_golden.json) holds, for each of the 20 treatments of
scripts/grinds/obscura_grind.sh (listed in tests/reference/obscura_grind_presets_golden.json):
the feed window (start_ms, end_ms) the script walks across downloads/obscura/obscura-dub.wav, the sha256
of the feed, and the sha256 of the *_rw.wav the gk rendered from it (seed from the amc tokens).

Feeds are cut here with the stdlib `wave` module at the script's ms windows. The script used pydub, which is
not installed on this host, so the feed bytes differ from the historical pydub cut; the golden pins what this
check cuts, and the feed sha256 in the golden detects any change of the cut.

Tolerance: none. A differing render is a behaviour change; do not edit the golden to pass.
The primary is host-local (downloads/ is gitignored): a missing or different primary is a failed observation.

Usage:
  python3 -I tests/obscura_render_pin_check.py --gk PATH [--only TICK]   # exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/obscura_render_pin_check.py --write-from DIR          # golden from DIR/TICK/*_rw.wav (no re-render)
"""
import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
TREATMENTS = os.path.join(REPO, "tests", "reference", "obscura_grind_presets_golden.json")
GOLDEN = os.path.join(REPO, "tests", "reference", "obscura_grind_render_golden.json")
PRIMARY = os.path.join(REPO, "downloads", "obscura", "obscura-dub.wav")
PRIMARY_SHA256 = "3d6ee4455022b7b0665ff675a32eabf2ec8ecf906eb2ad72c24ddfce114d35d3"
DUR_MS = 331929  # the script's DUR (grind.log: DUR=331929ms)
LONGEST_MS = 48000


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def windows(n):
    """The script's walk: start = (i-1)*USABLE/(N-1), end = start+feed, clamped to DUR (bash integer division)."""
    usable = max(1, DUR_MS - LONGEST_MS - 2000)
    out = []
    for i in range(1, n + 1):
        out.append(((i - 1) * usable) // (n - 1))
    return out


def cut_feed(start, flen, dest):
    """Cut [start, start+flen) ms (clamped to DUR) from the primary into dest with the stdlib wave module."""
    end = start + flen
    if end > DUR_MS:
        end = DUR_MS
        start = end - flen
    start = max(start, 0)
    with wave.open(PRIMARY, "rb") as w:
        rate, ch, sw = w.getframerate(), w.getnchannels(), w.getsampwidth()
        f0, f1 = int(start * rate / 1000), int(end * rate / 1000)
        w.setpos(f0)
        frames = w.readframes(f1 - f0)
    with wave.open(dest, "wb") as o:
        o.setnchannels(ch)
        o.setsampwidth(sw)
        o.setframerate(rate)
        o.writeframes(frames)
    return start, end


def recipes():
    treats = json.load(open(TREATMENTS))["obscura_grind"]["treatments"]
    starts = windows(len(treats))
    out = []
    for i, t in enumerate(treats, 1):
        out.append({"tick": i, "amc": t["amc_tokens"], "feed_ms": t["feed_ms"], "start_ms": starts[i - 1]})
    return out


def render_one(gk, r, tmp):
    feed = os.path.join(tmp, "feed.wav")
    start, end = cut_feed(r["start_ms"], r["feed_ms"], feed)
    outdir = os.path.join(tmp, "out") + "/"
    os.makedirs(outdir)
    proc = subprocess.run([gk, feed, outdir, "amc", *r["amc"]],
                          stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900)
    if proc.returncode != 0:
        raise RuntimeError(f"tick {r['tick']}: gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
    wavs = [f for f in os.listdir(outdir) if f.endswith("_rw.wav")]
    if len(wavs) != 1:
        raise RuntimeError(f"tick {r['tick']}: expected one *_rw.wav, found {len(wavs)}")
    return {"start_ms": start, "end_ms": end, "feed_sha256": sha256(feed),
            "sha256": sha256(os.path.join(outdir, wavs[0]))}


def check_primary():
    if not os.path.exists(PRIMARY) or sha256(PRIMARY) != PRIMARY_SHA256:
        raise RuntimeError(f"primary {PRIMARY} is missing or not the expected input")


def write_from(root):
    check_primary()
    out = {"primary_sha256": PRIMARY_SHA256, "recipes": []}
    for r in recipes():
        d = os.path.join(root, str(r["tick"]))
        wavs = [f for f in os.listdir(d) if f.endswith("_rw.wav")] if os.path.isdir(d) else []
        if len(wavs) != 1:
            print(f"error: tick {r['tick']}: expected one *_rw.wav in {d}, found {len(wavs)}", file=sys.stderr)
            return 1
        with tempfile.TemporaryDirectory(prefix="obscura-pin-") as tmp:
            feed = os.path.join(tmp, "feed.wav")
            start, end = cut_feed(r["start_ms"], r["feed_ms"], feed)
            out["recipes"].append({"tick": r["tick"], "amc": r["amc"], "start_ms": start, "end_ms": end,
                                   "feed_sha256": sha256(feed), "sha256": sha256(os.path.join(d, wavs[0]))})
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
        check_primary()
        golden = {r["tick"]: r for r in json.load(open(GOLDEN))["recipes"]}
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
            with tempfile.TemporaryDirectory(prefix="obscura-pin-") as tmp:
                got = render_one(args.gk, r, tmp)
            if got["feed_sha256"] != want["feed_sha256"]:
                raise RuntimeError(f"tick {r['tick']}: feed cut differs from the golden")
            same = got["sha256"] == want["sha256"]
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
