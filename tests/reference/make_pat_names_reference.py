"""Named-pattern render table (oracle): Python `amc m q pat <name> seed 24204` for every library name, on F1.

Owned by oracle. The names are the first column of `pattern_list_golden.txt` (38 rows).

Generate (from the repository root):
    .venv/bin/python -I tests/reference/make_pat_names_reference.py
  writes tests/reference/pat_names_render_golden.json: name -> frames, frame_rate, channel_count and the
  leveled full sha256 of the int16 WAV (the same key compare_pattern_render.py uses). Never regenerate
  to match a Rust render.

Compare (after the Rust CLI wrote one WAV per name into DIR/<name>/, e.g. `grainneukeln-cli --seed 24204
  tests/reference/m1/m1_F1_canonical.wav DIR/<name> "amc m q pat <name> seed 24204"`):
    python3 -I tests/reference/make_pat_names_reference.py --compare DIR
  Tolerance: EXACT on frames, frame rate, channels and the int16 sha. Exit 0 = all GREEN, 2 = any RED,
  3 = any name missing or unreadable (UNKNOWN; a missing name is never green).
"""
import array
import hashlib
import json
import os
import sys
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
GOLDEN = os.path.join(HERE, "pat_names_render_golden.json")
LIST = os.path.join(HERE, "pattern_list_golden.txt")
SEED = 24204


def names():
    out = []
    with open(LIST, encoding="utf-8") as fh:
        for line in fh:
            parts = line.split()
            if len(parts) >= 2 and not line.lstrip().startswith("#"):
                out.append(parts[0])
    return out


def generate():
    import make_pattern_render_reference as pr

    table = {}
    for name in names():
        g = pr.build_golden(f"amc m q pat {name} seed {SEED}")
        table[name] = {
            "frames": g["frames"],
            "frame_rate": g["frame_rate"],
            "channel_count": g["channel_count"],
            "leveled_full_sha256_i16le": g["normalised_full_sha256_i16le_record_only"],
        }
    doc = {
        "generator": "tests/reference/make_pat_names_reference.py",
        "command": ".venv/bin/python -I tests/reference/make_pat_names_reference.py",
        "fixture": "tests/reference/m1/m1_F1_canonical.wav",
        "seed": SEED,
        "names": table,
    }
    with open(GOLDEN, "w", encoding="utf-8") as fh:
        json.dump(doc, fh, indent=1, sort_keys=True)
        fh.write("\n")
    print(f"wrote {GOLDEN}: {len(table)} names")
    return 0


def compare(root):
    with open(GOLDEN, encoding="utf-8") as fh:
        table = json.load(fh)["names"]
    worst = 0
    for name, g in table.items():
        path = os.path.join(root, name, "m1_F1_canonical_rw.wav")
        try:
            w = wave.open(path, "rb")
        except (OSError, wave.Error) as exc:
            print(f"UNKNOWN {name}: cannot read {path}: {exc}")
            worst = max(worst, 3)
            continue
        with w:
            if w.getsampwidth() != 2:
                print(f"RED {name}: sample width {w.getsampwidth()}")
                worst = max(worst, 2)
                continue
            frames, rate, ch = w.getnframes(), w.getframerate(), w.getnchannels()
            raw = w.readframes(frames)
        samples = array.array("h")
        samples.frombytes(raw)
        if sys.byteorder == "big":
            samples.byteswap()
        sha = hashlib.sha256(samples.tobytes()).hexdigest()
        ok = (frames, rate, ch, sha) == (g["frames"], g["frame_rate"], g["channel_count"],
                                         g["leveled_full_sha256_i16le"])
        print(f"{'GREEN' if ok else 'RED'} {name}: frames {frames} vs {g['frames']}, sha {sha[:12]} vs "
              f"{g['leveled_full_sha256_i16le'][:12]}")
        if not ok:
            worst = max(worst, 2)
    return worst


def main(argv):
    if len(argv) == 3 and argv[1] == "--compare":
        return compare(argv[2])
    return generate()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
