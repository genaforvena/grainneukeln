"""Raw numpy Generator golden (oracle, for the library-mixer sequencer port).

Owned by oracle. Records the first 8 outputs of numpy's default_rng(seed) for the draws the Python
library mixer makes (integers(n) and choice over a list of length m), for seeds 0 and 1. Deterministic
and checked EXACTLY: a pure-Rust PCG64 port must reproduce every value.

Run from the repo root:  .venv/bin/python tests/reference/make_rng_reference.py
Writes tests/reference/rng_golden.json (committed). Tolerance: exact equality. Never regenerate to match
a Rust result.
"""
import json
import os

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
SEEDS = [0, 1]
N_VALUES = [2, 6, 7, 50]
M_VALUES = [3, 9]
DRAWS = 8


def main():
    golden = {
        "generator": "tests/reference/make_rng_reference.py",
        "command": ".venv/bin/python tests/reference/make_rng_reference.py",
        "numpy_version": np.__version__,
        "draws_per_case": DRAWS,
        "tolerance": "exact",
        "integers": {},
        "choice": {},
    }
    for seed in SEEDS:
        for n in N_VALUES:
            rng = np.random.default_rng(seed)
            golden["integers"][f"seed{seed}_n{n}"] = [int(rng.integers(n)) for _ in range(DRAWS)]
        for m in M_VALUES:
            rng = np.random.default_rng(seed)
            options = list(range(m))
            golden["choice"][f"seed{seed}_m{m}"] = [int(rng.choice(options)) for _ in range(DRAWS)]
    path = os.path.join(HERE, "rng_golden.json")
    with open(path, "w") as f:
        json.dump(golden, f, indent=1, sort_keys=True)
        f.write("\n")
    print("wrote", path)


if __name__ == "__main__":
    main()
