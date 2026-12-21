# The plant's pinned release is a fork

The plant runs Mishe code from a snapshot under `.mishe-tauftauf/runtime/current` (cloned from the
`reproducibility-tail` plant's release of 2026-11-26), not from the main checkout. It is patched so
nothing here is read as, or routed to, the main plant:

| file in the snapshot | patch |
|---|---|
| `src/mishe_tauftauf/units.py` | `MARKER` is `# gk-generated: ...`, default `prefix` is `gk`; the `doctor` signal's subscriber is `porter` (was `health`) |
| `wake.py`, `runtime_cli.py`, `discovery.py` | unit name `gk-wake@` |
| `arm.py` | `TIMER_UNIT = "gk-next-due"` |
| `release_promotion.py`, `duties.py` | `prefix="gk"` |
| `failure.py` | `DEFAULT_RESOLVER` and `FALLBACK_RESOLVER` (who a failed unit wakes) are `porter` (were `health`/`genome`); the work-accounting fallback routes to `porter` |
| `duties.json`, `checks/*.py`, `checks/*.sh` | copied from the checkout by `tools/release-sync.sh` |

A plant has no `health` or `genome` role, so any default that names one is a signal nobody hears. After a
re-fork, grep the snapshot for `"health"` and `"genome"` and run `checks/signal-coverage.sh`.
Never run a bare `mishe sync`: use `tools/release-sync.sh`.
