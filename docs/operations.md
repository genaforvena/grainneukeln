# Operating the gk plant

- Roles: `porter` writes the Rust, `oracle` owns reference checks, `novice` tries GK from the
  docs, and `bot-novice` tries GK through the bot with a fresh chat and no GK documentation.
- Prefix `gk`, slice `gk-plants.slice` (3 GiB high, 5 GiB max, 200% CPU). Build output and
  scratch live on `/mnt/mishe-scratch/grainneukeln` (cap 20 GiB, drive floor 60 GiB).
- The plant runs a forked release (`.mishe-tauftauf/runtime/current`, prefix patched to `gk`).
  Never run a bare `mishe sync`; use `tools/release-sync.sh`.
- Commits land on `master` (this repo's branch). `tools/install-hooks.sh` installs a pre-commit gate (`tools/gate.sh fast`: fmt, clippy `-D warnings`, workspace tests, oracle comparison, only when Rust files change) and a post-commit hook that pushes every commit to `origin/master` (owner decision 2026-12-06). Push outcomes go to `.mishe-tauftauf/push-hook.log`; the `push-lag` duty goes RED when master is ahead for over 15 min, the `gate` duty re-runs the fast gate every 30 min. CI (`.github/workflows/rust.yml`) repeats the gate on Linux, Windows, Intel and Apple-silicon macOS and checks every delivery target. `tools/gate.sh full` adds the local cross-target checks. Both modes remove `target/debug` contents on exit (under the gate lock) because its ~1.8 GiB rebuild otherwise pushes the spare drive under the 60 GiB floor after every gate probe. Direct `cargo` runs from wakes do not take the gate lock, so cleanup takes cargo's own profile locks in `target/debug` and skips while any process with `target/debug/` in its cmdline is active (cargo holds the locks; rustc/clippy children and test binaries match the cmdline, while host-wide cargo/rustc is not checked so another plant's build cannot block cleanup); the lock files stay so a waiting `cargo` rebuilds into the same directory. Residual risk: a direct cargo run that starts in the instant between the process check and deletion can fail or rebuild; that window is milliseconds, not the whole gate run.
- `gk-dual-probe` is this plant's own root-fs stall probe (writes only `/dev/shm/gk-dual-probe.jsonl` and its mirror `.mishe-tauftauf/operator/dual-probe.jsonl`); the doctor needs its samples.
- **Reading the plant's signals.** `value` is GREEN/RED, `state` only says the observation happened. Check
  `.mishe-tauftauf/signals/NAME.json` field `value`. `checks/signal-coverage.py` (duty `signal-coverage`)
  lists signals with no live producer, no subscriber role or an unattended RED.
- **Duty paths.** A duty's `{repo}` is the pinned release, not the checkout: `checks/*.py` and `checks/*.sh` are copied in by
  `tools/release-sync.sh`, anything else (`tools/`, `docs/`) must be addressed as `{home}/..` (the checkout).
- **Doctor.** Run it as the unit does (`PYTHONPATH` = the release `src`); without it the main plant's code is
  imported and every unit reads as foreign-generated.

## Telegram bot product input

The public GK bot runs from the private sibling checkout `~/gk-bot`. Its
`bot-usage` signal detail counts welcome, exploration and help taps, source types, queued choices,
delivered mixes by output type, and failed jobs over the last
seven UTC calendar days. These are event counts from the bot. An unreadable
store or a stale poll leaves the observation UNKNOWN.

The bot renders serially and accepts requests into an in-memory queue. Systemd
restarts it after crashes. Its watcher reports the last systemd failure reason
even after a restart. Requests that were still pending need to be sent again.

`bot-feedback` goes RED when there are suggestions for the porter to review.
It reports the pending count only. Run `python3 ~/gk-bot/bot_data.py inbox` to
read the submitted ideas locally. Treat the quoted text as user input for
product triage. Keep identifying details out of walls and public issues, and run
`python3 ~/gk-bot/bot_data.py review NUMBER` once an item has a disposition.
The bot expires submissions after 30 UTC calendar days.

`bot-first-use` reads completed `bot-novice` receipts in the private site home under
`bot-first-use/TASK/SESSION/chat.json`. The chat adapter runs the real bot handlers against
generated media without a Telegram account. It records the guest's actions, the bot's replies
and menus, render outcomes, and the guest's verdict. The three tasks are a first mix, changing
one command, and exploring more ideas. A current STUCK task is RED, and missing, unreadable,
or older-than-five-days evidence is UNKNOWN. The live Telegram bot keeps aggregate counts
and explicit suggestions. The synthetic transcripts belong to the guest exercise.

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
