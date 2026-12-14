#!/usr/bin/env python3
"""Render pin for the 21 ethnic_grind recipes on their real primaries (no behaviour change).

The golden (tests/reference/ethnic_grind_render_golden.json) holds the source clip sha256 and the
WAV sha256 each recipe rendered with a pinned gk. Any later gk must produce the same bytes.
The primaries are host-local (downloads/ is gitignored): a missing primary is a failed observation,
not a pass. Tolerance: none. A differing recipe is a behaviour change; do not edit the golden to pass.

Usage:
  python3 -I tests/ethnic_render_pin_check.py --gk PATH [--only SLUG]   # exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/ethnic_render_pin_check.py --gk PATH --record        # (re)write the golden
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
GOLDEN = os.path.join(REPO, "tests", "reference", "ethnic_grind_render_golden.json")
PRESETS = os.path.join(REPO, "tests", "reference", "ethnic_grind_presets_golden.json")
CLIPS = os.path.join(REPO, "downloads", "ethnic", "clips")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def render(gk, recipe):
    primary = os.path.join(CLIPS, recipe["source"] + ".wav")
    if not os.path.exists(primary):
        raise RuntimeError(f"{recipe['slug']}: primary {primary} is missing")
    with tempfile.TemporaryDirectory(prefix="ethnic-pin-") as tmp:
        proc = subprocess.run(
            [gk, primary, tmp + "/", "amc", *recipe["amc_tokens"]],
            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"{recipe['slug']}: gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
        wavs = [f for f in os.listdir(tmp) if f.endswith("_rw.wav")]
        if len(wavs) != 1:
            raise RuntimeError(f"{recipe['slug']}: expected one *_rw.wav, found {len(wavs)}")
        return sha256(os.path.join(tmp, wavs[0]))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", required=True)
    ap.add_argument("--only", default=None)
    ap.add_argument("--record", action="store_true")
    args = ap.parse_args()
    presets = json.load(open(PRESETS))
    try:
        if args.record:
            items = []
            for r in presets["recipes"]:
                got = render(args.gk, r)
                items.append({
                    "slug": r["slug"],
                    "source": r["source"],
                    "source_sha256": sha256(os.path.join(CLIPS, r["source"] + ".wav")),
                    "amc_tokens": r["amc_tokens"],
                    "render_wav_sha256": got,
                })
                print(f"recorded {r['slug']} {got}", flush=True)
            out = {
                "what": "Render pin for ethnic_grind treatments (21, row 243): the input clip sha256 and "
                        "the sha256 of the *_rw.wav the pinned gk writes for the amc line the shell decides.",
                "gk": os.path.basename(os.path.dirname(os.path.dirname(args.gk))) + " gk " + args.gk,
                "golden_from": "one render per recipe on the pinned gk; djembe-bembe rendered three times "
                               "on the same gk and all three matched before writing",
                "not_covered": "mesh-song-verify and the shell's own render (Python removed at ba13e5e); the mp3 sidecars",
                "tolerance": "none (sha256 equality); do not edit the golden to pass",
                "items": items,
            }
            with open(GOLDEN, "w") as f:
                json.dump(out, f, indent=1)
                f.write("\n")
            print(f"wrote {GOLDEN}: {len(items)} items")
            return 0
        golden = json.load(open(GOLDEN))
        differ = []
        for it in golden["items"]:
            if args.only and it["slug"] != args.only:
                continue
            primary = os.path.join(CLIPS, it["source"] + ".wav")
            if sha256(primary) != it["source_sha256"]:
                raise RuntimeError(f"{it['slug']}: primary {primary} is not the golden's input")
            got = render(args.gk, it)
            same = got == it["render_wav_sha256"]
            print(("SAME " if same else "DIFF ") + it["slug"])
            if not same:
                differ.append(it["slug"])
    except (RuntimeError, OSError, subprocess.SubprocessError, json.JSONDecodeError) as e:
        print(f"ERROR {e}")
        return 1
    if differ:
        print(f"RED: {len(differ)} recipe(s) differ from the pin: {', '.join(differ)}")
        return 2
    print("GREEN: every ethnic recipe renders the pinned bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
