#!/usr/bin/env python3
"""Render pin for the 75 Sasha grind recipes (3 scripts x 25) on their real masters (no behaviour change).

The scripts (removed with the Python at ba13e5e) slice the master into 25 windows of 95 s spread
evenly over it (`s = i * (DUR - SLEN) / (N - 1)`, integer arithmetic) and render each slice with
its amc line. This pin repeats that exactly: same slice, same amc tokens, and records the sha256
of the master and of the `*_rw.wav` the pinned gk writes. Any later gk must produce the same bytes.

The masters are host-local (outside the repo): a missing master is a failed observation for that
script, not a pass. Tolerance: none. A differing recipe is a behaviour change; do not edit the
golden to pass.

Usage:
  python3 -I tests/sasha_render_pin_check.py --gk PATH [--only SCRIPT:INDEX]   # exit 0 all equal, 2 any differ, 1 error
  python3 -I tests/sasha_render_pin_check.py --gk PATH --record [--only SCRIPT:INDEX]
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
GOLDEN = os.path.join(REPO, "tests", "reference", "sasha_grind_render_golden.json")
PRESETS = os.path.join(REPO, "tests", "reference", "sasha_grind_presets_golden.json")

# script key -> (master path, DUR seconds used by the script, SLEN, N)
SCRIPTS = {
    "sasha_vnov_grind": ("~/.mesh/inbox/Саша - Вновь и вновь_Master.wav", 282, 95, 25),
    "sasha_vnov_c_grind": ("~/.mesh/inbox/Саша - Вновь и вновь_Master.wav", 282, 95, 25),
    "sasha_dontbesad_grind": ("~/.mesh/tg-inbox/1842929-_____-_Dont_be_sad__Master.wav", 372, 95, 25),
}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def slice_file(master, i, dur, slen, n, tmp):
    start = i * (dur - slen) // (n - 1)
    out = os.path.join(tmp, f"slice_{i:02d}.wav")
    proc = subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-ss", str(start), "-t", str(slen), "-i", master, out],
        stdin=subprocess.DEVNULL, capture_output=True, text=True,
    )
    if proc.returncode != 0 or not os.path.exists(out):
        raise RuntimeError(f"slice {i} of {master}: ffmpeg exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
    return out


def render(gk, master, i, dur, slen, n, tokens):
    with tempfile.TemporaryDirectory(prefix="sasha-pin-") as tmp:
        sl = slice_file(master, i, dur, slen, n, tmp)
        outdir = os.path.join(tmp, "out")
        os.makedirs(outdir)
        proc = subprocess.run(
            [gk, sl, outdir + "/", "amc", *tokens],
            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=900,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"{i}: gk exit {proc.returncode}: {proc.stderr.strip()[-300:]}")
        wavs = [f for f in os.listdir(outdir) if f.endswith("_rw.wav")]
        if len(wavs) != 1:
            raise RuntimeError(f"{i}: expected one *_rw.wav, found {len(wavs)}")
        return sha256(os.path.join(outdir, wavs[0]))


def item_key(script, index):
    return f"{script}:{index}"


def selected(only):
    if not only:
        return None
    script, _, idx = only.partition(":")
    return script, int(idx)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--gk", required=True)
    ap.add_argument("--only", default=None, help="SCRIPT:INDEX, e.g. sasha_vnov_grind:3")
    ap.add_argument("--record", action="store_true")
    args = ap.parse_args()
    presets = json.load(open(PRESETS))
    want = selected(args.only)
    try:
        if args.record:
            existing = {}
            if os.path.exists(GOLDEN):
                for it in json.load(open(GOLDEN))["items"]:
                    existing[item_key(it["script"], it["index"])] = it
            for script, spec in SCRIPTS.items():
                master = os.path.expanduser(spec[0])
                if not os.path.exists(master):
                    print(f"skip {script}: master {master} is missing", flush=True)
                    continue
                master_sha = sha256(master)
                for i, e in enumerate(presets[script]["entries"]):
                    if want and (script, i) != want:
                        continue
                    key = item_key(script, i)
                    if key in existing and existing[key].get("master_sha256") == master_sha \
                            and existing[key].get("amc_tokens") == e["amc_tokens"]:
                        continue
                    got = render(args.gk, master, i, spec[1], spec[2], spec[3], e["amc_tokens"])
                    existing[key] = {
                        "script": script,
                        "index": i,
                        "master": spec[0],
                        "master_sha256": master_sha,
                        "dur": spec[1],
                        "slen": spec[2],
                        "amc_tokens": e["amc_tokens"],
                        "render_wav_sha256": got,
                    }
                    print(f"recorded {key} {got}", flush=True)
            items = [existing[item_key(s, i)] for s in SCRIPTS for i in range(len(presets[s]["entries"]))
                     if item_key(s, i) in existing]
            out = {
                "what": "Render pin for the 75 Sasha grind recipes (row 236): the master sha256 and the "
                        "sha256 of the *_rw.wav the pinned gk writes for each script's amc line on the "
                        "script's own 95 s slice.",
                "gk": args.gk,
                "slice": "ffmpeg -ss i*(DUR-SLEN)/(N-1) -t SLEN, as the shell's integer arithmetic",
                "not_covered": "mesh-song-verify, the mp3 sidecar, the trim, and the scripts' own shell render",
                "tolerance": "none (sha256 equality); do not edit the golden to pass",
                "items": items,
            }
            with open(GOLDEN, "w") as f:
                json.dump(out, f, indent=1)
                f.write("\n")
            print(f"wrote {GOLDEN}: {len(items)} items")
            return 0
        golden = json.load(open(GOLDEN))
        have = {item_key(it["script"], it["index"]) for it in golden["items"]}
        expected = [item_key(s, i) for s, spec in SCRIPTS.items()
                    if os.path.exists(os.path.expanduser(spec[0]))
                    for i in range(len(presets[s]["entries"]))]
        missing = [k for k in expected if k not in have]
        if want and item_key(*want) not in have:
            print(f"UNKNOWN {item_key(*want)} is not recorded in the pin: use --record --only {item_key(*want)}")
            return 1
        if missing and not want:
            print(f"UNKNOWN partial pin: {len(missing)} of {len(expected)} renderable items are not "
                  f"recorded (first {missing[0]}): use --record, or check one with --only")
            return 1
        differ = []
        for it in golden["items"]:
            if want and (it["script"], it["index"]) != want:
                continue
            master = os.path.expanduser(it["master"])
            if not os.path.exists(master):
                raise RuntimeError(f"{item_key(it['script'], it['index'])}: master {master} is missing")
            if sha256(master) != it["master_sha256"]:
                raise RuntimeError(f"{item_key(it['script'], it['index'])}: master {master} is not the golden's input")
            got = render(args.gk, master, it["index"], it["dur"], it["slen"],
                         SCRIPTS[it["script"]][3], it["amc_tokens"])
            same = got == it["render_wav_sha256"]
            print(("SAME " if same else "DIFF ") + item_key(it["script"], it["index"]))
            if not same:
                differ.append(item_key(it["script"], it["index"]))
    except (RuntimeError, OSError, subprocess.SubprocessError, json.JSONDecodeError) as e:
        print(f"ERROR {e}")
        return 1
    if differ:
        print(f"RED: {len(differ)} recipe(s) differ from the pin: {', '.join(differ)}")
        return 2
    print("GREEN: every checked Sasha recipe renders the pinned bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
