"""Stereo library-mixer golden (oracle, parity row 93): `m lib` on a stereo source, `lib sim`, seed 0.

Source:  tests/reference/cut_fixture_stereo_22050.wav (stereo, 22050 Hz)
Command: amc l 120 m lib lk 6 env 0 seed 0 lib sim        (beats: the same grid path as band_list_golden)
Covers:  the full int16 render (zlib, base64), frames, channels, the first HEAD frames per channel, the
         Python output filename (cutter `_save_mix`), and the feature cluster labels from the lib mixer's
         debug path. The debug render must equal the captured render sample for sample, or the generator
         stops: that proves the labels describe the bytes it stores.

Generate:  PYTHONPATH=. .venv/bin/python tests/reference/make_lib_stereo_reference.py
Compare:   Rust side reads the golden as a test input (see crates/gk-cli/tests); nothing here is loosened.
Tolerance: TOLERANCES.md, "Band list on q, poly, lib" (|diff| <= 4 LSB per sample; labels exact; frames and
           channels exact; filename exact).
"""
import array
import base64
import hashlib
import json
import os
import sys
import tempfile
import zlib

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SRC = "tests/reference/cut_fixture_stereo_22050.wav"
GOLDEN = os.path.join(ROOT, "tests", "reference", "lib_stereo_golden.json")
CMD = "amc l 120 m lib lk 6 env 0 seed 0 lib sim"
HEAD = 256


def pack(samples):
    return base64.b64encode(zlib.compress(samples.tobytes(), 9)).decode()


def main():
    from automixer.mixers.library_mixer import LibraryAutoMixer
    from automixer.runner import AutoMixerRunner
    from cutter.sample_cut_tool import SampleCutter, normalize_loudness

    with tempfile.TemporaryDirectory() as dest:
        cutter = SampleCutter(os.path.join(ROOT, SRC), dest)
        if not cutter.config_automix(CMD):
            raise SystemExit(f"Python refused {CMD}")
        captured = {}
        original_save = cutter._save_mix

        def capture(mix):
            captured["mix"] = mix
            original_save(mix)

        cutter._save_mix = capture
        cutter.automix("amc")
        mix = captured["mix"]
        written = sorted(os.listdir(dest))

        # The same config through the mixer's debug path: labels, and the raw render must match the capture.
        out, dbg = LibraryAutoMixer().mix(cutter.auto_mixer_config, return_debug=True)
        if array.array("h", out.get_array_of_samples()) != array.array("h", mix.get_array_of_samples()):
            raise SystemExit("debug render differs from captured render; labels do not describe the bytes")
        labels = [int(x) for x in dbg["labels"]]
        # _save_mix levels the mix before writing it; the golden is the written (leveled) audio, as in
        # make_band_list_reference.py.
        mix = normalize_loudness(mix)
        raw = array.array("h", mix.get_array_of_samples())
        if not any(raw):
            raise SystemExit("silent render, no golden")

    # Frame-level check: deinterleave the golden so head samples read per channel.
    ch = int(mix.channels)
    frames = int(mix.frame_count())
    per_channel = [raw[c::ch] for c in range(ch)]
    head = {f"ch{c}": list(per_channel[c][:HEAD]) for c in range(ch)}

    golden = {
        "source": SRC,
        "amc": CMD,
        "output_filename_pattern": written,
        "frames": frames,
        "rate": int(mix.frame_rate),
        "channels": ch,
        "sha256_interleaved_i16": hashlib.sha256(raw.tobytes()).hexdigest(),
        "head_frames": HEAD,
        "head_i16": head,
        "i16_zlib_b64": pack(raw),
        "lib": {
            "n_grains": int(dbg["n_grains"]),
            "n_clusters": int(dbg["n_clusters"]),
            "policy": dbg["policy"],
            # Python detects 0 beats on this clip and floors the grid to two slots (beat_grid_floor).
            "grain_positions_ms": [int(p) for p in dbg["positions"]],
            "sequence": [int(s) for s in dbg["sequence"]],
            "degraded": bool(dbg["degraded"]),
            "labels": labels,
        },
    }
    with open(GOLDEN, "w") as f:
        json.dump(golden, f, indent=1)
        f.write("\n")
    print("wrote", GOLDEN, "frames", frames, "channels", ch, "file", written,
          "clusters", dbg["n_clusters"], "grains", dbg["n_grains"])


def compare(wav_path):
    """Compare a Rust render (WAV) with the golden. Exit 0 GREEN, 2 RED. Labels are a Python-side check."""
    import wave
    golden = json.load(open(GOLDEN))
    with wave.open(wav_path, "rb") as w:
        shape = (w.getnframes(), w.getframerate(), w.getnchannels(), w.getsampwidth())
        got = array.array("h", w.readframes(shape[0])) if shape[3] == 2 else array.array("h")
    want = array.array("h", zlib.decompress(base64.b64decode(golden["i16_zlib_b64"])))
    want_shape = (golden["frames"], golden["rate"], golden["channels"], 2)
    if shape != want_shape:
        print(f"RED shape {shape} vs {want_shape}")
        return 2
    diffs = [abs(a - b) for a, b in zip(got, want)]
    over = sum(d > 4 for d in diffs)
    print(f"{'RED' if over else 'GREEN'} stereo lib: max diff {max(diffs)} LSB, {over}/{len(diffs)} over 4 LSB")
    return 2 if over else 0


if __name__ == "__main__":
    if sys.argv[1:2] == ["--compare"]:
        sys.exit(compare(os.path.abspath(sys.argv[2])))
    main()
