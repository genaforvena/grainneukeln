//! Oracle check (parity rows 34-37): the CLI's Uxn open-loop tick lines against
//! `tests/reference/uxn_cli_ticks_golden.json`.
//!
//! Python `main.py --uxn-ctrl --uxn-ticks 4 --uxn-stride 3 --uxn-start 2` on seam2 prints one
//! `[uxn tick i] <amc line>` per tick; the golden is that printed text. The CLI is run on the same clip
//! with the same flags, and each tick index and amc line must be equal, exactly, in order. The golden
//! is oracle data: regenerate it from Python, never to match a Rust result.

use std::process::Command;

#[test]
fn uxn_cli_tick_lines_match_the_python_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/uxn_cli_ticks_golden.json"))
        .expect("golden is committed");
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden parses");
    let clip = format!(
        "{root}/{}",
        golden["clip"].as_str().expect("golden names its clip")
    );
    let flags: Vec<String> = golden["flags"]
        .as_array()
        .expect("flags")
        .iter()
        .map(|f| f.as_str().expect("flag").to_string())
        .collect();

    let dir = std::env::temp_dir().join(format!("gk-uxn-cli-ticks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp output dir");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("--seed")
        .arg("0")
        .arg(&clip)
        .arg(&dir)
        .arg("amc")
        .args(&flags)
        .output()
        .expect("the CLI runs");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "the CLI exits 0: {:?}", out.status);
    let stdout = String::from_utf8_lossy(&out.stdout);

    let got: Vec<(usize, &str)> = stdout
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("[uxn tick ")?;
            let (index, amc) = rest.split_once("] ")?;
            Some((index.parse().expect("tick index"), amc))
        })
        .collect();
    let want: Vec<(usize, &str)> = golden["ticks"]
        .as_array()
        .expect("ticks")
        .iter()
        .map(|t| {
            (
                t["tick"].as_u64().expect("tick") as usize,
                t["line"].as_str().expect("line"),
            )
        })
        .collect();
    assert_eq!(got, want, "tick index and amc line, exactly, in order");
}
