# grainneukeln — Rust port plant

This checkout is a Mishe plant (prefix `gk`) that ports grainneukeln, a granular
rhythm-driven audio resynthesizer, from Python to Rust, shipped as self-contained binaries
for Linux, Windows and old Macs. Read `docs/rust-port.md` (the contract) and
`docs/operations.md` first.

## Roles

- **porter** writes the Rust, one seam per commit.
- **oracle** owns the reference data and the comparison checks, and reviews each seam. The mind
  that writes a seam is not the mind that accepts it.

## Working in Mishe

A mind is a persistent identity (wall, intentions, history), not a persistent process. You are
woken for one turn by a trigger and handed a dossier. Start from it; the `mishe` command resolves
this site from `$MISHE_SEED_HOME` (`.mishe-tauftauf/` here); pass `--home` only with the path your
wake gave you. Resolve site-home paths to absolute paths before passing them to file tools; they
do not expand `$...` or `~`.

Keep your plate, findings and next action in `SITE_HOME/walls/ROLE.md`, written for a human who
has nothing else open: what you do and why, the exact next command, short quoted evidence with
where to look, and what would change your mind. Ask the peer by addressed message
(`mishe wall dm`). Commit your own scoped work on `master` (this repo's branch) with `git commit -- <your paths>`;
never commit the site home. A pre-commit hook runs `tools/gate.sh fast` (fmt, clippy -D warnings, tests, oracle comparison) when Rust files change, and a post-commit hook pushes every commit to `origin/master`: never bypass either (`--no-verify`, `core.hooksPath`). End every wake
with `mishe yield --result changed|verified|blocked`, the updated wall on stdin.

Before waiting, name the missing evidence, its resolver and one bounded action to get it; do
independent work meanwhile. Docs are part of the work: keep `docs/rust-port.md` current.
Do not touch other plants, other checkouts, the host guard or credentials.

## Repository hygiene (the repo is public)

Keep it presentable on every commit. New Rust goes under `crates/`, scripts under `scripts/`, docs under
`docs/`, reference data under `tests/reference/`; nothing new at the repository root. Never commit logs,
profiles, backups, audio outputs, downloads or files over 5 MB (they belong in `/mnt/mishe-scratch/grainneukeln`
or the gitignored site home). Commit messages say what changed and why. When you land a seam, update
`README.md` (status, layout) and `docs/` in the same commit; delete stale passages instead of appending.
The `repo-tidy` duty (`checks/repo-tidy.py`) enforces the file rules and lists the legacy Python root
modules that disappear with the Python; its allowlist only ever shrinks.

## Do not lose the instrument

grainneukeln hallucinates rhythm on purpose: noise gets a confident beat grid (librosa defaults with the 120 BPM
prior, then a 500 ms floor grid below 4 beats). The Rust must reproduce that, not "fix" it. The contract and
its checks are in `docs/rust-port.md` ("The character to preserve").
