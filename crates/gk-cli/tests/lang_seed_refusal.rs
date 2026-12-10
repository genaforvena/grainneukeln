//! `--seed` in the script form is refused with a note and exit 2, not a bare usage line
//! (novice PROGRAM #1341: `gk -e 'grid 2' --seed 7 song.mp3 s.wav` printed only usage).
//! The README says the script form has no --seed flag; the seed is a `seed N` statement.

use std::process::Command;

#[test]
fn seed_flag_in_script_form_is_refused_with_a_note() {
    for seed_args in [&["--seed", "7"][..], &["--seed=7"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("-e")
            .arg("grid 2")
            .args(seed_args)
            .arg("song.mp3")
            .arg("s.wav")
            .output()
            .expect("run the CLI");
        assert_eq!(out.status.code(), Some(2), "{seed_args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("the script form has no --seed flag") && err.contains("seed N"),
            "{seed_args:?}: {err}"
        );
    }
}
