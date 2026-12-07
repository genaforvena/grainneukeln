//! Oracle comparison of the CLI flag surface: the `--flag` names in `grainneukeln-cli --help` against
//! the names in `tests/reference/cli_help_python.json` (Python `main.py --help`, COLUMNS=80, exit 0).
//! Owned by oracle. Tolerance: exact set equality, except the two named divergences below, which the
//! parity matrix records. Never edit the golden or the allow-lists to make a Rust change pass.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

fn flags(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'-' && bytes[i + 1] == b'-' && bytes[i + 2].is_ascii_lowercase() {
            let start = i;
            let mut j = i + 2;
            while j < bytes.len()
                && (bytes[j].is_ascii_lowercase() || bytes[j].is_ascii_digit() || bytes[j] == b'-')
            {
                j += 1;
            }
            out.insert(text[start..j].trim_end_matches('-').to_string());
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

#[test]
fn help_flag_surface_matches_python() {
    let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cli_help_python.json");
    let golden = std::fs::read_to_string(&golden_path).expect("golden present");
    // The JSON "lines" array carries the help text; no other key contains `--flag` tokens.
    let py = flags(&golden);

    let out = Command::new(env!("CARGO_BIN_EXE_grainneukeln-cli"))
        .arg("--help")
        .env("COLUMNS", "80")
        .output()
        .expect("run grainneukeln-cli --help");
    assert!(out.status.success(), "--help exit {:?}", out.status.code());
    let rs = flags(&String::from_utf8_lossy(&out.stdout));

    // Documented divergences (docs/parity-matrix.md): --gui is dropped by the owner (2026-12-06);
    // --dump-grains is a Rust-only debugging aid with no Python flag.
    let dropped_by_owner: BTreeSet<String> = ["--gui"].iter().map(|s| s.to_string()).collect();
    let rust_only_allowed: BTreeSet<String> =
        ["--dump-grains"].iter().map(|s| s.to_string()).collect();

    let missing: BTreeSet<_> = py
        .difference(&rs)
        .filter(|f| !dropped_by_owner.contains(*f))
        .cloned()
        .collect();
    let extra: BTreeSet<_> = rs
        .difference(&py)
        .filter(|f| !rust_only_allowed.contains(*f))
        .cloned()
        .collect();
    assert!(
        missing.is_empty(),
        "Python flags absent from Rust --help: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "Rust flags absent from Python --help: {extra:?}"
    );
    assert!(
        py.len() >= 17,
        "golden flag set unexpectedly small: {}",
        py.len()
    );
}
