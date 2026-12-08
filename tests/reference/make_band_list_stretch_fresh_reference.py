"""Fresh-process goldens for the `s`/`ss` band-list cases (oracle, 2026-12-08).

Why this exists: `band_list_stretch_golden.json` (make_band_list_reference.py --stretch) renders every case in ONE
Python process after a warm-up tempo change, so the librosa.effects import word is already spent before the seed.
The release CLI is a fresh process per render, and porter commit e1bceae models that import word (one
getrandbits(32) on the first tempo change after seeding). Against the warm-up golden, q_ss is RED (max diff 32393)
while a fresh-process Python render of the same command matches the CLI (max diff 2, 0/72720; checked 05:22Z).
This golden renders each case in its own fresh Python process with NO warm-up, which is the CLI's situation.
The old golden is kept unchanged; it is not regenerated to match Rust.

Cases and command strings are those of make_band_list_reference.STRETCH. Bounds: 4 LSB, as the band-list goldens
(tests/reference/TOLERANCES.md, "fresh-process stretch goldens"). Golden: band_list_stretch_fresh_golden.json.

Generate (repo root):  PYTHONPATH=. .venv/bin/python tests/reference/make_band_list_stretch_fresh_reference.py
Compare:               PYTHONPATH=. .venv/bin/python tests/reference/make_band_list_stretch_fresh_reference.py --compare <cli>
"""
import array
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import make_band_list_reference as bl  # noqa: E402

GOLDEN = os.path.join(HERE, "band_list_stretch_fresh_golden.json")


def render_one(name):
    """Runs in a fresh process: one case, no warm-up, seeded by the command's own seed 0."""
    from automixer.runner import AutoMixerRunner
    from cutter.sample_cut_tool import SampleCutter, normalize_loudness

    cmd = bl.STRETCH[name]
    with tempfile.TemporaryDirectory() as dest:
        cutter = SampleCutter(os.path.join(bl.ROOT, bl.SRC), dest)
        if not cutter.config_automix(cmd):
            raise SystemExit(f"{name}: Python refused {cmd}")
        mix = normalize_loudness(AutoMixerRunner().run(cutter.auto_mixer_config))
        samples = array.array("h", mix.get_array_of_samples())
        if not any(samples):
            raise SystemExit(f"{name}: silent render")
        return {"amc": cmd, "frames": int(mix.frame_count()), "rate": mix.frame_rate,
                "channels": mix.channels, "i16_zlib_b64": bl.pack(samples)}


def generate():
    cases = {}
    for name in bl.STRETCH:
        out = subprocess.run([sys.executable, os.path.abspath(__file__), "--one", name], cwd=bl.ROOT,
                             capture_output=True, text=True, timeout=900)
        if out.returncode:
            raise SystemExit(f"{name}: fresh process failed: {out.stderr[-400:]}")
        cases[name] = json.loads(out.stdout.strip().splitlines()[-1])
    with open(GOLDEN, "w") as f:
        json.dump({"source": bl.SRC, "cases": cases}, f, indent=1)
        f.write("\n")
    print("wrote", {k: v["frames"] for k, v in cases.items()})


if __name__ == "__main__":
    if sys.argv[1:2] == ["--one"]:
        print(json.dumps(render_one(sys.argv[2])))
    elif sys.argv[1:2] == ["--compare"]:
        bl.GOLDEN = GOLDEN
        sys.exit(bl.compare(os.path.abspath(sys.argv[2])))
    else:
        generate()
