"""TUI session-state golden (oracle): Python `tui/state.py` SessionState, TrackSpec and persistence.

Owned by oracle. Run from the repository root:

    .venv/bin/python -I tests/reference/make_session_state_reference.py

Records, for fixed inputs: the default persisted dict (exact key set and values), the dict after a
forward-compat load (unknown keys dropped), the exact bytes of a saved file (sha256), the load results
for a missing file and a corrupt file (None), the is_runnable() verdicts and messages for each refusal
the TUI shows, amc_seed() for typed values, TrackSpec.label() and valid(), and save() to an unwritable
path (False, no exception). Every path used is a temporary directory, never ~/.mesh.
Writes tests/reference/session_state_golden.json. Tolerance: exact equality of every field.
Never regenerate to match a Rust result.
"""
import hashlib
import json
import os
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, ROOT)
from tui.state import SessionState, TrackSpec  # noqa: E402

OUT = os.path.join(ROOT, "tests", "reference", "session_state_golden.json")


class _Cutter:
    """Stands in for the loaded audio: is_runnable() only checks it is not None."""


def _sha(path):
    with open(path, "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def main():
    tmp = tempfile.mkdtemp(prefix="session-golden-")
    out = {"generator": "tests/reference/make_session_state_reference.py",
           "command": ".venv/bin/python -I tests/reference/make_session_state_reference.py",
           "tolerance": "exact equality of every field"}

    # 1. Default persisted dict.
    default = SessionState()
    out["default_to_dict"] = default.to_dict()

    # 2. Forward-compat load: unknown key dropped, known keys kept, tracks rebuilt.
    raw = {"mode": "q", "euclid_k": 5, "future_field": 42,
           "tracks": [{"low": 100, "high": 900, "source2": True, "bypass": False}]}
    loaded = SessionState.from_dict(raw)
    out["from_dict_unknown_key"] = {"to_dict": loaded.to_dict(),
                                    "has_future_field": hasattr(loaded, "future_field")}

    # 3. Save bytes and round-trip.
    path = os.path.join(tmp, "session.json")
    s = SessionState(mode="lib", seed=7, pattern_spec="clave32", cycle_beats=2.0,
                     tracks=[TrackSpec(0, 15000, bypass=True), TrackSpec(200, 4000, source2=True)])
    saved = s.save(path)
    out["save"] = {"returned": saved, "sha256": _sha(path)}
    back = SessionState.load(path)
    out["load_round_trip_to_dict_equal"] = back.to_dict() == s.to_dict()
    out["load_round_trip_to_dict"] = back.to_dict()

    # 4. Missing and corrupt files load as None (first run vs. unreadable).
    out["load_missing"] = SessionState.load(os.path.join(tmp, "nope.json"))
    bad = os.path.join(tmp, "bad.json")
    with open(bad, "w") as fh:
        fh.write("{not json")
    out["load_corrupt"] = SessionState.load(bad)

    # 5. Save to an unwritable path returns False and does not raise.
    blocker = os.path.join(tmp, "file-not-dir")
    with open(blocker, "w") as fh:
        fh.write("x")
    out["save_unwritable_returns"] = SessionState(output_dir="o").save(
        os.path.join(blocker, "s.json"))

    # 6. is_runnable verdicts, in the order the TUI checks them.
    def verdict(**kw):
        ok, msg = SessionState(**kw).is_runnable()
        # The temp dir differs per run; the message is recorded with it replaced.
        return {"ok": ok, "message": msg.replace(tmp, "<TMP>")}
    out["is_runnable"] = {
        "no_cutter": verdict(),
        "zero_length": verdict(cutter=_Cutter(), sample_length_ms=0),
        "bad_mode": verdict(cutter=_Cutter(), sample_length_ms=500, mode="zz"),
        "no_tracks": verdict(cutter=_Cutter(), sample_length_ms=500, tracks=[]),
        "invalid_track": verdict(cutter=_Cutter(), sample_length_ms=500,
                                 tracks=[TrackSpec(900, 100)]),
        "uxn_ticks_zero": verdict(cutter=_Cutter(), sample_length_ms=500,
                                  uxn_enabled=True, uxn_ticks=0),
        "uxn_rom_missing": verdict(cutter=_Cutter(), sample_length_ms=500, uxn_enabled=True,
                                   uxn_rom_path=os.path.join(tmp, "no.rom")),
        "runnable_default": verdict(cutter=_Cutter(), sample_length_ms=500),
    }

    # 7. amc_seed on typed values.
    out["amc_seed"] = {repr(v): SessionState(seed=v).amc_seed()
                       for v in (None, "", "12", " 3 ", "x", 5, 2.9)}

    # 8. TrackSpec.valid and label.
    out["track_spec"] = {
        "raw_label": TrackSpec(0, 15000, bypass=True).label(),
        "band_label": TrackSpec(200, 4000).label(),
        "valid_equal": TrackSpec(5, 5).valid(),
        "valid_low_below_high": TrackSpec(0, 1).valid(),
        "valid_negative_low": TrackSpec(-1, 10).valid(),
    }
    out["modes"] = {"modes": list(("rw", "q", "poly", "lib")),
                    "lib_policies": ["similarity", "contrast"]}

    with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(out, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
