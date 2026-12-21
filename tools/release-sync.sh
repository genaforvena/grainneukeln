#!/bin/sh
# Carry this plant's own files into its pinned release and re-render ONLY its gk-* units.
# Never run a bare `mishe sync` on this host: it renders the default mishe-* namespace.
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
site=$repo/.mishe-tauftauf
rel=$site/runtime/current
cp "$repo/duties.json" "$rel/duties.json"
mkdir -p "$rel/checks"; cp "$repo"/checks/*.py "$rel/checks/"; cp "$repo"/checks/*.sh "$rel/checks/"
env -u MISHE_TAUFTAUF_HOME MISHE_SEED_HOME="$site" MISHE_REPO="$repo" PYTHONPATH="$rel/src" \
  /home/mesh-home/mishe-tauftauf/.venv/bin/python -m mishe_tauftauf --home "$site" \
  sync --repo "$repo" --pythonpath "$rel/src" --prefix gk --unit-dir "$HOME/.config/systemd/user"
systemctl --user daemon-reload
