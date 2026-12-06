# Operating the gk plant

- Roles: `porter` (writes the Rust) and `oracle` (owns the reference outputs and the checks,
  and reviews the porter's slices). No other mind; the owner's questions go to the human.
- Prefix `gk`, slice `gk-plants.slice` (3 GiB high, 5 GiB max, 200% CPU). Build output and
  scratch live on `/mnt/mishe-scratch/grainneukeln` (cap 20 GiB, drive floor 60 GiB).
- The plant runs a forked release (`.mishe-tauftauf/runtime/current`, prefix patched to `gk`).
  Never run a bare `mishe sync`; use `tools/release-sync.sh`.
- Commits stay local on `main`. There is no automatic push to GitHub: pushing is the owner's call.
- Not run on purpose: the host stall probe (`gk-dual-probe`); the main plant observes the host drive.
