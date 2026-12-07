"""Pult HTTP route golden (oracle): Python `pult/server.py` answered over a REAL socket.

Owned by oracle. Starts the Python pult on 127.0.0.1 with an ephemeral port, a temporary output
directory and a temporary session file (never the operator's session), then records the status
code, content type and the response's contract shape for each case below: which keys exist, the
`ok` flag and the error text where the route refuses. Values that depend on the host or the run
(ports, temp paths, the token, the outputs listing, the snapshot message wording) are not recorded.

    .venv/bin/python -I tests/reference/make_pult_routes_reference.py

Writes tests/reference/pult_routes_golden.json. Tolerance: exact equality of every recorded field.
Never regenerate to match a Rust result. Cases that need audio (source load, amc run) are not here;
they need a fixture cutter and are a later row.
"""
import json
import os
import sys
import tempfile
import threading
import urllib.error
import urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
OUT = os.path.join(ROOT, "tests", "reference", "pult_routes_golden.json")

from pult import server as pult_mod  # noqa: E402

TOKEN = "golden-token-not-secret"


def _call(base, method, path, token=TOKEN, body=None, raw=None, query=None):
    url = base + path + (f"?t={token}" if query is None and token else (query or ""))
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
        url = base + path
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


def main():
    tmp = tempfile.mkdtemp(prefix="pult-golden-")
    out_dir = os.path.join(tmp, "output")
    os.makedirs(out_dir)
    session = os.path.join(tmp, "session.json")
    pult = pult_mod.Pult(out_dir, session_path=session)
    httpd = pult_mod.make_server(pult, host="127.0.0.1", port=0, token=TOKEN)
    port = httpd.server_address[1]
    base = f"http://127.0.0.1:{port}"
    t = threading.Thread(target=httpd.serve_forever, daemon=True)
    t.start()
    cases = {}
    try:
        cases["GET / (page, no token needed)"] = _call(base, "GET", "/", token=None)
        cases["GET /api/state no token"] = _call(base, "GET", "/api/state", token=None)
        cases["GET /api/state bad token"] = _call(base, "GET", "/api/state", token="wrong")
        cases["GET /api/state header token"] = _call(base, "GET", "/api/state")
        cases["GET /api/state query token"] = _call(base, "GET", "/api/state", query=f"?t={TOKEN}")
        cases["GET unknown route"] = _call(base, "GET", "/api/nope")
        cases["GET /audio/missing"] = _call(base, "GET", "/audio/missing.wav")
        cases["POST /api/record/start no token"] = _call(base, "POST", "/api/record/start", token=None, body={})
        cases["POST unknown route"] = _call(base, "POST", "/api/nope", body={})
        cases["POST /api/record/stop idle"] = _call(base, "POST", "/api/record/stop", body={})
        cases["POST /api/record/cancel idle"] = _call(base, "POST", "/api/record/cancel", body={})
        cases["POST /api/amc bad line"] = _call(base, "POST", "/api/amc", body={"line": "zz 1 zz"})
        cases["POST /api/amc bad json"] = _call(base, "POST", "/api/amc", raw=b"{not json")
        cases["POST /api/run no source"] = _call(base, "POST", "/api/run", body={})
    finally:
        httpd.shutdown()
        httpd.server_close()
    golden = {
        "source": "tests/reference/make_pult_routes_reference.py (Python pult/server.py)",
        "tolerance": "exact equality of each recorded field",
        "cases": cases,
    }
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(golden, fh, indent=2, sort_keys=True)
        fh.write("\n")
    print(f"wrote {OUT} ({len(cases)} cases)")


if __name__ == "__main__":
    main()
