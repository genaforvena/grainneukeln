#!/bin/sh
# pre-commit hook: run the fast gate when the commit touches Rust or Cargo files.
# Bypass only for a documented reason: git commit --no-verify.
root=$(git rev-parse --show-toplevel) || exit 0
git diff --cached --name-only | grep -Eq '\.rs$|(^|/)Cargo\.(toml|lock)$|(^|/)rustfmt\.toml$|(^|/)clippy\.toml$' || exit 0
echo "gk pre-commit: running tools/gate.sh fast"
exec "$root/tools/gate.sh" fast
