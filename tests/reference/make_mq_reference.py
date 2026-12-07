"""Golden for `amc m q seed 0` on F1 and F3 (oracle, parity row for the q mixer).

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_mq_reference.py
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_mq_reference.py --compare <rust-cli>
The golden stores the levelled Python export (`normalize_loudness`, as `_save_mix` writes it), int16, zlib, base64.
Bounds: TOLERANCES.md, "`amc m q seed 0` on F1 and F3". Compare exit: 0 all GREEN, 2 any RED.
"""
import array
import base64
import json
import os
import subprocess
import sys
import tempfile
import wave
import zlib

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
GOLDEN = os.path.join(ROOT, "tests", "reference", "mq_seed0_golden.json")
CASES = {
    "F1": ("tests/reference/m1/m1_F1_canonical.wav", "amc m q seed 0"),
    "F3": ("tests/reference/m1/m1_F3_click90_44k.wav", "amc m q seed 0"),
}


def pack(samples):
    return base64.b64encode(zlib.compress(samples.tobytes(), 9)).decode()


def unpack(text):
    return array.array("h", zlib.decompress(base64.b64decode(text)))


def generate():
    from automixer.runner import AutoMixerRunner
    from cutter.sample_cut_tool import SampleCutter, normalize_loudness

    cases = {}
    with tempfile.TemporaryDirectory() as dest:
        for name, (src, cmd) in CASES.items():
            cutter = SampleCutter(os.path.join(ROOT, src), dest)
            if not cutter.config_automix(cmd):
                raise SystemExit(f"{name}: Python refused {cmd}")
            mix = normalize_loudness(AutoMixerRunner().run(cutter.auto_mixer_config))
            samples = array.array("h", mix.get_array_of_samples())
            if not any(samples):
                raise SystemExit(f"{name}: silent render, no golden")
            cases[name] = {"source": src, "amc": cmd, "frames": int(mix.frame_count()), "rate": mix.frame_rate,
                           "channels": mix.channels, "i16_zlib_b64": pack(samples)}
    with open(GOLDEN, "w") as f:
        json.dump({"cases": cases}, f, indent=1)
        f.write("\n")
    print("wrote", {k: v["frames"] for k, v in cases.items()})


def compare(cli):
    golden = json.load(open(GOLDEN))
    red = 0
    for name, g in golden["cases"].items():
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "out.wav")
            proc = subprocess.run([cli, os.path.join(ROOT, g["source"]), out, g["amc"]],
                                  cwd=tmp, capture_output=True, text=True, timeout=300)
            if proc.returncode or not os.path.isfile(out):
                print(f"{name:4s} RED exit {proc.returncode}: {proc.stderr.strip()[-200:]}")
                red += 1
                continue
            with wave.open(out, "rb") as w:
                shape = (w.getnframes(), w.getframerate(), w.getnchannels(), w.getsampwidth())
                got = array.array("h", w.readframes(shape[0])) if shape[3] == 2 else array.array("h")
        want = unpack(g["i16_zlib_b64"])
        want_shape = (g["frames"], g["rate"], g["channels"], 2)
        if shape != want_shape:
            print(f"{name:4s} RED shape {shape} vs {want_shape}")
            red += 1
            continue
        diffs = [abs(a - b) for a, b in zip(got, want)]
        over = sum(d > 4 for d in diffs)
        print(f"{name:4s} {'RED' if over else 'GREEN'} max diff {max(diffs)}, {over}/{len(diffs)} over 4 LSB")
        red += bool(over)
    return 2 if red else 0


if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(compare(os.path.abspath(sys.argv[2])))
    generate()
