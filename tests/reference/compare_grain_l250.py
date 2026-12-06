"""Grain-length comparator at `amc l 250` (oracle). See TOLERANCES.md, "Grain length at amc l 250".

Usage: compare_grain_l250.py <grain_log.tsv> <F1|F3> [rendered_frames]
grain_log.tsv is the renderer's --dump-grains output (`window start_ms length_ms` per line).
Exit: 0 every metric GREEN, 2 any metric RED, 3 UNKNOWN (missing golden or log, or an unmeasurable metric).
"""
import json
import os
import sys

import numpy as np

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "grain_l250", "golden.json")


def main(argv):
    if len(argv) not in (3, 4):
        print("UNKNOWN usage: compare_grain_l250.py <grain_log.tsv> <F1|F3> [rendered_frames]")
        return 3
    log, fid = argv[1], argv[2]
    try:
        golden = json.load(open(GOLDEN))
        case = golden["cases"][f"{fid}_seed{golden['seed']}_l{golden['sample_length_ms']}"]
    except (OSError, KeyError, ValueError) as e:
        print(f"UNKNOWN golden {fid}: {e}")
        return 3
    if not os.path.exists(log):
        print(f"UNKNOWN grain log missing: {log}")
        return 3
    rust = [line.split() for line in open(log) if line.strip()]
    rust_len = [int(p[2]) for p in rust]
    py_len = case["grain_lengths_ms"]
    verdicts = []
    if not rust_len:
        verdicts.append(("grain_count", "UNKNOWN", "empty grain log"))
    else:
        ok = len(rust_len) == case["grain_count"]
        verdicts.append(("grain_count", "GREEN" if ok else "RED",
                         f"rust {len(rust_len)} vs python {case['grain_count']}"))
        edges = np.arange(0, 1001, 10)
        hr = np.histogram(np.clip(rust_len, 0, 999.9), bins=edges)[0] / len(rust_len)
        hp = np.histogram(np.clip(py_len, 0, 999.9), bins=edges)[0] / len(py_len)
        l1 = float(np.abs(hr - hp).sum())
        verdicts.append(("grain_hist", "GREEN" if l1 <= 0.10 else "RED",
                         f"L1 {l1:.4f} <= 0.1000 (rust lengths {sorted(set(rust_len))}, python {sorted(set(py_len))})"))
    if len(argv) == 4:
        fc = int(argv[3])
        verdicts.append(("fc", "GREEN" if fc == case["fc"] else "RED", f"fc {fc} vs {case['fc']}"))
    for name, v, detail in verdicts:
        print(f"{v} {name} {fid}_l{golden['sample_length_ms']}: {detail}")
    worst = [v for _, v, _ in verdicts]
    if "UNKNOWN" in worst:
        return 3
    return 2 if "RED" in worst else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
