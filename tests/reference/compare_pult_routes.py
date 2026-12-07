"""Pult HTTP route comparison (oracle): the Rust `--pult` server against pult_routes_golden.json.

Owned by oracle. Starts the Rust CLI as `grainneukeln-cli --pult 0` with GRAINNEUKELN_PULT_TOKEN set to the
golden token, in a temporary working directory (never the operator's session), then issues the same 14
requests that make_pult_routes_reference.py issued against the Python server, and compares every recorded
field with the golden. Exact equality; no field is skipped except the port, which the OS picks.

    python3 -I tests/reference/compare_pult_routes.py [--bin PATH]

Exit 0 GREEN (all cases equal), 1 RED (a field differs or the server did not start), 2 UNKNOWN (no binary).
Tolerance and cases are fixed by the golden; never loosen them to match a Rust result.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
GOLDEN = os.path.join(ROOT, "tests", "reference", "pult_routes_golden.json")
TOKEN = "golden-token-not-secret"


def call(base, method, path, token=TOKEN, body=None, raw=None, query=None):
    url = base + path + (query or "")
    data = None
    headers = {}
    if raw is not None:
        data = raw
        headers["Content-Type"] = "application/json"
    elif body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    if token and query is None:
        headers["X-Pult-Token"] = token
    req = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            status, ctype, text = r.status, r.headers.get("Content-Type"), r.read()
    except urllib.error.HTTPError as e:
        status, ctype, text = e.code, e.headers.get("Content-Type"), e.read()
    rec = {"status": status, "content_type": ctype}
    if ctype and ctype.startswith("application/json"):
        obj = json.loads(text)
        rec["keys"] = sorted(obj.keys()) if isinstance(obj, dict) else None
        if isinstance(obj, dict):
            if "ok" in obj:
                rec["ok"] = obj["ok"]
            if "error" in obj:
                rec["error"] = obj["error"]
            if isinstance(obj.get("state"), dict):
                rec["state_keys"] = sorted(obj["state"].keys())
    else:
        rec["body_bytes_is_html"] = b"<html" in text.lower() or b"<!doctype" in text.lower()
    return rec


def cases(base):
    # Same requests, same order, as make_pult_routes_reference.py main().
    return {
        "GET / (page, no token needed)": call(base, "GET", "/", token=None),
        "GET /api/state no token": call(base, "GET", "/api/state", token=None),
        "GET /api/state bad token": call(base, "GET", "/api/state", token="wrong"),
        "GET /api/state header token": call(base, "GET", "/api/state"),
        "GET /api/state query token": call(base, "GET", "/api/state", query=f"?t={TOKEN}"),
        "GET unknown route": call(base, "GET", "/api/nope"),
        "GET /audio/missing": call(base, "GET", "/audio/missing.wav"),
        "POST /api/record/start no token": call(base, "POST", "/api/record/start", token=None, body={}),
        "POST unknown route": call(base, "POST", "/api/nope", body={}),
        "POST /api/record/stop idle": call(base, "POST", "/api/record/stop", body={}),
        "POST /api/record/cancel idle": call(base, "POST", "/api/record/cancel", body={}),
        "POST /api/amc bad line": call(base, "POST", "/api/amc", body={"line": "zz 1 zz"}),
        "POST /api/amc bad json": call(base, "POST", "/api/amc", raw=b"{not json"),
        "POST /api/run no source": call(base, "POST", "/api/run", body={}),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=os.environ.get(
        "GK_CLI_BIN", "/mnt/mishe-scratch/grainneukeln/target-oracle/debug/grainneukeln-cli"))
    args = ap.parse_args()
    if not os.path.isfile(args.bin):
        print(f"UNKNOWN pult-routes: no binary at {args.bin}")
        return 2
    with open(GOLDEN, encoding="utf-8") as fh:
        golden = json.load(fh)["cases"]
    work = tempfile.mkdtemp(prefix="pult-compare-")
    env = dict(os.environ, GRAINNEUKELN_PULT_TOKEN=TOKEN)
    proc = subprocess.Popen([args.bin, "--pult", "0"], cwd=work, env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        port = None
        deadline = time.time() + 20
        lines = []
        while time.time() < deadline and port is None:
            line = proc.stdout.readline()
            if not line:
                break
            lines.append(line)
            m = re.search(r"http://[^:\s]+:(\d+)", line)
            if m:
                port = int(m.group(1))
        if port is None:
            print("RED pult-routes: server did not print a serving address")
            print("".join(lines))
            return 1
        base = f"http://127.0.0.1:{port}"
        got = cases(base)
    finally:
        proc.terminate()
        proc.wait(timeout=10)

    bad = []
    for name, want in golden.items():
        have = got.get(name)
        if have != want:
            bad.append((name, want, have))
    for name, want, have in bad:
        print(f"DIFF {name}\n  golden: {json.dumps(want, sort_keys=True)}\n  rust:   {json.dumps(have, sort_keys=True)}")
    if bad:
        print(f"RED pult-routes: {len(bad)} of {len(golden)} cases differ")
        return 1
    print(f"GREEN pult-routes: {len(golden)} of {len(golden)} cases equal the Python golden")
    return 0


if __name__ == "__main__":
    sys.exit(main())
