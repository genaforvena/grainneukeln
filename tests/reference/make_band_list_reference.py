"""Band-list golden (oracle, parity row 34): `c 0,0;1000,15000` on `m q`, `m poly`, `m lib`, F1, seed 0.

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_band_list_reference.py
Compare:   PYTHONPATH=. .venv/bin/python tests/reference/make_band_list_reference.py --compare <rust-cli>
Add `--stretch` to either for the `s`/`ss` cases (band_list_stretch_golden.json).
The golden stores the whole Python render (int16, zlib, base64). Tolerances: TOLERANCES.md, "Band list on q,
poly, lib". Compare exit: 0 all GREEN, 2 any RED.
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
SRC = "tests/reference/m1/m1_F1_canonical.wav"
GOLDEN = os.path.join(ROOT, "tests", "reference", "band_list_golden.json")
BANDS = "c 0,0;1000,15000 seed 0"
CASES = {
    "q_env0": f"amc l 250 m q ek 3 en 8 {BANDS} env 0",
    "q_env8": f"amc l 250 m q ek 3 en 8 {BANDS} env 8",
    "poly_env0": f"amc m poly {BANDS} env 0",
    "lib_env0": f"amc l 120 m lib lk 6 {BANDS} env 0",
    "lib_env8": f"amc l 120 m lib lk 6 {BANDS} env 8",
}


# `s`/`ss` cases (Uxn rows 34-37), selected with `--stretch`. A fresh Python process's first tempo change
# consumes global `random` state, so a warm-up tempo change is made before these renders are seeded.
STRETCH = {
    "q_ss": f"amc l 250 m q ek 3 en 8 ss 0.6 {BANDS} env 0",
    "poly_ss": f"amc m poly ss 0.6 {BANDS} env 0",
    "lib_ss": f"amc l 120 m lib lk 6 ss 0.6 {BANDS} env 0",
    "q_s": f"amc l 250 m q ek 3 en 8 s 1.3 {BANDS} env 0",
    "poly_s": f"amc m poly s 1.3 {BANDS} env 0",
    "lib_s": f"amc l 120 m lib lk 6 s 1.3 {BANDS} env 0",
}
if "--stretch" in sys.argv:
    sys.argv.remove("--stretch")
    CASES = STRETCH
    GOLDEN = os.path.join(ROOT, "tests", "reference", "band_list_stretch_golden.json")


def pack(samples):
    return base64.b64encode(zlib.compress(samples.tobytes(), 9)).decode()


def unpack(text):
    return array.array("h", zlib.decompress(base64.b64decode(text)))


def generate():
    from automixer.runner import AutoMixerRunner
    from cutter.sample_cut_tool import SampleCutter, normalize_loudness

    if CASES is STRETCH:
        from automixer.effects.change_tempo import change_audioseg_tempo
        from pydub import AudioSegment
        change_audioseg_tempo(AudioSegment.from_wav(os.path.join(ROOT, SRC))[:250], 0.6)

    cases = {}
    with tempfile.TemporaryDirectory() as dest:
        for name, cmd in CASES.items():
            cutter = SampleCutter(os.path.join(ROOT, SRC), dest)
            if not cutter.config_automix(cmd):
                raise SystemExit(f"{name}: Python refused {cmd}")
            # _save_mix levels every mix before writing it; the golden is the written audio.
            mix = normalize_loudness(AutoMixerRunner().run(cutter.auto_mixer_config))
            samples = array.array("h", mix.get_array_of_samples())
            if not any(samples):
                raise SystemExit(f"{name}: silent render, no golden")
            cases[name] = {"amc": cmd, "frames": int(mix.frame_count()), "rate": mix.frame_rate,
                           "channels": mix.channels, "i16_zlib_b64": pack(samples)}
    with open(GOLDEN, "w") as f:
        json.dump({"source": SRC, "cases": cases}, f, indent=1)
        f.write("\n")
    print("wrote", {k: v["frames"] for k, v in cases.items()})


def compare(cli):
    golden = json.load(open(GOLDEN))
    red = 0
    for name, g in golden["cases"].items():
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "out.wav")
            proc = subprocess.run([cli, os.path.join(ROOT, golden["source"]), out, g["amc"]],
                                  cwd=tmp, capture_output=True, text=True, timeout=300)
            if proc.returncode or not os.path.isfile(out):
                print(f"{name:10s} RED exit {proc.returncode}: {proc.stderr.strip()[-200:]}")
                red += 1
                continue
            with wave.open(out, "rb") as w:
                shape = (w.getnframes(), w.getframerate(), w.getnchannels(), w.getsampwidth())
                got = array.array("h", w.readframes(shape[0])) if shape[3] == 2 else array.array("h")
        want = unpack(g["i16_zlib_b64"])
        want_shape = (g["frames"], g["rate"], g["channels"], 2)
        if shape != want_shape:
            print(f"{name:10s} RED shape {shape} vs {want_shape}")
            red += 1
            continue
        diffs = [abs(a - b) for a, b in zip(got, want)]
        over = sum(d > 4 for d in diffs)
        print(f"{name:10s} {'RED' if over else 'GREEN'} max diff {max(diffs)}, {over}/{len(diffs)} over 4 LSB")
        red += bool(over)
    return 2 if red else 0


if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(compare(os.path.abspath(sys.argv[2])))
    generate()
