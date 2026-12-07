"""Uxn CLI flag probe (oracle, parity rows 34-38). Owned by oracle.

    python3 -I tests/reference/uxn_flag_probe.py <path/to/grainneukeln-cli>

Runs each Uxn flag on assets/test_audio.mp3 with `amc m rw seed 0 l 250 env 0` into a fresh directory. A flag
the CLI refuses with `UNSUPPORTED` is reported as UNKNOWN (not ported), never GREEN. A flag that renders a WAV
is reported as RUN; comparing that WAV to the Python golden is the row's own check, not done here. Exit 0 only
if every flag renders; exit 2 if a flag errors for any other reason; exit 3 if the flags are still unported
(the expected state today). Read-only on the repository; output goes to a temporary directory.
"""
import os
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SOURCE = os.path.join(ROOT, "assets", "test_audio.mp3")
FLAGS = ["--uxn-ticks 3", "--uxn-stride 2", "--uxn-start 5", "--uxn-feedback", "--uxn-ctrl"]


def main():
    if len(sys.argv) != 2:
        print("usage: uxn_flag_probe.py <grainneukeln-cli>")
        return 2
    cli = os.path.abspath(sys.argv[1])
    unsupported = 0
    errors = 0
    for flag in FLAGS:
        out = tempfile.mkdtemp(prefix="uxn-flag-")
        argv = [cli] + flag.split() + ["--seed", "0", SOURCE, out, "amc m rw seed 0 l 250 env 0"]
        try:
            p = subprocess.run(argv, capture_output=True, text=True, timeout=300)
            text = (p.stdout + p.stderr).strip().splitlines()
            last = text[-1] if text else ""
        except subprocess.TimeoutExpired:
            last, p = "TIMEOUT", None
        if "UNSUPPORTED" in last:
            unsupported += 1
            print(f"UNKNOWN {flag}: {last}")
        elif p is not None and p.returncode == 0 and os.listdir(out):
            print(f"RUN {flag}: wrote {sorted(os.listdir(out))}")
        else:
            errors += 1
            print(f"RED {flag}: exit {p.returncode if p else 'timeout'}: {last}")
    print(f"summary: {len(FLAGS)} flags, {unsupported} unsupported (UNKNOWN), {errors} other")
    if errors:
        return 2
    return 3 if unsupported else 0


if __name__ == "__main__":
    sys.exit(main())
