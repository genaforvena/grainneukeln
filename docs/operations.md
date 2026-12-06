# Operating the gk plant

- Roles: `porter` (writes the Rust) and `oracle` (owns the reference outputs and the checks,
  and reviews the porter's slices). No other mind; the owner's questions go to the human.
- Prefix `gk`, slice `gk-plants.slice` (3 GiB high, 5 GiB max, 200% CPU). Build output and
  scratch live on `/mnt/mishe-scratch/grainneukeln` (cap 20 GiB, drive floor 60 GiB).
- The plant runs a forked release (`.mishe-tauftauf/runtime/current`, prefix patched to `gk`).
  Never run a bare `mishe sync`; use `tools/release-sync.sh`.
- Commits land on `master` (this repo's branch). `tools/install-hooks.sh` installs a pre-commit gate (`tools/gate.sh fast`: fmt, clippy `-D warnings`, workspace tests, oracle comparison, only when Rust files change) and a post-commit hook that pushes every commit to `origin/master` (owner decision 2026-12-06). Push outcomes go to `.mishe-tauftauf/push-hook.log`; the `push-lag` duty goes RED when master is ahead for over 15 min, the `gate` duty re-runs the fast gate every 30 min. CI (`.github/workflows/rust.yml`) repeats the gate on Linux, Windows, Intel and Apple-silicon macOS and checks every delivery target. `tools/gate.sh full` adds the local cross-target checks.
- `gk-dual-probe` is this plant's own root-fs stall probe (writes only `/dev/shm/gk-dual-probe.jsonl` and its mirror `.mishe-tauftauf/operator/dual-probe.jsonl`); the doctor needs its samples.
- **Reading the plant's signals.** `value` is GREEN/RED, `state` only says the observation happened. Check
  `.mishe-tauftauf/signals/NAME.json` field `value`. `checks/signal-coverage.py` (duty `signal-coverage`)
  lists signals with no live producer, no subscriber role or an unattended RED.
- **Duty paths.** A duty's `{repo}` is the pinned release, not the checkout: `checks/*.py` are copied in by
  `tools/release-sync.sh`, anything else (`tools/`, `docs/`) must be addressed as `{home}/..` (the checkout).
- **Doctor.** Run it as the unit does (`PYTHONPATH` = the release `src`); without it the main plant's code is
  imported and every unit reads as foreign-generated.

## Self-recovery after a host trip

`plant-gk-revive.timer` runs `operator/gk-revive.sh` every 5 minutes. Once the host guard is NORMAL (the main plant's
`plant-mishe-revive.timer` owns the rearm and its readiness gates) it rebuilds the inner tmux (`gk-tmux.sh`), re-adds
the `gk` window to the user's `plants` session, restarts the wake paths and timers, and starts producers the trip
killed. Check it with `journalctl --user -u plant-gk-revive`. Exercised by killing `gk-current` (2026-12-06).

## Back-to-back wakes

Minds wake on a message, a changed signal or a due intention, so a wake that yields without `--continue` or `--again`
leaves the role idle until the next trigger (observed: 20 to 40 minute gaps). Three layers keep the work flowing:
the charters tell each mind to chain seams inside one wake and to yield with `--continue` while wave rows remain;
`plant-gk-keeper.timer` runs `operator/gk-keeper.sh` every 10 minutes and sends an idle role (no wake running, last
yield older than 8 minutes) one DM that names the next step, until the parity matrix has only settled rows or the
deadline passes; the hourly steering pass checks the gaps. Check it with `journalctl --user -u plant-gk-keeper`.
