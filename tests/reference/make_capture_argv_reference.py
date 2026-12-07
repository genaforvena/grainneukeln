"""Capture command-line golden (oracle): Python `capture/mic.py` argv builders, device parsing, probe.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_capture_argv_reference.py

Records, for fixed inputs: the argv each recorder rung builds (pw-record, parecord, arecord, ffmpeg)
with a device and without one, at 44100 Hz mono and 16000 Hz stereo; the BACKENDS ladder order and
the exclusive flag wording; list_devices() and default_device() over a FIXED pactl transcript passed
through an injected runner (monitor detection); and the preflight constants. No audio device, no
subprocess: the runner is a fake and shutil.which is pinned to a fixed table, so the result does not
depend on the host's installed recorders. Writes tests/reference/capture_argv_golden.json.
Tolerance: exact equality of every field. Never regenerate to match a Rust result.
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
import capture.mic as mic  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "capture_argv_golden.json")
PATH = "/tmp/take.wav"

PACTL = (
    "0\talsa_output.pci-0000_00_1f.3.analog-stereo.monitor\tmodule-alsa-card.c\ts16le 2ch 44100Hz\tRUNNING\n"
    "1\talsa_input.pci-0000_2d_00.4.analog-stereo\tmodule-alsa-card.c\ts16le 2ch 44100Hz\tSUSPENDED\n"
    "2\talsa_input.usb-camera.analog-mono\tmodule-alsa-card.c\ts16le 1ch 16000Hz\tIDLE\n"
)


def fake_runner(argv):
    if argv[:3] == ["pactl", "list", "short"] and argv[3:] == ["sources"]:
        return 0, PACTL, ""
    return 1, "", "unexpected"


def main():
    out = {"generator": "tests/reference/make_capture_argv_reference.py",
           "command": ".venv/bin/python -I tests/reference/make_capture_argv_reference.py",
           "tolerance": "exact equality of every field"}
    out["ladder"] = [{"name": n, "binary": b, "why": w} for n, b, _f, w in mic.BACKENDS]

    argv = {}
    for name, binary, builder, _why in mic.BACKENDS:
        for label, dev, rate, ch in (("device_44100_mono", "alsa_input.usb-camera.analog-mono",
                                      44100, 1),
                                     ("nodevice_16000_stereo", None, 16000, 2)):
            argv[f"{name}/{label}"] = builder(binary, PATH, dev, rate, ch)
    out["argv"] = argv

    # list_devices / default_device over the fixed transcript. shutil.which pinned so pactl exists.
    real_which = mic.shutil.which
    mic.shutil.which = lambda b: f"/usr/bin/{b}" if b == "pactl" else None
    try:
        out["list_devices"] = mic.list_devices(runner=fake_runner)
        out["default_device"] = mic.default_device(runner=fake_runner)
        out["list_devices_pactl_failed"] = mic.list_devices(runner=lambda a: (1, "", "x"))
    finally:
        mic.shutil.which = real_which
    mic.shutil.which = lambda b: None  # no pactl on PATH: nothing listed, no default
    try:
        out["default_device_no_pactl"] = mic.default_device(runner=fake_runner)
    finally:
        mic.shutil.which = real_which

    out["preflight"] = {"peak_floor": mic.PREFLIGHT_PEAK_FLOOR,
                        "seconds": mic.PREFLIGHT_SECONDS}

    with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(out, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
