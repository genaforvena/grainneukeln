#!/usr/bin/env python3
"""Independent CLI check of `gk lib` against the committed Python reference goldens.

Oracle-owned comparison for the `gk lib` tool (docs/language.md, `gk lib` section). The goldens
under tests/reference/lib_*_golden.json were rendered by the Python library mixer; the m1 cases
use env 0, seed 0, slice 120/250 ms, clusters 6/3, policy similarity/contrast on
m1/m1_F1_canonical.wav; the stereo case uses env 0, seed 0, slice 120 ms, clusters 6, policy
similarity on cut_fixture_stereo_22050.wav. Exact comparison, no tolerance.

The CLI writes the levelled export (Python `_save_mix` -> `normalize_loudness`, target -16 dBFS
RMS, peak ceiling -1 dBFS), so `gk lib`'s WAV is levelled too. The mono goldens were generated
from the raw `AutoMixerRunner.run` render (the Rust raw renderer matches them exactly in
crates/gk-mix/tests/lib_render_goldens.rs, full sha included); their `cli_*` fields are that raw
render levelled by the Python export path (`make_lib_cli_view.py`, raw full sha verified first).
This script compares the CLI output against those `cli_*` fields. The stereo golden is the
levelled CLI output already. An old golden without `cli_*` fields is UNKNOWN, not a pass.

This runs the built CLI (not a library function), so it checks the command line and WAV writer
as well. The internal axis/cluster golden (lib_axes_golden.json) is not reachable from the CLI;
it belongs to the crate-level measurement test.

Usage:
  compare_lib_goldens.py --gk PATH [--only NAME]
Exit: 0 all requested cases PASS, 2 any sample/frame/hash differs, 3 missing gk, missing golden
or unreadable output (UNKNOWN, not a pass).
"""
import argparse
import base64
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import wave
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

# name -> (golden, source, gk lib flags after gk lib SOURCE OUT.wav)
CASES = {
    "lib_similarity_6": (
        "lib_similarity_6_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        ["--seed", "0", "--clusters", "6", "--policy", "similarity", "--slice", "120", "--env", "0"],
    ),
    "lib_similarity_3": (
        "lib_similarity_3_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        ["--seed", "0", "--clusters", "3", "--policy", "similarity", "--slice", "120", "--env", "0"],
    ),
    "lib_similarity_6_l250": (
        "lib_similarity_6_l250_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        ["--seed", "0", "--clusters", "6", "--policy", "similarity", "--slice", "250", "--env", "0"],
    ),
    "lib_contrast_6": (
        "lib_contrast_6_golden.json",
        "tests/reference/m1/m1_F1_canonical.wav",
        ["--seed", "0", "--clusters", "6", "--policy", "contrast", "--slice", "120", "--env", "0"],
    ),
    "lib_stereo": (
        "lib_stereo_golden.json",
        "tests/reference/cut_fixture_stereo_22050.wav",
        ["--seed", "0", "--clusters", "6", "--policy", "similarity", "--slice", "120", "--env", "0"],
    ),
}


def read_wav_i16(path):
    """Return (channels, rate, frames, raw little-endian interleaved i16 bytes)."""
    with wave.open(path, "rb") as w:
        channels, width, rate, frames = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        raw = w.readframes(frames)
    if width != 2:
        raise ValueError(f"WAV sample width is {width}, expected 16-bit PCM")
    if len(raw) != frames * channels * 2:
        raise ValueError(f"WAV has {len(raw)} data bytes, expected {frames * channels * 2}")
    return channels, rate, frames, raw


def check_m1_case(name, golden, channels, rate, frames, raw):
    checks = []
    want_ch = int(golden["channel_count"])
    want_rate = int(golden["frame_rate"])
    want_frames = int(golden["frames"])
    checks.append(("channels", channels == want_ch, f"{channels} != {want_ch}"))
    checks.append(("rate", rate == want_rate, f"{rate} != {want_rate}"))
    checks.append(("frames", frames == want_frames, f"{frames} != {want_frames}"))
    if channels != 1 or rate != want_rate or frames != want_frames:
        return checks
    # Golden cli_* fields are the levelled export (Python _save_mix) of the raw render; the WAV
    # data chunk is int16le samples, the same bytes as the full hash.
    full_sha = hashlib.sha256(raw).hexdigest()
    checks.append(("cli_full_sha256_i16le", full_sha == golden["cli_full_sha256_i16le"],
                   f"{full_sha[:16]} != {golden['cli_full_sha256_i16le'][:16]}"))
    samples = [int.from_bytes(raw[i:i + 2], "little", signed=True) for i in range(0, len(raw), 2)]
    head = samples[:4096]
    head_bytes = b"".join(v.to_bytes(2, "little", signed=True) for v in head)
    head_sha = hashlib.sha256(head_bytes).hexdigest()
    checks.append(("cli_head_sha256_i16le", head_sha == golden["cli_head_sha256_i16le"],
                   f"{head_sha[:16]} != {golden['cli_head_sha256_i16le'][:16]}"))
    checks.append(("cli_head_i16le", head == golden["cli_head_i16le"],
                   next((f"index {i}: {a} != {b}" for i, (a, b) in enumerate(zip(head, golden["cli_head_i16le"])) if a != b), "")))
    stride = samples[::997]
    want_stride = golden["cli_stride997_i16le"]
    checks.append(("cli_stride997_i16le", stride == want_stride,
                   f"len {len(stride)} != {len(want_stride)}" if len(stride) != len(want_stride) else
                   next((f"index {i}: {a} != {b}" for i, (a, b) in enumerate(zip(stride, want_stride)) if a != b), "")))
    tail = samples[-4096:]
    want_tail = golden["cli_tail4096_i16le"]
    checks.append(("cli_tail4096_i16le", tail == want_tail,
                   f"len {len(tail)} != {len(want_tail)}" if len(tail) != len(want_tail) else
                   next((f"index {i}: {a} != {b}" for i, (a, b) in enumerate(zip(tail, want_tail)) if a != b), "")))
    return checks


def check_stereo_case(golden, channels, rate, frames, raw):
    checks = []
    want_ch = int(golden["channels"])
    want_rate = int(golden["rate"])
    want_frames = int(golden["frames"])
    checks.append(("channels", channels == want_ch, f"{channels} != {want_ch}"))
    checks.append(("rate", rate == want_rate, f"{rate} != {want_rate}"))
    checks.append(("frames", frames == want_frames, f"{frames} != {want_frames}"))
    sha = hashlib.sha256(raw).hexdigest()
    checks.append(("sha256_interleaved_i16", sha == golden["sha256_interleaved_i16"],
                   f"{sha[:16]} != {golden['sha256_interleaved_i16'][:16]}"))
    full = zlib.decompress(base64.b64decode(golden["i16_zlib_b64"]))
    checks.append(("full_i16 (zlib payload)", raw == full,
                   f"{len(raw)} bytes, first diff at "
                   f"{next((i for i, (a, b) in enumerate(zip(raw, full)) if a != b), None)}"))
    # head_i16: per-channel first head_frames samples.
    n = int(golden["head_frames"])
    ints = [int.from_bytes(raw[i:i + 2], "little", signed=True) for i in range(0, len(raw), 2)]
    for c in range(want_ch):
        got = ints[c:n * want_ch:want_ch]
        want = golden["head_i16"][f"ch{c}"]
        checks.append((f"head_i16 ch{c}", got == want,
                       next((f"index {i}: {a} != {b}" for i, (a, b) in enumerate(zip(got, want)) if a != b), "")))
    return checks


def run_case(gk, name, golden_file, source, flags, workdir):
    golden_path = os.path.join(HERE, golden_file)
    try:
        golden = json.load(open(golden_path))
    except (OSError, ValueError) as e:
        print(f"UNKNOWN {name}: golden {golden_file}: {e}")
        return "unknown"
    src = os.path.join(ROOT, source)
    if not os.path.exists(src):
        print(f"UNKNOWN {name}: source missing {source}")
        return "unknown"
    out = os.path.join(workdir, f"{name}.wav")
    cmd = [gk, "lib", src, out] + flags
    proc = subprocess.run(cmd, capture_output=True, text=True)
    if proc.returncode != 0:
        print(f"RED {name}: gk lib exited {proc.returncode}: {proc.stderr.strip()[:300]}")
        return "fail"
    try:
        channels, rate, frames, raw = read_wav_i16(out)
    except Exception as e:
        print(f"UNKNOWN {name}: unreadable output {out}: {e}")
        return "unknown"
    if "channel_count" in golden:
        if "cli_full_sha256_i16le" not in golden:
            print(f"UNKNOWN {name}: golden lacks the levelled cli_* fields (run make_lib_cli_view.py)")
            return "unknown"
        checks = check_m1_case(name, golden, channels, rate, frames, raw)
    else:
        checks = check_stereo_case(golden, channels, rate, frames, raw)
    bad = [c for c in checks if not c[1]]
    if bad:
        for key, _, detail in checks:
            print(f"  {name} {key}: {'PASS' if not any(b[0] == key for b in bad) else 'FAIL'}")
        print(f"RED {name}: {len(bad)} of {len(checks)} checks differ: "
              + "; ".join(f"{k} ({d})" for k, _, d in bad))
        return "fail"
    print(f"PASS {name}: {len(checks)} checks exact ({frames} frames, {channels} ch, {rate} Hz)")
    return "pass"


def main(argv):
    ap = argparse.ArgumentParser(description="compare gk lib renders with the Python goldens")
    ap.add_argument("--gk", required=True, help="path to the built gk binary")
    ap.add_argument("--only", action="append", choices=sorted(CASES), help="run only this case (repeatable)")
    args = ap.parse_args(argv[1:])
    if not os.path.isfile(args.gk) or not os.access(args.gk, os.X_OK):
        print(f"UNKNOWN gk binary not executable: {args.gk}")
        return 3
    names = args.only or list(CASES)
    tmp = tempfile.mkdtemp(prefix="gk-lib-golden-", dir=os.environ.get("TMPDIR") or None)
    results = []
    try:
        for name in names:
            golden_file, source, flags = CASES[name]
            results.append(run_case(args.gk, name, golden_file, source, flags, tmp))
    finally:
        for f in os.listdir(tmp):
            try:
                os.unlink(os.path.join(tmp, f))
            except OSError:
                pass
        try:
            os.rmdir(tmp)
        except OSError:
            pass
    if "unknown" in results:
        print("UNKNOWN: at least one case could not be decided")
        return 3
    if "fail" in results:
        print(f"RED: {results.count('fail')} of {len(results)} cases differ")
        return 2
    print(f"GREEN: {len(results)} of {len(results)} cases exact")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
