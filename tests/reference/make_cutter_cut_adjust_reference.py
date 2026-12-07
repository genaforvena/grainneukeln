"""cutter `cut -a` golden (oracle): Python `SampleCutter._cut_track(begin, length, adjust_cut_position=True)`, which
runs `_adjust_cut_position` (threshold 0.05) before the slice. Owned by oracle; never regenerated to match a Rust result.

    .venv/bin/python -I tests/reference/make_cutter_cut_adjust_reference.py

Reuses the fixture, `run`-style harness and `decode` from make_cutter_cut_reference.py (same fixture bytes, same
exact-equality fields). Writes tests/reference/cutter_cut_adjust_golden.json. Each case records the printed stdout
(the `Adjusted cut position ...` line when the position moves, then `Saved ...`), the exported file name, and the
decoded int16 samples. Exact equality on every field.
"""
import contextlib
import io
import json
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, ROOT)

from pydub import AudioSegment  # noqa: E402
from cutter.sample_cut_tool import SampleCutter  # noqa: E402
import make_cutter_cut_reference as base  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "cutter_cut_adjust_golden.json")
SPIKE_FIXTURE = os.path.join(ROOT, "tests", "reference", "cut_fixture_spikes_stereo_22050.wav")
SPIKES = (3000, 15000)  # frame indices of the spikes (left and right channel both set)


def write_spike_fixture(path):
    """Silence with two left-channel spikes (right stays 0, so each spike is one strict interleaved maximum). Silence has no strict local maxima, so the only maxima are the spikes and
    `_adjust_cut_position` must move the cut toward them when they are far from the middle of the slice."""
    import struct
    import wave
    n = base.SR * base.MS // 1000
    frames = bytearray()
    for i in range(n):
        v = 20000 if i in SPIKES else 0
        frames += struct.pack("<hh", v, 0)
    with wave.open(path, "wb") as w:
        w.setnchannels(base.CH)
        w.setsampwidth(2)
        w.setframerate(base.SR)
        w.writeframes(bytes(frames))


def run_case(src_name, begin, length, scratch, fixture_path):
    src_path = os.path.join(scratch, src_name)
    with open(fixture_path, "rb") as f, open(src_path, "wb") as g:
        g.write(f.read())
    dest = os.path.join(scratch, "out")
    os.makedirs(dest, exist_ok=True)
    for f in os.listdir(dest):
        os.remove(os.path.join(dest, f))

    cutter = SampleCutter.__new__(SampleCutter)
    cutter.audio_file_path = src_path
    cutter.audio = AudioSegment.from_wav(src_path)
    cutter.destination_path = dest

    buf = io.StringIO()
    error = None
    with contextlib.redirect_stdout(buf):
        try:
            cutter._cut_track(begin, length, True)
        except Exception as e:  # recorded, not hidden
            error = type(e).__name__
    stdout = buf.getvalue().replace(dest, "{dest}")
    files = sorted(os.listdir(dest))
    out = {"filename": files[0] if files else None, "stdout": stdout, "error": error}
    if files:
        out.update(base.decode(os.path.join(dest, files[0])))
    return {"input": {"source": src_name, "begin": begin, "length": length, "adjust": True,
                      "fixture": os.path.basename(fixture_path)},
            "output": out}


# (source name, begin, length): the source name is the stem source; the fixture is chosen per case below.
CASES = [
    ("fixture.wav", 100, 240, "fixture"),
    ("fixture.wav", 100, 240.0, "fixture"),
    ("fixture.wav", 400, 300, "fixture"),
    ("fixture.wav", 0, 240, "fixture"),
    ("fixture.wav", 700, 250, "fixture"),
    ("fixture.wav", 900, 240, "fixture"),   # slice past the end
    ("my.song.wav", 37, 90.5, "fixture"),
    ("spikes.wav", 0, 240, "spikes"),
    ("spikes.wav", 100, 240, "spikes"),
    ("spikes.wav", 0, 900, "spikes"),
    ("spikes.wav", 300, 400.0, "spikes"),
    ("spikes.wav", 500, 100, "spikes"),
]


def main():
    if not os.path.exists(base.FIXTURE):
        base.write_fixture(base.FIXTURE)
    if not os.path.exists(SPIKE_FIXTURE):
        write_spike_fixture(SPIKE_FIXTURE)
    scratch = tempfile.mkdtemp(prefix="cutadj_")
    fixtures = {"fixture": base.FIXTURE, "spikes": SPIKE_FIXTURE}
    cases = [run_case(s, b, l, scratch, fixtures[k]) for s, b, l, k in CASES]
    golden = {
        "fixtures": {"fixture": "tests/reference/cut_fixture_stereo_22050.wav",
                     "spikes": "tests/reference/cut_fixture_spikes_stereo_22050.wav"},
        "cases": cases,
    }
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=1, ensure_ascii=True)
        f.write("\n")
    for c in cases:
        o = c["output"]
        print(c["input"], o["filename"], o["error"], o.get("frames"), o["stdout"].strip().replace("\n", " | "))
    print("wrote", OUT)


if __name__ == "__main__":
    main()
