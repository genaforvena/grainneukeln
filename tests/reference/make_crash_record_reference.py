"""Crash-record golden (oracle): Python `tui/engine.py` `_config_to_recipe` and `_record_crash`.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_crash_record_reference.py

Records, for fixed SimpleNamespace configs (the attributes the recipe reads, nothing else): the one-line
recipe for rw, q (euclid and pattern+cyc+acc), poly (streams), lib, and the placement/seed suffixes.
Then writes one crash record into a temporary CRASH_LOG (never ~/.mesh) with a fixed exception and
records its lines. The timestamp is replaced with <STAMP>; the traceback block is reduced to its
first line and its final exception line, because the frame lines carry this generator's own line
numbers. Writes tests/reference/crash_record_golden.json. Tolerance: exact equality of every field.
Never regenerate to match a Rust result.
"""
import json
import os
import sys
import tempfile
import types

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
import tui.engine as engine  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "crash_record_golden.json")


def cfg(**kw):
    base = dict(mode="rw", sample_length=250, window_divider=2, sample_speed=1.0, speed=1.0,
                channels_config=[types.SimpleNamespace(bypass=True, low_pass=0, high_pass=15000)],
                fill=True, fill_gain_db=-6.0, euclid_k=3, euclid_n=8, pattern=None,
                cycle_beats=1.0, accents=None, streams=None, lib_policy="similarity",
                lib_clusters=6, snap=False, swing=0.0, seed=None, audio=None, beats=None)
    base.update(kw)
    return types.SimpleNamespace(**base)


CASES = {
    "rw_default": cfg(),
    "rw_window_and_speed": cfg(window_divider=1, sample_speed=0.5, speed=2.0),
    "rw_named_band_and_seed": cfg(channels_config=[
        types.SimpleNamespace(bypass=False, low_pass=200, high_pass=4000)], seed=7),
    "q_euclid": cfg(mode="q", euclid_k=5, euclid_n=12, fill=False, fill_gain_db=-3.0),
    "q_pattern_cycle_acc": cfg(mode="q", pattern=[1, 0, 1, 0], pattern_label="clave32",
                               cycle_beats=2.0, accents=[0.0, -6.0]),
    "q_pattern_no_label": cfg(mode="q", pattern=[1, 0, 0, 1], cycle_beats=1.0),
    "poly_streams": cfg(mode="poly", streams="2,2,3"),
    "lib_policy": cfg(mode="lib", lib_policy="contrast", lib_clusters=4),
    "snap_swing": cfg(snap=True, swing=66.0),
}


def _record(config, source):
    # A fresh directory per call: two records in one CRASH_LOG would put both blocks in one golden.
    log = os.path.join(tempfile.mkdtemp(prefix="crash-golden-"), "crash.log")
    old = engine.CRASH_LOG
    engine.CRASH_LOG = log
    try:
        try:
            raise ValueError("golden exception text")
        except ValueError as e:
            engine._record_crash(config, source, type(e), e, e.__traceback__)
    finally:
        engine.CRASH_LOG = old
    with open(log, encoding="utf-8") as fh:
        lines = fh.read().split("\n")
    out, in_tb = [], False
    for line in lines:
        if line.startswith("[") and "] CRASH" in line:
            out.append("[<STAMP>] CRASH")
            continue
        if line == "  traceback:":
            in_tb = True
            out.append(line)
            continue
        if in_tb:
            if line and not line.startswith(" "):
                out.append(line)  # the exception line
            continue
        out.append(line)
    return [l for l in out if l != ""]


def main():
    golden = {"generator": "tests/reference/make_crash_record_reference.py",
              "command": ".venv/bin/python -I tests/reference/make_crash_record_reference.py",
              "tolerance": "exact equality of every field", "recipes": {}, "records": {}}
    for name, c in CASES.items():
        golden["recipes"][name] = engine._config_to_recipe(c)
    golden["records"]["rw_default_source"] = _record(CASES["rw_default"], "/music/a.wav")
    golden["records"]["no_source"] = _record(CASES["q_pattern_cycle_acc"], None)
    with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(golden, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
