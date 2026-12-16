//! `-e` after the source and output is refused with the real fix, not clap's "unexpected argument"
//! tip (novice PROGRAM #1912). The tip suggested `-- -e`, which lands in the amc grammar as an
//! unsupported command, so a user following it hit a second error.

use std::process::Command;

#[test]
fn script_flag_after_positionals_names_the_real_fix() {
    for args in [
        &["song.wav", "out.wav", "-e", "grid"][..],
        &[
            "song.wav",
            "out.wav",
            "--dump-grains",
            "log.txt",
            "-e",
            "grid",
        ][..],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("the script goes before the source and output")
                && err.contains("gk -e 'SCRIPT' SOURCE OUT.wav"),
            "{args:?}: {err}"
        );
        assert!(!err.contains("-- -e"), "{args:?}: {err}");
    }
}

#[test]
fn script_commands_accept_global_pick_and_low_memory() {
    let dir = std::env::temp_dir().join(format!("gk-global-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    for (tag, out) in [
        ("pick", dir.join("pick.wav")),
        ("lowmem", dir.join("lowmem.wav")),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gk"));
        cmd.arg("-e").arg("grid 2").arg(fixture).arg(&out);
        if tag == "pick" {
            cmd.args(["--pick", "2"]);
        } else {
            cmd.arg("--low-memory");
        }
        let run = cmd.output().expect("run the CLI");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{tag}: {err}");
        assert!(out.is_file(), "{tag}: the render is written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
