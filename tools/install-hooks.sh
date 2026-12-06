#!/bin/sh
# Install the gk pre-commit gate and post-commit push as symlinks in this checkout's hooks dir.
set -eu
root=$(git rev-parse --show-toplevel)
hooks=$(git rev-parse --git-path hooks); case "$hooks" in /*) ;; *) hooks="$root/$hooks";; esac
mkdir -p "$hooks"
for pair in pre-commit:pre-commit-gate.sh post-commit:post-commit-push.sh; do
  name=${pair%%:*}; src="$root/tools/${pair#*:}"; dst="$hooks/$name"; chmod +x "$src"
  if [ -e "$dst" ] || [ -L "$dst" ]; then [ "$(readlink -f "$dst")" = "$(readlink -f "$src")" ] || { echo "refusing: $dst exists and is not ours" >&2; exit 1; }; fi
  ln -sfn "$src" "$dst"; echo "installed $name -> $src"
done
