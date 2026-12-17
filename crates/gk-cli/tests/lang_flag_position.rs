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

#[test]
fn leading_global_options_before_the_command_work() {
    let dir = std::env::temp_dir().join(format!("gk-leading-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let script_file = dir.join("grid.gk");
    std::fs::write(&script_file, "grid 2\n").expect("script file");
    let cases: Vec<(&str, Vec<String>)> = vec![
        (
            "e-lowmem",
            vec![
                "--low-memory".into(),
                "-e".into(),
                "grid 2".into(),
                fixture.into(),
                dir.join("e-lowmem.wav").to_string_lossy().into_owned(),
            ],
        ),
        (
            "e-pick",
            vec![
                "--pick".into(),
                "2".into(),
                "-e".into(),
                "grid 2".into(),
                fixture.into(),
                dir.join("e-pick.wav").to_string_lossy().into_owned(),
            ],
        ),
        (
            "run-pick",
            vec![
                "--pick=3".into(),
                "run".into(),
                script_file.to_string_lossy().into_owned(),
                fixture.into(),
                dir.join("run-pick.wav").to_string_lossy().into_owned(),
            ],
        ),
    ];
    for (tag, args) in &cases {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{tag}: {err}");
        assert!(
            dir.join(format!("{tag}.wav")).is_file(),
            "{tag}: the render is written"
        );
    }
    // A leading `--record-device` must reach record handling, not the misplaced-script hint.
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args([
            "--record-device",
            "no-such-device",
            "-e",
            "grid 2",
            fixture,
            dir.join("rec.wav").to_str().unwrap(),
        ])
        .output()
        .expect("run the CLI");
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(
        !err.contains("the script goes before"),
        "leading --record-device was refused as misplaced: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
