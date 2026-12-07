"""cutter `cut` golden (oracle): Python `cutter/sample_cut_tool.py` `SampleCutter._cut_track` (no adjust, no
autocut, no -a). Asked for by porter (cutter seam 9: `cut`). Owned by oracle; nothing here is regenerated to match
a Rust result.

    .venv/bin/python -I tests/reference/make_cutter_cut_reference.py

Needs pydub (the project venv). The fixture is written deterministically by this script if missing:
tests/reference/cut_fixture_stereo_22050.wav (16-bit stereo, 22050 Hz, 1000 ms, sines plus a fixed LCG noise
floor, so no sample is trivial). Exports go to a temporary directory; `stdout` records the exact `print` output
with the destination directory replaced by the literal `{dest}`.

Writes tests/reference/cutter_cut_golden.json: a list of cases. Each case has
    input:   {"source": <file name the audio was loaded as>, "begin": <value>, "length": <value>}
    output:  {"filename": <exported file name>, "stdout": <print text with {dest}>,
              "channels", "sample_rate", "sample_width", "frames", "samples" (int16, interleaved),
              "error": null | <exception class name>}
Tolerance: exact equality of every field. Never regenerate to match a Rust result.
"""
import json
import math
import os
import struct
import sys
import tempfile
import wave
import io
import contextlib

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)

from pydub import AudioSegment  # noqa: E402
from cutter.sample_cut_tool import SampleCutter  # noqa: E402

FIXTURE = os.path.join(ROOT, "tests", "reference", "cut_fixture_stereo_22050.wav")
OUT = os.path.join(ROOT, "tests", "reference", "cutter_cut_golden.json")
SR = 22050
MS = 1000
CH = 2


def write_fixture(path):
    n = SR * MS // 1000
    lcg = 12345
    frames = bytearray()
    for i in range(n):
        t = i / SR
        lcg = (1103515245 * lcg + 12345) & 0x7FFFFFFF
        noise = (lcg >> 16) % 601 - 300
        left = 9000 * math.sin(2 * math.pi * 440 * t) + 2000 * math.sin(2 * math.pi * 3100 * t) + noise
        right = 7000 * math.sin(2 * math.pi * 523 * t + 0.5) - 1500 * math.sin(2 * math.pi * 97 * t) - noise
        for v in (left, right):
            frames += struct.pack("<h", max(-32768, min(32767, int(round(v)))))
    with wave.open(path, "wb") as w:
        w.setnchannels(CH)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(bytes(frames))


def decode(path):
    with wave.open(path, "rb") as w:
        ch, sw, sr, nf = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        raw = w.readframes(nf)
    samples = list(struct.unpack("<%dh" % (len(raw) // 2), raw))
    return {"channels": ch, "sample_width": sw, "sample_rate": sr, "frames": nf, "samples": samples}


def run_case(src_name, begin, length, scratch, fixture_bytes_path):
    src_path = os.path.join(scratch, src_name)
    with open(fixture_bytes_path, "rb") as f, open(src_path, "wb") as g:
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
            cutter._cut_track(begin, length)
        except Exception as e:  # recorded, not hidden: the class name is the golden
            error = type(e).__name__
    stdout = buf.getvalue().replace(dest, "{dest}")
    files = sorted(os.listdir(dest))
    out = {"filename": files[0] if files else None, "stdout": stdout, "error": error}
    if files:
        out.update(decode(os.path.join(dest, files[0])))
    return {"input": {"source": src_name, "begin": begin, "length": length}, "output": out}


CASES = [
    ("fixture.wav", 0, 240),
    ("fixture.wav", 100, 240),
    ("fixture.wav", 100, 240.0),
    ("fixture.wav", 500.0, 300),
    ("fixture.wav", 0, 1000),
    ("fixture.wav", 900, 240),          # slice past the end: truncated to 100 ms
    ("fixture.wav", 1200, 240),         # starts past the end
    ("my.song.wav", 0, 240),            # stem is the part before the first dot: "my"
    ("my.song.wav", 37, 90.5),
]


def main():
    if not os.path.exists(FIXTURE):
        write_fixture(FIXTURE)
    scratch = tempfile.mkdtemp(prefix="cutcase_")
    cases = [run_case(src, b, l, scratch, FIXTURE) for src, b, l in CASES]
    golden = {
        "fixture": "tests/reference/cut_fixture_stereo_22050.wav",
        "cases": cases,
    }
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(golden, f, indent=1, ensure_ascii=True)
        f.write("\n")
    for c in cases:
        o = c["output"]
        print(c["input"], o["filename"], o["error"], o.get("frames"), o["stdout"].strip())
    print("wrote", OUT)


if __name__ == "__main__":
    main()
