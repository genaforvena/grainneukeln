#!/usr/bin/env python3
"""Reference for the export loudness gain (cutter/sample_cut_tool.py normalize_loudness).

Writes tests/reference/loudness_golden.tsv: one line per case, `case<TAB>gain_db<TAB>int16 samples`
(comma separated). The samples are the exact input the Python saw; gain_db is the gain the Python
actually applied (captured at seg.apply_gain), so the Rust check compares the decision, not a
re-derivation. Signals are fixed formulas (no RNG), mono, 44100 Hz. The Python run also prints the
post-gain RMS and peak, which the Rust side does not model (pydub integer rounding); see the row.

Run: .venv/bin/python tests/reference/make_loudness_reference.py
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))

from pydub import AudioSegment  # noqa: E402

from cutter.sample_cut_tool import normalize_loudness  # noqa: E402

RATE = 44100
N = 882  # 20 ms
OUT = Path(__file__).resolve().parent / "loudness_golden.tsv"


def sine(amp, hz, n=N):
    return [round(32767 * amp * math.sin(2 * math.pi * hz * i / RATE)) for i in range(n)]


def cases():
    yield "quiet_sine_0.01", sine(0.01, 220)
    yield "hot_sine_0.99", sine(0.99, 220)
    yield "mix_two_sines", [a + b for a, b in zip(sine(0.2, 220), sine(0.3, 1234))]
    base = sine(0.02, 330)
    base[N // 2] = 29490  # one spike near 0.9: the peak ceiling decides the gain
    yield "quiet_with_spike", base
    yield "silence", [0] * N
    yield "single_sample_1000", [0] * (N - 1) + [1000]
    yield "full_scale_square", [32767 if (i // 40) % 2 == 0 else -32768 for i in range(N)]


def gain_applied(samples):
    seg = AudioSegment(data=b"".join(int(s).to_bytes(2, "little", signed=True) for s in samples),
                       sample_width=2, frame_rate=RATE, channels=1)
    captured = []
    real = seg.apply_gain

    def spy(gain):
        captured.append(gain)
        return real(gain)

    seg.apply_gain = spy  # instance attribute shadows the method for this call only
    out = normalize_loudness(seg, -16.0, -1.0)
    gain = captured[0] if captured else None
    return gain, out


def main():
    lines = ["# case\tgain_db\tint16_samples"]
    for name, samples in cases():
        gain, out = gain_applied(samples)
        text = "none" if gain is None else repr(float(gain))
        lines.append(f"{name}\t{text}\t{','.join(str(s) for s in samples)}")
        post = "untouched" if gain is None else f"post rms {out.dBFS:.2f} dBFS, peak {out.max_dBFS:.2f} dBFS"
        print(f"{name}: gain_db={text} {post}")
    OUT.write_text("\n".join(lines) + "\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
