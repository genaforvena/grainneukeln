#!/usr/bin/env python3
"""Parity row 25 probe: --pult-bind ADDR decides the interface the pult listens on.

Starts the Python app and the Rust CLI with an explicit --pult-bind 127.0.0.1 and with the default,
then checks from the kernel's socket table which address each one listens on.

Verdicts per implementation:
  GREEN  the listener is on 127.0.0.1 only and no 0.0.0.0 listener exists for that port
  RED    the listener is on some other address
  UNKNOWN  the binary is missing, the port never opened, or `ss` is unavailable

Usage: python3 -I tests/reference/pult_bind_probe.py <path-to-grainneukeln-cli>
Run from the repository root. Writes only under a fresh temp directory.
"""
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def listeners(port):
    """Return the local addresses listening on PORT according to `ss -ltn`, or None if ss is missing."""
    if shutil.which("ss") is None:
        return None
    out = subprocess.run(["ss", "-ltnH"], capture_output=True, text=True).stdout
    addrs = []
    for line in out.splitlines():
        cols = line.split()
        if len(cols) < 4:
            continue
        local = cols[3]
        if local.endswith(f":{port}"):
            addrs.append(local.rsplit(":", 1)[0].strip("[]"))
    return addrs


def probe(name, argv, expect="127.0.0.1"):
    port = free_port()
    out_dir = tempfile.mkdtemp(prefix="pult-bind-")
    cmd = argv(port, out_dir)
    if cmd is None:
        print(f"UNKNOWN {name}: binary not found")
        return "UNKNOWN"
    proc = subprocess.Popen(cmd, cwd=REPO, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        deadline = time.time() + 15
        opened = False
        while time.time() < deadline and proc.poll() is None:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=0.5):
                    opened = True
                    break
            except OSError:
                time.sleep(0.2)
        if not opened:
            print(f"UNKNOWN {name}: port {port} never opened (exit={proc.poll()})")
            return "UNKNOWN"
        addrs = listeners(port)
        if addrs is None:
            print(f"UNKNOWN {name}: ss not available, cannot read the listen address")
            return "UNKNOWN"
        if addrs and all(a == expect for a in addrs):
            print(f"GREEN {name}: listens on {addrs} only (expected {expect})")
            return "GREEN"
        print(f"RED {name}: listens on {addrs}, expected only {expect}")
        return "RED"
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
        shutil.rmtree(out_dir, ignore_errors=True)


ORACLE_PY = "/mnt/mishe-scratch/grainneukeln/oracle-venv/bin/python"


def python_argv(bind):
    def make(port, out_dir):
        # The oracle venv carries the Python app's dependencies (pydub etc.); the system python may not.
        py = ORACLE_PY if os.path.exists(ORACLE_PY) else sys.executable
        return [py, "main.py", "--pult", str(port)] + bind + [out_dir]
    return make


def rust_argv(binary, bind):
    def make(port, out_dir):
        if not binary or not os.path.exists(binary):
            return None
        return [binary, "--pult", str(port)] + bind + [out_dir]
    return make


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else None
    explicit = ["--pult-bind", "127.0.0.1"]
    default = []  # row 25: the default bind is 0.0.0.0 (LAN phone reachable)
    verdicts = [
        probe("python main.py --pult-bind 127.0.0.1", python_argv(explicit)),
        probe("rust --pult-bind 127.0.0.1", rust_argv(binary, explicit)),
        probe("python main.py (default)", python_argv(default), expect="0.0.0.0"),
        probe("rust (default)", rust_argv(binary, default), expect="0.0.0.0"),
    ]
    if "RED" in verdicts:
        return 2
    if "UNKNOWN" in verdicts:
        return 3
    return 0


if __name__ == "__main__":
    sys.exit(main())
