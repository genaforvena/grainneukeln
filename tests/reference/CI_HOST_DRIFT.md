# CI bit-identity drift: host comparison (oracle, 2026-12-06)

Status: **host-bound, not resolved.** `test_bit_identity_each_mode` fails on the hosted CI runner and passes
on the blessed local host. The `ci` duty stays RED. The test is not narrowed and the fixtures are not re-blessed.

## What is known

- Pinned numerical stack (`constraints-ci.txt`, commit 14e299c) is installed in CI: numpy 2.4.6, librosa 0.11.0,
  scipy 1.18.0, soundfile 0.14.0, numba 0.66.0, llvmlite 0.48.0. Fixtures were blessed on librosa 0.11.0,
  numpy 2.4.6, scipy 1.18.0. The drift persists with these exact versions.
- Every mode drifts; frame counts and lengths match, only the sha256 differs.
- Thread count is ruled out: the test passes locally at 1 and 4 threads.
- AVX-512 is absent on both sides (no avx512 flags on the runner or local host).

## Host comparison (values recorded by the CI step added in 9deb10e and by local probes)

| Item | Blessed local host | Hosted CI runner (run 47652444074, commit 78405a8) |
|---|---|---|
| CPU | AMD Ryzen 7 5700X (Zen 3) | AMD EPYC 7763 (Zen 3), 4 vCPU |
| glibc | 2.39 (Ubuntu) | 2.43 (Ubuntu) |
| Python | 3.12.3 | 3.12.16 |
| llvmlite host CPU | znver3, 48 features | znver3, 45 features |
| llvmlite / numba | 0.48.0 / 0.66.0 | 0.48.0 / 0.66.0 |

## Reading

- The LLVM host CPU name matches (znver3) but the feature sets do not: 48 vs 45 features. That is the most
  likely source of different codegen (for example FMA contraction or vectorisation choices in numba-compiled
  kernels), and so of different float rounding.
- glibc differs (2.39 vs 2.43), so libm may differ too. This is a second candidate, not yet separated from the first.
- Python patch differs (3.12.3 vs 3.12.16). Unlikely to change float results, not separately tested.

## Experiment not done (what would settle it)

Pin the numba target on both sides (`NUMBA_CPU_NAME=znver3` and an explicit `NUMBA_CPU_FEATURES` list taken
from the runner) and re-run the bit-identity test locally. If it then passes locally with the runner's feature
list, the cause is codegen features. If the drift only reproduces with the runner's glibc, the cause is libm.
Neither was run within this wake budget.

## Resolver and disposition

Resolver: oracle (owns the CI check). Next check: the first CI run after any change to `constraints-ci.txt` or
the runner image. The ci duty stays RED until bit-identity passes on the runner or the test is explicitly
re-scoped by the operator.
