"""Release smoke check (oracle). Run on each built gk before a release is accepted.

Checks, one verdict line each:
  --help                        exit 0 and the usage text names -e
  render `seed 7 | slice *1 | grid 2 | pick random`
                                exact WAV sha256 vs the lang_mode_pins golden pin

The script pin is the platform-independent row from docs/language.md's mode table
(`crates/gk-cli/tests/lang_mode_pins.rs`, `tests/reference/lang_pin_golden.json`): no phase
vocoder, so exact bytes on every target. A missing pin or a failed render is RED, never GREEN.

Usage (from the repository root, with the venv that has numpy/soundfile if needed):

    python3 -I tests/reference/release_smoke.py <path/to/gk> [work_dir]

Exit: 0 every check GREEN, 2 any check RED, 3 any check UNKNOWN (and none RED).
"""
import hashlib
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCE = os.path.join(HERE, "seam2_click_120bpm_22050.wav")
SCRIPT = "seed 7 | slice *1 | grid 2 | pick random"
WANT_SHA256 = "b88b2a522059c2f15266bac9fdbb2478b3a99896821b58b7a00acd52caad754e"

GREEN, RED, UNKNOWN = "GREEN", "RED", "UNKNOWN"


def report(name, verdict, detail):
    print(f"{verdict} {name}: {detail}")
    return verdict


def check_render(binary, work):
    name = f"render `{SCRIPT}`"
    if not os.path.isfile(SOURCE):
        return report(name, RED, f"fixture missing: {SOURCE}")
    out = os.path.join(work, "o.wav")
    try:
        proc = subprocess.run(
            [binary, "-e", SCRIPT, SOURCE, out],
            capture_output=True, text=True, timeout=600,
        )
    except (subprocess.TimeoutExpired, OSError) as exc:
        return report(name, RED, f"render failed: {exc}")
    if proc.returncode != 0:
        return report(name, RED, f"exit {proc.returncode}: {proc.stderr.strip()[:300]}")
    try:
        with open(out, "rb") as fh:
            got = hashlib.sha256(fh.read()).hexdigest()
    except OSError as exc:
        return report(name, RED, f"no output: {exc}")
    if got == WANT_SHA256:
        return report(name, GREEN, f"sha256 {got} equals the golden pin")
    return report(name, RED, f"sha256 {got} != golden {WANT_SHA256}")


def check_help(binary):
    name = "--help"
    try:
        proc = subprocess.run([binary, "--help"], capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return report(name, RED, f"did not run: {exc}")
    text = proc.stdout + proc.stderr
    if proc.returncode != 0:
        return report(name, RED, f"exit {proc.returncode}")
    if "-e" not in text:
        return report(name, RED, "exit 0 but usage does not name -e")
    return report(name, GREEN, f"exit 0, usage names -e ({len(text)} bytes)")


def main(argv):
    if len(argv) not in (2, 3):
        print("usage: release_smoke.py <gk> [work_dir]")
        return 3
    binary = os.path.abspath(argv[1])
    if not os.access(binary, os.X_OK):
        print(f"RED binary: {binary} is not executable")
        return 2
    work = os.path.abspath(argv[2]) if len(argv) == 3 else tempfile.mkdtemp(prefix="release_smoke_")
    os.makedirs(work, exist_ok=True)

    try:
        subprocess.run([binary, "--help"], capture_output=True, timeout=30)
    except OSError as exc:
        print(f"UNKNOWN binary: this host cannot execute it, nothing was run: {exc}")
        return 3

    verdicts = [check_render(binary, work), check_help(binary)]

    if RED in verdicts:
        return 2
    if UNKNOWN in verdicts:
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
