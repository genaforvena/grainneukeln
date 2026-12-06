"""Per-grain speed oracle (parity row "Per-grain speed", `ss <rate>`), owned by oracle.

Python semantics: automixer/mixers/default_mixer.py calls slice_source(config, channel, start_ms,
length_ms) once per grain; with sample_speed != 1 each grain is stretched into its slot and the rw plan
fills windows by the stretched length. The golden is the Python grain log (start_ms, length_ms) per
slice_source call, for the M1 rw render of F1 at seed 0, grain length 250 ms.

Usage (repo venv, from the repo root):
  .venv/bin/python -I tests/reference/compare_ss_grains.py <grains_u.txt> <grains_ss2.txt>

Each Rust dump comes from `grainneukeln-cli --seed 0 --dump-grains PATH SRC DIR "amc l 250"` (unity)
and `... "amc l 250 ss 2"`; lines are `window start_ms length_ms`. The comparison is on the
(start_ms, length_ms) sequence, exact, plus the grain count. Frame counts are printed for information
only: rw fills windows by stretched length, so frame count alone cannot show that ss was applied.
Exit 0 GREEN (both sequences equal), 2 RED, 3 UNKNOWN (missing dump or Python render failed).
"""
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, "tests", "reference"))

import pydub  # noqa: E402
from automixer.config import AutoMixerConfig, ChannelConfig  # noqa: E402
from automixer.runner import AutoMixerRunner  # noqa: E402
import make_m1_reference as m  # noqa: E402


def python_render(src, beats, sample_speed):
    m.GRAINS.clear()
    channels = [ChannelConfig(0, 15000, bypass=True)]
    cfg = AutoMixerConfig(src, beats, sample_length=250, mode="rw", sample_speed=sample_speed,
                          speed=1.0, window_divider=4, channels_config=channels, seed=0, env_pct=0)
    out = AutoMixerRunner().run(cfg)
    return list(m.GRAINS), len(out.get_array_of_samples()) // out.channels


def read_dump(path):
    rows = []
    with open(path) as fh:
        for line in fh:
            parts = line.split()
            if len(parts) == 3:
                rows.append((int(parts[1]), int(parts[2])))
    return rows


def main():
    if len(sys.argv) != 3:
        print(__doc__)
        return 3
    unity_path, ss2_path = sys.argv[1], sys.argv[2]
    for p in (unity_path, ss2_path):
        if not os.path.isfile(p):
            print(f"UNKNOWN missing Rust dump: {p}")
            return 3
    from make_m1_reference import _pipeline_beats, M1  # noqa: E402
    src = pydub.AudioSegment.from_file(os.path.join(M1, "m1_F1_canonical.wav"))
    beats = _pipeline_beats(src)
    m._install_grain_recorder()
    red = False
    for label, path, speed in [("unity l250", unity_path, 1.0), ("ss 2 l250", ss2_path, 2.0)]:
        py_grains, py_frames = python_render(src, beats, speed)
        rust = read_dump(path)
        ok = rust == py_grains
        red = red or not ok
        print(f"{label}: python_grains={len(py_grains)} rust_grains={len(rust)} "
              f"python_frames={py_frames} layout_equal={ok} verdict={'GREEN' if ok else 'RED'}")
        if not ok:
            for i, (a, b) in enumerate(zip(py_grains, rust)):
                if a != b:
                    print(f"  first mismatch at grain {i}: python={a} rust={b}")
                    break
    return 2 if red else 0


if __name__ == "__main__":
    sys.exit(main())
