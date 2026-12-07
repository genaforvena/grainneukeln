#!/usr/bin/env python3
"""Check: the Rust batch series writes one file per series value, with the value in its name.

Cuts a 4 s clip from assets/test_audio.mp3 (ffmpeg, into a fresh temp dir) and runs the Rust CLI twice:
  - `amc l 300 w "[2,4]"`                  expects 2 files, names carrying w2 and w4
  - `amc w "[2,4]" s "[0.9,1.1]"`          expects 4 files, one per w x s pair

Checks counts and labels only. It does not compare bytes: the Python reference truncates in process,
so the bytes differ by design. Python's own series test (cutter/test_series_cli.py) is run separately.

Exit status:
  0  both runs wrote the expected counts and labels (GREEN)
  2  a run wrote a wrong count or a name without its label (RED)
  3  undecidable: no ffmpeg, no CLI binary, the clip or the CLI failed to run (UNKNOWN)

Env: GK_CLI overrides the binary path (default: target-oracle debug build, then target/debug).
"""
from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
SOURCE = REPO / "assets" / "test_audio.mp3"


def find_cli() -> Path | None:
    env = os.environ.get("GK_CLI")
    if env:
        p = Path(env)
        return p if p.is_file() else None
    for cand in (
        Path("/mnt/mishe-scratch/grainneukeln/target-oracle/debug/grainneukeln-cli"),
        REPO / "target" / "debug" / "grainneukeln-cli",
    ):
        if cand.is_file():
            return cand
    return None


def run(cmd: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, timeout=600)


def main() -> int:
    if shutil.which("ffmpeg") is None:
        print("UNKNOWN series-counts: ffmpeg not found")
        return 3
    cli = find_cli()
    if cli is None:
        print("UNKNOWN series-counts: no grainneukeln-cli binary (set GK_CLI or build gk-cli)")
        return 3
    if not SOURCE.is_file():
        print(f"UNKNOWN series-counts: missing {SOURCE}")
        return 3

    with tempfile.TemporaryDirectory(prefix="series-counts-") as tmp:
        tmpdir = Path(tmp)
        clip = tmpdir / "clip4s.wav"
        made = run(["ffmpeg", "-v", "error", "-y", "-t", "4", "-i", str(SOURCE), str(clip)])
        if made.returncode != 0 or not clip.is_file():
            print(f"UNKNOWN series-counts: ffmpeg could not cut the clip: {made.stderr.strip()[:200]}")
            return 3

        cases = [
            ("w2,w4 (amc l 300 w [2,4])", ["amc", "l", "300", "w", "[2,4]"], ["w2", "w4"]),
            (
                "w x s (amc w [2,4] s [0.9,1.1])",
                ["amc", "w", "[2,4]", "s", "[0.9,1.1]"],
                ["w2", "w4"],  # each name must carry a w label and an s label; checked below
            ),
        ]
        verdicts = []
        for name, args, labels in cases:
            out = tmpdir / name.split()[0].replace(",", "_").replace("(", "")
            out.mkdir()
            res = run([str(cli), "--seed", "1", str(clip), str(out), *args])
            if res.returncode != 0:
                print(f"UNKNOWN series-counts: CLI failed for {name}: {res.stderr.strip()[:200]}")
                return 3
            files = sorted(p.name for p in out.glob("*.wav"))
            if "w x s" in name:
                expected = 4
                s_labels = ["s0.9", "s1.1"]
                ok = len(files) == expected and all(
                    any(w in f for f in files) for w in labels
                ) and all(any(s in f for f in files) for s in s_labels)
                # one file per pair: each w label appears twice (once per s value)
                ok = ok and all(sum(w in f for f in files) == 2 for w in labels)
            else:
                expected = 2
                ok = len(files) == expected and all(any(w in f for f in files) for w in labels)
            verdicts.append((name, ok, files))

        bad = [v for v in verdicts if not v[1]]
        for name, ok, files in verdicts:
            print(f"{'ok ' if ok else 'BAD'} {name}: {len(files)} file(s) {files}")
        if bad:
            print("RED series-counts: count or label mismatch (see above)")
            return 2
        print("GREEN series-counts: both series runs wrote the expected counts and labels")
        return 0


if __name__ == "__main__":
    sys.exit(main())
