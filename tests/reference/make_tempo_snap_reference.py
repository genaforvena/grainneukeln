"""Generate the tempo-change and snap-to-length golden for the Rust port (seam 6).

Owned by oracle. Run with the repo venv:
  .venv/bin/python tests/reference/make_tempo_snap_reference.py
Writes into tests/reference/tempo_snap/ only:
  - <case>.wav        (16-bit PCM, Python output of the case, same frame rate and channel count as input)
  - manifest.json     (frame counts, sha256 of little-endian int16 samples, parameters, versions)

Python semantics reproduced: automixer/effects/change_tempo.py
  change_audioseg_tempo(seg, speed)   -> librosa phase vocoder at rate=speed, int16 out (2**15-1 grid)
  snap_to_length(seg, target_ms)      -> change_audioseg_tempo to land on target_ms, then trim/pad

Inputs are the committed synthetic 16-bit clips tests/reference/pcm16_mono_44100.wav (mono) and
tests/reference/pcm16_stereo_22050.wav (stereo). No third-party audio.

Cases:
  tempo_<fixture>_speed1.5          change_audioseg_tempo(seg, 1.5)
  snap_<fixture>_x1.3               snap_to_length(seg, round(len_ms * 1.3))
  snap_<fixture>_x0.7               snap_to_length(seg, round(len_ms * 0.7))

Tolerances are fixed in tests/reference/TOLERANCES.md ("Seam 6 - tempo change and snap") BEFORE any
Rust is compared. Never regenerate the golden to make a failing Rust result pass.
"""
import hashlib
import json
import os
import sys

import librosa
import numpy as np
import pydub

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, ROOT)

from automixer.effects.change_tempo import change_audioseg_tempo, snap_to_length  # noqa: E402

OUT = os.path.join(HERE, "tempo_snap")
FIXTURES = {
    "mono44k": os.path.join(HERE, "pcm16_mono_44100.wav"),
    "stereo22k": os.path.join(HERE, "pcm16_stereo_22050.wav"),
}
SPEED = 1.5
SNAP_FACTORS = [1.3, 0.7]


def sha256_i16le(samples):
    return hashlib.sha256(np.ascontiguousarray(samples, dtype="<i2").tobytes()).hexdigest()


def case_record(name, kind, src_name, seg_in, seg_out, params, path):
    samples = np.array(seg_out.get_array_of_samples(), dtype=np.int16)
    frames = len(samples) // seg_out.channels
    pydub_ms = len(seg_out)
    seg_out.export(path, format="wav")
    return {
        "case": name,
        "kind": kind,
        "fixture": src_name,
        "file": os.path.relpath(path, ROOT),
        "frame_rate": seg_out.frame_rate,
        "channels": seg_out.channels,
        "sample_width": seg_out.sample_width,
        "in_frames": len(seg_in.get_array_of_samples()) // seg_in.channels,
        "in_ms": len(seg_in),
        "out_frames": int(frames),
        "out_ms": int(pydub_ms),
        "out_sha256_i16le": sha256_i16le(samples),
        "out_peak_abs": int(np.max(np.abs(samples))) if samples.size else 0,
        "params": params,
    }


def main():
    os.makedirs(OUT, exist_ok=True)
    manifest = {
        "generator": "tests/reference/make_tempo_snap_reference.py",
        "command": ".venv/bin/python tests/reference/make_tempo_snap_reference.py",
        "librosa_version": librosa.__version__,
        "numpy_version": np.__version__,
        "pydub_version": getattr(pydub, "__version__", "unknown"),
        "dtype": "int16",
        "cases": [],
    }
    for fix, path in FIXTURES.items():
        seg = pydub.AudioSegment.from_wav(path)
        assert seg.sample_width == 2, f"{fix} is not 16-bit"
        manifest["cases"].append(
            case_record(f"input_{fix}", "input", fix, seg, seg, {}, path)
        )
        # the input itself is the committed file; record its identity for the Rust side
        manifest["cases"][-1]["file"] = os.path.relpath(path, ROOT)

        t_name = f"tempo_{fix}_speed{SPEED:g}"
        out = change_audioseg_tempo(seg, SPEED, verbose=False)
        manifest["cases"].append(case_record(
            t_name, "tempo", fix, seg, out, {"speed": SPEED},
            os.path.join(OUT, t_name + ".wav")))

        for f in SNAP_FACTORS:
            target = int(round(len(seg) * f))
            out = snap_to_length(seg, target, verbose=False)
            s_name = f"snap_{fix}_x{f:g}"
            manifest["cases"].append(case_record(
                s_name, "snap", fix, seg, out, {"target_ms": target, "factor": f},
                os.path.join(OUT, s_name + ".wav")))

    with open(os.path.join(OUT, "manifest.json"), "w", encoding="utf-8") as fh:
        json.dump(manifest, fh, indent=2, sort_keys=True)
        fh.write("\n")
    for c in manifest["cases"]:
        print(f"{c['case']:32s} ch={c['channels']} rate={c['frame_rate']} "
              f"in={c['in_frames']} out={c['out_frames']} peak={c['out_peak_abs']} "
              f"sha={c['out_sha256_i16le'][:12]}")


if __name__ == "__main__":
    main()
