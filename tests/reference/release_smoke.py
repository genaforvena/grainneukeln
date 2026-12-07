"""Release smoke check (oracle). Run on each built grainneukeln-cli before a release is accepted.

Checks, one verdict line each:
  render F1 `amc m rw l 120 seed 0 env 0`  frame count and rate exact vs m1_golden.json (F1_seed0)
  render F3 `amc m rw l 120 seed 0 env 0`  frame count and rate exact vs m1_golden.json (F3_seed0)
  render F1 / F3 `amc m q seed 0`    UNKNOWN: m1_golden.json has no `amc m q` case; not compared
  --help                        exit 0 and the usage text names --seed
  --tui under a pty             draws the start screen, then ctrl+q quits it within 5 s

Tolerance: EXACT on frame count and frame rate. No sample-level or KS gate here (single seed; the M1
metrics live in compare_m1.py and TOLERANCES.md). A missing golden or a failed render is UNKNOWN or RED,
never GREEN.

Usage (from the repository root, with the venv that has numpy/soundfile if needed):

    python3 -I tests/reference/release_smoke.py <path/to/grainneukeln-cli> [work_dir]

Exit: 0 every check GREEN, 2 any check RED, 3 any check UNKNOWN (and none RED).
"""
import fcntl
import json
import os
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
GOLDEN = os.path.join(HERE, "m1_golden.json")
M1 = os.path.join(HERE, "m1")
FIXTURES = {
    "F1": os.path.join(M1, "m1_F1_canonical.wav"),
    "F3": os.path.join(M1, "m1_F3_click90_44k.wav"),
}
SEED = "0"
SEED_ARG = ["--seed", SEED]
# The M1 golden (m1_golden.json, TOLERANCES.md "Milestone M1") is the Python rw render at sample_length 120,
# band-pass off, no tempo change, env off. Its Rust counterpart is `amc m rw l 120 seed 0 env 0` (frames 74088 on F1,
# checked by oracle 2026-12-07). `env 0` is part of the line: the default env 8 shortens each grain by a frame (F1: 74060).
# Plain `amc` and `amc m rw snap` are different renders and are not compared here.
M1_LINES = {"amc m rw l 120 seed 0 env 0"}


def label_golden_key(label):
    return f"{label}_seed0"

GREEN, RED, UNKNOWN = "GREEN", "RED", "UNKNOWN"


def report(name, verdict, detail):
    print(f"{verdict} {name}: {detail}")
    return verdict


def render(binary, fixture, line, work):
    """Run one amc line on a fixture; return the rendered WAV path or raise RuntimeError."""
    src_dir = os.path.dirname(fixture)
    tag = "_".join(line.split()).replace("/", "_")
    out_dir = os.path.join(work, "out_" + os.path.basename(fixture) + "_" + tag)
    os.makedirs(out_dir, exist_ok=True)
    proc = subprocess.run(
        [binary, *SEED_ARG, fixture, out_dir, line],
        capture_output=True, text=True, timeout=600, cwd=src_dir,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"exit {proc.returncode}: {proc.stderr.strip()[:300]}")
    stem = os.path.splitext(os.path.basename(fixture))[0]
    rendered = os.path.join(out_dir, f"{stem}_rw.wav")
    if not os.path.isfile(rendered):
        raise RuntimeError(f"no output {os.path.basename(rendered)} in {out_dir}")
    return rendered


def check_render(binary, label, line, cases, work):
    name = f"render {label} `{line}`"
    if label_golden_key(label) not in cases or line not in M1_LINES:
        return report(name, UNKNOWN, "no golden for this command in m1_golden.json; not compared")
    try:
        wav = render(binary, FIXTURES[label], line, work)
    except (RuntimeError, subprocess.TimeoutExpired, OSError) as exc:
        return report(name, RED, f"render failed: {exc}")
    with wave.open(wav, "rb") as w:
        frames, rate = w.getnframes(), w.getframerate()
    golden = cases[label_golden_key(label)]
    want_frames, want_rate = golden["fc"], golden["frame_rate"]
    if frames == want_frames and rate == want_rate:
        return report(name, GREEN, f"frames {frames} and rate {rate} Hz equal the golden")
    return report(name, RED, f"frames {frames} (golden {want_frames}), rate {rate} (golden {want_rate})")


def check_help(binary):
    name = "--help"
    try:
        proc = subprocess.run([binary, "--help"], capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return report(name, RED, f"did not run: {exc}")
    text = proc.stdout + proc.stderr
    if proc.returncode != 0:
        return report(name, RED, f"exit {proc.returncode}")
    if "--seed" not in text:
        return report(name, RED, "exit 0 but usage does not name --seed")
    return report(name, GREEN, f"exit 0, usage names --seed ({len(text)} bytes)")


def check_tui(binary):
    name = "--tui under pty (draw, ctrl+q quits)"
    # A binary this host cannot execute must not pass: the pty child's own exec traceback would count as "drawn".
    try:
        subprocess.run([binary, "--help"], capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as exc:
        return report(name, UNKNOWN, f"binary does not run on this host: {exc}")
    env = {"PATH": os.environ.get("PATH", ""), "HOME": os.environ.get("HOME", "/tmp"), "TERM": "xterm-256color"}
    pid, fd = pty.fork()
    if pid == 0:  # child
        os.execve(binary, [binary, "--tui"], env)
    try:
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 160, 0, 0))
    except OSError:
        pass

    def drain(seconds):
        out = b""
        end = time.time() + seconds
        while time.time() < end:
            r, _, _ = select.select([fd], [], [], 0.2)
            if r:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    break
                if not chunk:
                    break
                out += chunk
        return out

    drawn = drain(3)
    os.write(fd, b"\x11")  # ctrl+q
    drain(0.5)
    quit_ok = False
    status = 0
    deadline = time.time() + 5
    while time.time() < deadline:
        done, status = os.waitpid(pid, os.WNOHANG)
        if done:
            quit_ok = True
            break
        time.sleep(0.2)
    if not quit_ok:
        try:
            os.kill(pid, signal.SIGTERM)
            os.waitpid(pid, 0)
        except OSError:
            pass
    try:
        os.close(fd)
    except OSError:
        pass
    if len(drawn) < 200:
        return report(name, RED, f"drew only {len(drawn)} bytes after boot")
    if not quit_ok:
        return report(name, RED, f"drew {len(drawn)} bytes but did not quit on ctrl+q within 5 s")
    if status != 0:
        return report(name, RED, f"drew {len(drawn)} bytes but ended with wait status {status}")
    return report(name, GREEN, f"drew {len(drawn)} bytes, quit on ctrl+q")


def main(argv):
    if len(argv) not in (2, 3):
        print("usage: release_smoke.py <grainneukeln-cli> [work_dir]")
        return 3
    binary = os.path.abspath(argv[1])
    if not os.access(binary, os.X_OK):
        print(f"RED binary: {binary} is not executable")
        return 2
    try:
        with open(GOLDEN, encoding="utf-8") as fh:
            cases = json.load(fh)["cases"]
    except (OSError, ValueError, KeyError) as exc:
        print(f"UNKNOWN golden: cannot read m1_golden.json: {exc}")
        return 3
    work = os.path.abspath(argv[2]) if len(argv) == 3 else tempfile.mkdtemp(prefix="release_smoke_")
    os.makedirs(work, exist_ok=True)

    try:
        subprocess.run([binary, "--help"], capture_output=True, timeout=30)
    except OSError as exc:
        print(f"UNKNOWN binary: this host cannot execute it, nothing was run: {exc}")
        return 3

    verdicts = []
    for label in ("F1", "F3"):
        verdicts.append(check_render(binary, label, "amc m rw l 120 seed 0 env 0", cases, work))
    for label in ("F1", "F3"):
        verdicts.append(check_render(binary, label, "amc m q seed 0", cases, work))
    verdicts.append(check_help(binary))
    verdicts.append(check_tui(binary))

    if RED in verdicts:
        return 2
    if UNKNOWN in verdicts:
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
