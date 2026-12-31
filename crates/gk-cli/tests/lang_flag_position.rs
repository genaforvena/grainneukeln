//! `-e` after the source and output is refused with the real fix, not clap's "unexpected argument"
//! tip (novice PROGRAM #1912). The tip suggested `-- -e`, which lands in the amc grammar as an
//! unsupported command, so a user following it hit a second error.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn record_rejects_non_positive_or_non_finite_seconds() {
    let dir = std::env::temp_dir().join(format!("gk-record-seconds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("take.wav");
    let out = out.to_string_lossy().into_owned();
    let cases: &[(&str, &[&str], &str)] = &[
        (
            "zero",
            &["--record=0"],
            "--record takes a positive number of seconds",
        ),
        (
            "zero-sep",
            &["--record", "0"],
            "--record takes a positive number of seconds",
        ),
        (
            "negative",
            &["--record", "-1"],
            "--record takes a positive number of seconds",
        ),
        (
            "nan",
            &["--record", "NaN"],
            "--record takes a positive number of seconds",
        ),
        (
            "inf",
            &["--record", "inf"],
            "--record takes a positive number of seconds",
        ),
        (
            "absurd",
            &["--record", "1e12"],
            "--record takes at most 3600 seconds",
        ),
        (
            "huge",
            &["--record", "1e300"],
            "--record takes at most 3600 seconds",
        ),
    ];
    for (tag, prefix, want) in cases {
        let mut args: Vec<String> = prefix.iter().map(|w| (*w).to_string()).collect();
        args.extend(["-e".to_string(), "grid 1".to_string(), out.clone()]);
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
    }
    assert!(
        !dir.join("recordings").exists(),
        "an invalid --record value must not create a take directory"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_pre_check_uses_the_requested_length_for_dense_pat() {
    let dir = std::env::temp_dir().join(format!("gk-record-dense-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("take.wav");
    let out = out.to_string_lossy().into_owned();
    // 1 s at the synthetic 500 ms beat is 6667 slots: fits the 65536 cap, so the pre-check must
    // not refuse it (with the old fixed 10 s source it saw 66667 slots and refused).
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&dir)
        .env("PATH", "/nonexistent")
        .stdin(Stdio::null())
        .args(["--record", "1", "-e", "pat x cyc 0.0003", &out])
        .output()
        .expect("run the CLI");
    let out_text = String::from_utf8_lossy(&run.stdout);
    let err = String::from_utf8_lossy(&run.stderr);
    // After the pre-check the command either plans and announces recording (a native backend)
    // or fails planning for lack of a capture backend on PATH; on no platform may it be
    // refused by the script pre-check.
    assert!(
        out_text.contains("Recording 1s") || err.contains("no capture backend found"),
        "dense pat must pass the pre-check and reach capture planning: stdout={out_text} stderr={err}"
    );
    assert!(!err.contains("placed no grains"), "{err}");
    assert_ne!(run.status.code(), Some(2), "{err}");
    // A pattern with no hits is still refused before recording, with its parse note.
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&dir)
        .env("PATH", "/nonexistent")
        .stdin(Stdio::null())
        .args(["--record", "1", "-e", "pat ....", &out])
        .output()
        .expect("run the CLI");
    assert_eq!(run.status.code(), Some(2));
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(
        err.contains("pattern \"....\" has no hits")
            && err.contains("the script placed no grains: 'pat ....' was dropped above"),
        "{err}"
    );
    assert!(!err.contains("add a placement"), "{err}");
    assert!(!err.contains("Recording"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_rejects_unknown_or_empty_backend_before_recording() {
    let dir = std::env::temp_dir().join(format!("gk-record-backend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("take.wav");
    let out = out.to_string_lossy().into_owned();
    for (tag, backend) in [("bogus", "bogus"), ("empty", "")] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args([
                "--record",
                "1",
                "--record-backend",
                backend,
                "-e",
                "grid 1",
                &out,
            ])
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        let allowed = if cfg!(any(target_os = "macos", target_os = "windows")) {
            "native, pw-record, parecord, ffmpeg, arecord"
        } else {
            "pw-record, parecord, ffmpeg, arecord"
        };
        assert!(
            err.contains(&format!("--record-backend takes one of {allowed}")),
            "{tag}: {err}"
        );
        assert!(
            !err.contains("Recording"),
            "{tag}: must fail before announcing a recording: {err}"
        );
    }
    assert!(
        !dir.join("recordings").exists(),
        "an invalid --record-backend must not create a take directory"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_rejects_empty_device_before_recording() {
    // `--record-device ""` used to open the mic path, create recordings/ and only fail at plan time
    // with `capture source '' is not one this audio server offers`; an empty or blank device is
    // statically invalid like an empty `--record-backend`, so refuse it before any side effect.
    let dir = std::env::temp_dir().join(format!("gk-record-device-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("take.wav");
    let out = out.to_string_lossy().into_owned();
    for (tag, device) in [("empty", ""), ("blank", "   ")] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args([
                "--record",
                "1",
                "--record-device",
                device,
                "-e",
                "grid 1",
                &out,
            ])
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(
            err.contains("--record-device takes a capture source name (see gk --list-inputs)"),
            "{tag}: {err}"
        );
        assert!(
            !err.contains("Recording"),
            "{tag}: must fail before announcing a recording: {err}"
        );
    }
    assert!(
        !dir.join("recordings").exists(),
        "an empty --record-device must not create a take directory"
    );
    assert!(
        !dir.join("take.wav").exists(),
        "an empty --record-device must not write output"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_plan_failure_does_not_announce_recording_or_create_the_take_folder() {
    // A missing capture backend or a `--record-device` the server does not offer used to create
    // recordings/ and print `● Recording ...` before plan_take failed.
    let dir = std::env::temp_dir().join(format!("gk-record-plan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("take.wav");
    let out = out.to_string_lossy().into_owned();
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&dir)
        .env("PATH", "/nonexistent")
        .args([
            "--record",
            "1",
            "--record-device",
            "definitely-not-a-capture-source",
            "-e",
            "grid 1",
            &out,
        ])
        .output()
        .expect("run the CLI");
    let out_text = String::from_utf8_lossy(&run.stdout);
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{err}");
    assert!(
        err.contains("Record failed: no capture backend found"),
        "{err}"
    );
    assert!(
        !out_text.contains("Recording"),
        "a failed capture plan must not announce recording: {out_text}"
    );
    assert!(!dir.join("recordings").exists(), "no take folder created");
    assert!(!dir.join("take.wav").exists(), "no output written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_refuses_empty_out_dump_and_script_before_recording() {
    let dir = std::env::temp_dir().join(format!("gk-record-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let cases: &[(&str, &[&str], &str)] = &[
        (
            "empty OUT",
            &["--record", "0.1", "-e", "grid 2", ""],
            "OUT is empty",
        ),
        (
            "empty dump path",
            &[
                "--record",
                "0.1",
                "-e",
                "grid 2",
                "take.wav",
                "--dump-grains",
                "",
            ],
            "--dump-grains needs a PATH",
        ),
        (
            "empty inline script",
            &["--record", "0.1", "-e", "", "take.wav"],
            "the script is empty",
        ),
        (
            "comment-only script",
            &["--record", "0.1", "-e", "# only a comment", "take.wav"],
            "the script is empty",
        ),
        (
            "empty stdin script",
            &["--record", "0.1", "run", "-", "take.wav"],
            "the script is empty",
        ),
        (
            "all statements dropped",
            &["--record", "0.1", "-e", "bogus 3", "take.wav"],
            "the script placed no grains: add a placement",
        ),
        (
            "statement with no placement",
            &["--record", "0.1", "-e", "pick random", "take.wav"],
            "the script placed no grains: add a placement",
        ),
        (
            "semicolon is not a placement",
            &["--record", "0.1", "-e", ";", "take.wav"],
            "the script placed no grains: add a placement",
        ),
        (
            "empty mix layer",
            &["--record", "0.1", "-e", "mix \"\"", "take.wav"],
            "the script placed no grains: 'mix \"\"' added no grains",
        ),
        (
            "mix with a dropped inner statement",
            &["--record", "0.1", "-e", "mix \"bogus 1\"", "take.wav"],
            "the script placed no grains: 'mix \"bogus 1\"' added no grains",
        ),
        (
            "euclid with zero hits",
            &["--record", "0.1", "-e", "euclid 0 8", "take.wav"],
            "the script placed no grains: 'euclid 0 8' has 0 hits (a rest; write hits > 0 for grains)",
        ),
        (
            "mute removes every grain",
            &[
                "--record",
                "0.1",
                "-e",
                "pat x... | mute 1",
                "take.wav",
            ],
            "mute removed every grain: nothing to write",
        ),
    ];
    for (tag, args, want) in cases {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(Stdio::null())
            .args(*args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
        assert!(
            !err.contains("Recording"),
            "{tag}: must fail before announcing a recording: {err}"
        );
        assert!(
            !dir.join("recordings").exists(),
            "{tag}: must not create a take directory"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_dash_e_dash_reads_the_script_from_stdin_before_the_mic() {
    let dir = std::env::temp_dir().join(format!("gk-record-stdin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&dir)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "-", "take.wav"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the CLI");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"grid 1\n")
        .expect("write the script");
    let run = child.wait_with_output().expect("the run ends");
    let out_text = String::from_utf8_lossy(&run.stdout);
    let err = String::from_utf8_lossy(&run.stderr);
    // The stdin script is parsed as `grid 1`: the pre-check passes and the run reaches capture
    // planning (which announces `Recording 0.1s` when a backend exists) instead of dropping `-`
    // as an unknown operator. How planning fails (or succeeds) differs by platform: Linux has no
    // backend on PATH, Windows has a native backend that then lacks an input device, macOS may
    // open a native take. A bad stdin script is refused before the mic.
    assert!(
        out_text.contains("Recording 0.1s") || err.contains("no capture backend found"),
        "stdin script was not read before the mic: stdout={out_text} stderr={err}"
    );
    assert!(
        !err.contains("unknown operator '-'"),
        "the stdin placeholder was evaluated as a script: {err}"
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&dir)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "-", "take.wav"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the CLI");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"bogus 3\n")
        .expect("write the script");
    let run = child.wait_with_output().expect("the run ends");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "bad stdin script: {run:?}");
    assert!(
        err.contains("the script placed no grains"),
        "bad stdin script was not checked before the mic: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_refuses_script_output_collisions_before_recording() {
    let dir = std::env::temp_dir().join(format!("gk-record-collide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    // The script is named `.wav` so OUT or --dump-grains naming it would replace it.
    std::fs::write(dir.join("s.wav"), "grid 2\n").expect("write script");
    let cases: &[(&str, &[&str], &str)] = &[
        (
            "dump names OUT",
            &[
                "--record",
                "0.1",
                "-e",
                "grid 2",
                "take.wav",
                "--dump-grains",
                "take.wav",
            ],
            "refusing to overwrite the output",
        ),
        (
            "dump names the script",
            &[
                "--record",
                "0.1",
                "run",
                "s.wav",
                "take2.wav",
                "--dump-grains",
                "s.wav",
            ],
            "refusing to overwrite the script",
        ),
        (
            "OUT names the script",
            &["--record", "0.1", "run", "s.wav", "s.wav"],
            "refusing to overwrite the script",
        ),
    ];
    for (tag, args, want) in cases {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(Stdio::null())
            .args(*args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
        assert!(
            !err.contains("Recording"),
            "{tag}: must fail before announcing a recording: {err}"
        );
        assert!(
            !dir.join("recordings").exists(),
            "{tag}: must not create a take directory"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_refuses_a_folder_style_grain_log_before_recording() {
    let dir = std::env::temp_dir().join(format!("gk-record-log-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("dumps")).expect("temp dir");
    let cases = [
        (
            "trailing separator",
            format!("{}/", dir.join("newdumps").display()),
        ),
        (
            "dot suffix",
            format!("{}/.", dir.join("newdumps").display()),
        ),
        (
            "existing directory",
            dir.join("dumps").to_string_lossy().into_owned(),
        ),
    ];
    for (tag, log) in &cases {
        let out = dir.join("take.wav");
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(Stdio::null())
            .args(["--record", "0.1", "-e", "grid 2"])
            .arg(&out)
            .args(["--dump-grains", log])
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(3), "{tag}: {run:?}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(
            err.contains("cannot write grain log"),
            "{tag}: must name the grain log: {err}"
        );
        assert!(
            !err.contains("Recording"),
            "{tag}: must fail before announcing a recording: {err}"
        );
        assert!(
            !dir.join("recordings").exists(),
            "{tag}: must not create a take directory"
        );
        assert!(
            !dir.join("newdumps").exists(),
            "{tag}: must not create the suggested folder"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_missing_out_or_script_is_refused_before_recording() {
    let dir = std::env::temp_dir().join(format!("gk-record-usage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let cases: &[(&str, &[&str])] = &[
        ("missing OUT after -e", &["--record", "0.1", "-e", "grid 2"]),
        (
            "missing OUT after run",
            &["--record", "0.1", "run", "tresillo.gk"],
        ),
        ("missing script and OUT", &["--record", "0.1", "-e"]),
    ];
    for (tag, args) in cases {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(Stdio::null())
            .args(*args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(
            err.contains("usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav"),
            "{tag}: {err}"
        );
        assert!(
            !err.contains("Recording"),
            "{tag}: must fail before announcing a recording: {err}"
        );
        assert!(
            !dir.join("recordings").exists(),
            "{tag}: must not create a take directory"
        );
        assert_eq!(
            std::fs::read_dir(&dir).expect("list dir").count(),
            0,
            "{tag}: must not create output files"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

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
fn script_without_e_names_the_real_command() {
    for (args, expected) in [
        (
            &["grid 2 | pick random", "../sample.wav", "t.wav"][..],
            "gk -e 'grid 2 | pick random' ../sample.wav t.wav",
        ),
        (
            &["pat tresillo", "../sample.wav", "t.wav"][..],
            "gk -e 'pat tresillo' ../sample.wav t.wav",
        ),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(expected), "{args:?}: {err}");
    }
    // A plain SOURCE OUT still gets the scriptless-render hint with a script to fill in.
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["song.wav", "out.wav"])
        .output()
        .expect("run the CLI");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("needs a script")
            && err.contains("gk -e 'grid 2 | pick random' song.wav out.wav"),
        "{err}"
    );
    // Paths with spaces are shell-quoted so the printed command runs when copied verbatim
    // (novice PROGRAM #2847).
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["my song.wav", "my out.wav"])
        .output()
        .expect("run the CLI");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("gk -e 'grid 2 | pick random' 'my song.wav' 'my out.wav'"),
        "{err}"
    );
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["grid 2", "my out.wav"])
        .output()
        .expect("run the CLI");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("gk -e 'grid 2' SOURCE 'my out.wav'"), "{err}");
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
        (
            "e-dump-leading",
            vec![
                "--dump-grains".into(),
                dir.join("e-dump-leading.log")
                    .to_string_lossy()
                    .into_owned(),
                "-e".into(),
                "grid 2".into(),
                fixture.into(),
                dir.join("e-dump-leading.wav")
                    .to_string_lossy()
                    .into_owned(),
            ],
        ),
        (
            "e-dump-trailing",
            vec![
                "-e".into(),
                "grid 2".into(),
                fixture.into(),
                dir.join("e-dump-trailing.wav")
                    .to_string_lossy()
                    .into_owned(),
                "--dump-grains".into(),
                dir.join("e-dump-trailing.log")
                    .to_string_lossy()
                    .into_owned(),
            ],
        ),
        (
            "run-dump-leading",
            vec![
                "--dump-grains".into(),
                dir.join("run-dump-leading.log")
                    .to_string_lossy()
                    .into_owned(),
                "run".into(),
                script_file.to_string_lossy().into_owned(),
                fixture.into(),
                dir.join("run-dump-leading.wav")
                    .to_string_lossy()
                    .into_owned(),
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
    // Leading `--dump-grains PATH` writes the same grain log as the trailing flag (not silently dropped).
    for tag in ["e-dump-leading", "e-dump-trailing", "run-dump-leading"] {
        let log = dir.join(format!("{tag}.log"));
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(!text.is_empty(), "{tag}: the grain log is written");
    }
    // `--record-device`/`--record-backend` without `--record` are refused the same way in either position.
    let rec_leading = dir.join("rec-leading.wav");
    let rec_trailing = dir.join("rec-trailing.wav");
    let rec_leading = rec_leading.to_string_lossy().into_owned();
    let rec_trailing = rec_trailing.to_string_lossy().into_owned();
    for (tag, args) in [
        (
            "leading-device",
            vec![
                "--record-device".to_string(),
                "no-such-device".to_string(),
                "-e".to_string(),
                "grid 2".to_string(),
                fixture.to_string(),
                rec_leading,
            ],
        ),
        (
            "trailing-device",
            vec![
                "-e".to_string(),
                "grid 2".to_string(),
                fixture.to_string(),
                rec_trailing,
                "--record-device".to_string(),
                "no-such-device".to_string(),
            ],
        ),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(
            err.contains("--record-device only applies with --record"),
            "{tag}: {err}"
        );
    }
    // `--play` before `repl` is kept (piped stdin rejects it for lack of a terminal, not as unknown).
    let repl_leading = dir.join("repl-leading");
    let repl_trailing = dir.join("repl-trailing");
    let repl_leading = repl_leading.to_string_lossy().into_owned();
    let repl_trailing = repl_trailing.to_string_lossy().into_owned();
    for (tag, args) in [
        (
            "leading-play",
            vec![
                "--play".to_string(),
                "repl".to_string(),
                fixture.to_string(),
                repl_leading,
            ],
        ),
        (
            "trailing-play",
            vec![
                "repl".to_string(),
                fixture.to_string(),
                repl_trailing,
                "--play".to_string(),
            ],
        ),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains("--play needs a terminal"), "{tag}: {err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pick_rejects_non_positive_values_and_names_the_number_error() {
    let dir = std::env::temp_dir().join(format!("gk-pick-range-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let out = dir.join("out.wav");
    let out = out.to_string_lossy().into_owned();
    let cases: &[(&str, &[&str], &str)] = &[
        ("zero", &["--pick", "0"], "--pick must be >= 1, not 0"),
        ("zero-inline", &["--pick=0"], "--pick must be >= 1, not 0"),
        ("negative", &["--pick", "-1"], "--pick must be >= 1, not -1"),
        (
            "not-a-number",
            &["--pick", "abc"],
            "--pick takes a number, not \"abc\"",
        ),
        (
            "overflow",
            &["--pick", "99999999999999999999999999999999999999999"],
            "--pick is too large, not \"99999999999999999999999999999999999999999\"",
        ),
        (
            "negative-overflow",
            &["--pick", "-99999999999999999999999999999999999999999"],
            "--pick must be >= 1, not -99999999999999999999999999999999999999999",
        ),
        (
            "fractional",
            &["--pick", "1.5"],
            "--pick must be a whole number >= 1, got \"1.5\" (e.g. --pick 2)",
        ),
        (
            "fraction-below-one",
            &["--pick=-1.5"],
            "--pick must be >= 1, not \"-1.5\" (e.g. --pick 2)",
        ),
        (
            "scientific",
            &["--pick", "1e2"],
            "--pick must be a whole number >= 1, got \"1e2\" (e.g. --pick 2)",
        ),
        (
            "nan",
            &["--pick", "NaN"],
            "--pick must be a finite whole number >= 1, got \"NaN\" (e.g. --pick 2)",
        ),
        (
            "infinite",
            &["--pick", "1e400"],
            "--pick must be a finite whole number >= 1, got \"1e400\" (e.g. --pick 2)",
        ),
        (
            "empty-inline",
            &["--pick="],
            "--pick needs a number >= 1 (e.g. --pick 2)",
        ),
        (
            "empty-word",
            &["--pick", ""],
            "--pick needs a number >= 1 (e.g. --pick 2)",
        ),
    ];
    for (tag, flag, want) in cases {
        let mut args: Vec<String> = flag.iter().map(|w| (*w).to_string()).collect();
        args.extend([
            "-e".to_string(),
            "grid 2".to_string(),
            fixture.to_string(),
            out.clone(),
        ]);
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
        assert!(
            !std::path::Path::new(&out).exists(),
            "{tag}: no output written"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lib_accepts_global_pick_and_low_memory_in_any_position() {
    let dir = std::env::temp_dir().join(format!("gk-lib-global-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let cases: &[(&str, &[&str], &[&str])] = &[
        ("plain", &[], &[]),
        ("lead-lowmem", &["--low-memory"], &[]),
        ("trail-lowmem", &[], &["--low-memory"]),
        ("lead-pick", &["--pick", "2"], &[]),
        ("trail-pick", &[], &["--pick", "2"]),
    ];
    for (tag, leading, trailing) in cases {
        let out = dir.join(format!("{tag}.wav"));
        let mut call: Vec<String> = leading.iter().map(|w| (*w).to_string()).collect();
        call.extend([
            "lib".to_string(),
            fixture.to_string(),
            out.to_string_lossy().into_owned(),
        ]);
        call.extend(trailing.iter().map(|w| (*w).to_string()));
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&call)
            .output()
            .expect("run the CLI");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{tag}: {err}");
        assert!(out.is_file(), "{tag}: the render is written");
    }
    let base = std::fs::read(dir.join("plain.wav")).expect("plain render");
    for tag in ["lead-lowmem", "trail-lowmem", "lead-pick", "trail-pick"] {
        let bytes = std::fs::read(dir.join(format!("{tag}.wav"))).expect("render");
        assert_eq!(base, bytes, "{tag}: flags do not change the render");
    }
    // An invalid `--pick` is refused in either position, not dropped when written before `lib`.
    for (tag, leading) in [("leading", true), ("trailing", false)] {
        let out = dir.join(format!("bad-{tag}.wav"));
        let mut call: Vec<String> = Vec::new();
        if leading {
            call.extend(["--pick".to_string(), "0".to_string()]);
        }
        call.extend([
            "lib".to_string(),
            fixture.to_string(),
            out.to_string_lossy().into_owned(),
        ]);
        if !leading {
            call.extend(["--pick".to_string(), "0".to_string()]);
        }
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&call)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains("--pick must be >= 1, not 0"), "{tag}: {err}");
        assert!(!out.exists(), "{tag}: no output written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn boolean_flags_refuse_inline_values_and_play_only_applies_to_repl() {
    let dir = std::env::temp_dir().join(format!("gk-bool-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let script = dir.join("grid.gk");
    std::fs::write(&script, "grid 2\n").expect("script file");
    let out = dir.join("out.wav");
    let out = out.to_string_lossy().into_owned();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI")
    };
    let out_s = out.as_str();
    let script_s = script.to_str().expect("utf8 script path");
    // No-value flags must not swallow an inline value (`--low-memory=1` used to run).
    let cases: &[(&[&str], &str)] = &[
        (
            &["--low-memory=1", "-e", "grid 2", fixture, out_s],
            "--low-memory takes no value",
        ),
        (
            &["--play=1", "-e", "grid 2", fixture, out_s],
            "--play takes no value",
        ),
        (&["--list-inputs=1"], "--list-inputs takes no value"),
        (
            &["--low-memory=1", "lib", fixture, out_s],
            "--low-memory takes no value",
        ),
        (
            &["--play=1", "lib", fixture, out_s],
            "--play takes no value",
        ),
    ];
    for (args, want) in cases {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(err.contains(want), "{args:?}: {err}");
        assert!(!dir.join("out.wav").exists(), "{args:?}: no output written");
    }
    // `--play` belongs to `gk repl`; the other commands refused it as "unknown flag" or ignored it.
    for args in [
        ["--play", "-e", "grid 2", fixture, out_s].as_slice(),
        ["-e", "grid 2", fixture, out_s, "--play"].as_slice(),
        ["run", script_s, fixture, out_s, "--play"].as_slice(),
        ["lib", fixture, out_s, "--play"].as_slice(),
        ["--play", "lib", fixture, out_s].as_slice(),
    ] {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains("--play only applies to gk repl"),
            "{args:?}: {err}"
        );
    }
    assert!(!std::path::Path::new(&out).exists(), "no output written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_inputs_works_in_lib_and_refuses_an_inline_value() {
    // `--list-inputs` lists capture sources and exits from every command form; with `gk lib` it
    // used to be refused as an unknown flag instead, while the other commands accepted it.
    let dir = std::env::temp_dir().join(format!("gk-lib-list-inputs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let out = dir.join("out.wav");
    let out_s = out.to_string_lossy().into_owned();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .args(args)
            .output()
            .expect("run the CLI")
    };
    for args in [
        ["--list-inputs", "lib"].as_slice(),
        ["lib", "--list-inputs"].as_slice(),
        ["--list-inputs", "lib", fixture, out_s.as_str()].as_slice(),
        ["lib", "--list-inputs", fixture, out_s.as_str()].as_slice(),
    ] {
        let got = run(args);
        let stdout = String::from_utf8_lossy(&got.stdout);
        let err = String::from_utf8_lossy(&got.stderr);
        // Linux with no PATH backend exits 1; macOS and Windows always have the native rung (0).
        assert!(
            matches!(got.status.code(), Some(0) | Some(1)),
            "{args:?}: {err}"
        );
        assert!(
            stdout.contains("capture backends (best first):"),
            "{args:?}: {stdout}"
        );
        assert!(
            !err.contains("unknown flag") && !err.contains("cannot read source"),
            "{args:?}: {err}"
        );
    }
    assert!(!out.exists(), "listing writes no render");
    for args in [
        ["--list-inputs=1", "lib"].as_slice(),
        ["lib", "--list-inputs=1"].as_slice(),
    ] {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains("--list-inputs takes no value"),
            "{args:?}: {err}"
        );
    }
    let got = run(&["--list-inputs", "lib", "--bogus"]);
    assert_eq!(got.status.code(), Some(2));
    let err = String::from_utf8_lossy(&got.stderr);
    assert!(err.contains("unknown flag --bogus"), "{err}");
    // Extra words past SOURCE OUT are still refused; the listing must not run and mask them.
    for args in [
        ["--list-inputs", "lib", fixture, out_s.as_str(), "extra"].as_slice(),
        ["lib", "--list-inputs", fixture, out_s.as_str(), "extra"].as_slice(),
        ["lib", fixture, out_s.as_str(), "extra", "--list-inputs"].as_slice(),
    ] {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let stdout = String::from_utf8_lossy(&got.stdout);
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains("unexpected extra word after OUT: 'extra'"),
            "{args:?}: {err}"
        );
        assert!(
            !stdout.contains("capture backends"),
            "{args:?}: no listing on the refusal: {stdout}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_inputs_refuses_extra_words_past_out_in_every_command_form() {
    let dir = std::env::temp_dir().join(format!("gk-list-inputs-extras-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let out = dir.join("out.wav");
    let out_s = out.to_string_lossy().into_owned();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .args(args)
            .output()
            .expect("run the CLI")
    };
    for (args, after) in [
        (
            ["--list-inputs", fixture, out_s.as_str(), "extra"].as_slice(),
            "OUT",
        ),
        (
            [fixture, out_s.as_str(), "extra", "--list-inputs"].as_slice(),
            "OUT",
        ),
        (
            [
                "--list-inputs",
                "-e",
                "grid 1",
                fixture,
                out_s.as_str(),
                "extra",
            ]
            .as_slice(),
            "OUT",
        ),
        (
            [
                "-e",
                "grid 1",
                fixture,
                out_s.as_str(),
                "extra",
                "--list-inputs",
            ]
            .as_slice(),
            "OUT",
        ),
        (
            [
                "--list-inputs",
                "run",
                "s.gk",
                fixture,
                out_s.as_str(),
                "extra",
            ]
            .as_slice(),
            "OUT",
        ),
        (
            ["--list-inputs", "repl", fixture, "takes", "extra"].as_slice(),
            "OUTDIR",
        ),
        (
            [
                "--list-inputs",
                "--record",
                "1",
                "-e",
                "grid 1",
                out_s.as_str(),
                "extra",
            ]
            .as_slice(),
            "OUT",
        ),
    ] {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let stdout = String::from_utf8_lossy(&got.stdout);
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains(&format!("unexpected extra word after {after}: 'extra'")),
            "{args:?}: {err}"
        );
        assert!(
            !stdout.contains("capture backends"),
            "{args:?}: no listing on the refusal: {stdout}"
        );
    }
    // An empty --dump-grains value is refused before the listing, not ignored.
    for args in [
        ["--list-inputs", "--dump-grains", ""].as_slice(),
        ["--list-inputs", "--dump-grains="].as_slice(),
        ["--list-inputs", "--dump-grains", "", "--record", "1"].as_slice(),
        [
            "--list-inputs",
            "--dump-grains",
            "",
            "-e",
            "grid 1",
            fixture,
            out_s.as_str(),
        ]
        .as_slice(),
    ] {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let stdout = String::from_utf8_lossy(&got.stdout);
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains("--dump-grains needs a PATH"),
            "{args:?}: {err}"
        );
        assert!(
            !stdout.contains("capture backends"),
            "{args:?}: no listing on the refusal: {stdout}"
        );
    }
    // A partial positional (a lone SOURCE, script+SOURCE with no OUT, `repl` with no OUTDIR)
    // used to list silently; it is now refused with the command's missing-argument message.
    for (args, needle) in [
        (
            ["--list-inputs", fixture].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
        (
            ["--list-inputs", "lib", fixture].as_slice(),
            "gk lib SOURCE is missing OUT.wav: name the audio output file after SOURCE:",
        ),
        (
            ["--list-inputs", "-e"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav   (SCRIPT - reads stdin)",
        ),
        (
            ["--list-inputs", "run"].as_slice(),
            "usage: gk run FILE SOURCE OUT.wav   (FILE - reads stdin)",
        ),
        (
            ["--list-inputs", "-e", "grid 1"].as_slice(),
            "is missing SOURCE and OUT.wav:",
        ),
        (
            ["--list-inputs", "-e", "grid 1", fixture].as_slice(),
            "SOURCE is missing OUT.wav: name the audio output file after SOURCE:",
        ),
        (
            ["--list-inputs", "run", "s.gk"].as_slice(),
            "is missing SOURCE and OUT.wav:",
        ),
        (
            ["--list-inputs", "run", "s.gk", fixture].as_slice(),
            "SOURCE is missing OUT.wav: name the audio output file after SOURCE:",
        ),
        (
            ["--list-inputs", "repl"].as_slice(),
            "is missing SOURCE and OUTDIR:",
        ),
        (
            ["--list-inputs", "repl", fixture].as_slice(),
            "SOURCE is missing OUTDIR: name the folder for takes after SOURCE:",
        ),
        (
            ["--list-inputs", "--record", "1", "-e", "grid 1"].as_slice(),
            "usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav",
        ),
        (
            ["--list-inputs", "--record", "1", "s.gk"].as_slice(),
            "usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav",
        ),
    ] {
        let got = run(args);
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let stdout = String::from_utf8_lossy(&got.stdout);
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(err.contains(needle), "{args:?}: {err}");
        assert!(
            !stdout.contains("capture backends"),
            "{args:?}: no listing on the refusal: {stdout}"
        );
    }
    // Valid forms still list: no positionals or the full SOURCE/OUT pair for each command.
    for args in [
        ["--list-inputs"].as_slice(),
        ["--list-inputs", fixture, out_s.as_str()].as_slice(),
        ["--list-inputs", "lib"].as_slice(),
        ["--list-inputs", "lib", fixture, out_s.as_str()].as_slice(),
        ["--list-inputs", "-e", "grid 1", fixture, out_s.as_str()].as_slice(),
        ["--list-inputs", "run", "s.gk", fixture, out_s.as_str()].as_slice(),
        ["--list-inputs", "repl", fixture, "takes"].as_slice(),
        ["--list-inputs", "--record", "1", "s.gk", out_s.as_str()].as_slice(),
        [
            "--list-inputs",
            "--record",
            "1",
            "-e",
            "grid 1",
            out_s.as_str(),
        ]
        .as_slice(),
    ] {
        let got = run(args);
        let stdout = String::from_utf8_lossy(&got.stdout);
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            matches!(got.status.code(), Some(0) | Some(1)),
            "{args:?}: {err}"
        );
        assert!(
            stdout.contains("capture backends (best first):"),
            "{args:?}: {stdout}"
        );
    }
    assert!(!out.exists(), "listing writes no render");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn leading_single_dash_unknown_flags_are_refused_with_the_script_hint() {
    // docs/language.md: any word starting with `-` (other than the `-` stdin placeholder) before
    // `--` is an unknown flag. Leading `-x` used to reach the `-e` hint or dispatch instead.
    let dir = std::env::temp_dir().join(format!("gk-dash-flag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let out = dir.join("out.wav");
    let out_s = out.to_string_lossy().into_owned();
    let cases: &[&[&str]] = &[
        &["-x"],
        &["-x", "-e", "grid 2", fixture, &out_s],
        &["--low-memory", "-x", "-e", "grid 2", fixture, &out_s],
        &["-x", "lib", fixture, &out_s],
        &["--low-memory", "-x", "repl", fixture, &out_s],
    ];
    for args in cases {
        let got = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(*args)
            .output()
            .expect("run the CLI");
        assert_eq!(got.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&got.stderr);
        assert!(
            err.contains("unknown flag -x"),
            "{args:?}: expected unknown flag -x, got {err:?}"
        );
        assert!(
            !err.contains("missing -e"),
            "{args:?}: no dispatch hint expected: {err:?}"
        );
    }
    assert!(!out.exists(), "no output written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn leading_help_prints_the_named_command_usage_and_global_help_otherwise() {
    let global = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI")
    };
    // Words that are not a command (a script path, a removed front end or a flag) keep the
    // top-level help: help still wins over the `.gk` hint and the removed notices.
    for args in [
        ["--help", "some.gk"].as_slice(),
        ["--help", "amc"].as_slice(),
        ["--help", "cut"].as_slice(),
        ["--help", "--tui"].as_slice(),
        ["--tui", "--help"].as_slice(),
    ] {
        let run = global(args);
        let out = String::from_utf8_lossy(&run.stdout);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(0), "{args:?}: {err}");
        assert!(
            out.starts_with("Granular rhythm-driven resynthesis") && out.contains("Usage: gk -e"),
            "{args:?}: global help expected, got {out:?}"
        );
        assert!(
            out.contains("@ 25..50") && out.contains("from C..D"),
            "{args:?}: help teaches ranges: {out:?}"
        );
    }
    // A known command after a leading help word gets that command's own usage (`gk --help run`
    // as well as `gk run --help`).
    for (args, want) in [
        (
            ["--help", "-e"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
        (
            ["-h", "run"].as_slice(),
            "usage: gk run FILE SOURCE OUT.wav",
        ),
        (
            ["--help", "repl"].as_slice(),
            "usage: gk repl [--play] SOURCE OUTDIR",
        ),
        (
            ["--low-memory", "--help", "run"].as_slice(),
            "usage: gk run FILE SOURCE OUT.wav",
        ),
        (["--help", "patterns"].as_slice(), "usage: gk patterns"),
        (["--help", "lib"].as_slice(), "gk lib —"),
        (["-h", "lib"].as_slice(), "gk lib —"),
    ] {
        let run = global(args);
        let out = String::from_utf8_lossy(&run.stdout);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(0), "{args:?}: {err}");
        assert!(
            out.starts_with(want),
            "{args:?}: command usage expected ({want:?}), got {out:?}"
        );
        assert!(
            !out.contains("Granular rhythm-driven resynthesis"),
            "{args:?}: global help printed instead of command usage: {out:?}"
        );
    }
    // `gk lib --help` still asks the lib command for its own help, also after a leading or
    // intervening global option (`--low-memory`, `--pick N`).
    for args in [
        ["lib", "--help"].as_slice(),
        ["lib", "-h"].as_slice(),
        ["--low-memory", "lib", "--help"].as_slice(),
        ["--pick", "2", "lib", "--help"].as_slice(),
        ["lib", "--low-memory", "--help"].as_slice(),
    ] {
        let run = global(args);
        let out = String::from_utf8_lossy(&run.stdout);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(0), "{args:?}: {err}");
        assert!(
            out.starts_with("gk lib —"),
            "{args:?}: lib help expected: {out:?}"
        );
        assert!(!err.contains("unknown flag"), "{args:?}: {err:?}");
    }
    // `--tui` alone still names its removal.
    let run = global(&["--tui"]);
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2));
    assert!(err.contains("terminal UI was removed"), "{err:?}");
}

#[test]
fn script_command_help_after_the_command_word_names_that_command() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI")
    };
    for (args, want) in [
        (
            ["-e", "--help"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
        (
            ["-e", "-h"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
        (
            ["run", "--help"].as_slice(),
            "usage: gk run FILE SOURCE OUT.wav",
        ),
        (
            ["run", "-h"].as_slice(),
            "usage: gk run FILE SOURCE OUT.wav",
        ),
        (
            ["repl", "--help"].as_slice(),
            "usage: gk repl [--play] SOURCE OUTDIR",
        ),
        (
            ["repl", "-h"].as_slice(),
            "usage: gk repl [--play] SOURCE OUTDIR",
        ),
        (
            ["--low-memory", "-e", "--help"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
        (
            ["repl", "--play", "--help"].as_slice(),
            "usage: gk repl [--play] SOURCE OUTDIR",
        ),
        (
            ["repl", "--play", "-h"].as_slice(),
            "usage: gk repl [--play] SOURCE OUTDIR",
        ),
        (
            ["--play", "repl", "--help"].as_slice(),
            "usage: gk repl [--play] SOURCE OUTDIR",
        ),
        (
            ["-e", "--low-memory", "--help"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
        (
            ["run", "--low-memory", "--help"].as_slice(),
            "usage: gk run FILE SOURCE OUT.wav",
        ),
        (
            ["-e", "--dump-grains", "log.txt", "--help"].as_slice(),
            "usage: gk -e 'SCRIPT' SOURCE OUT.wav",
        ),
    ] {
        let out = run(args);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
        assert!(
            stdout.starts_with(want),
            "{args:?}: command usage expected, got {stdout:?}"
        );
        assert!(
            !stdout.contains("Granular rhythm-driven resynthesis"),
            "{args:?}: global help printed instead of command usage: {stdout:?}"
        );
    }
    // A leading help word before `-e` names the `-e` command's usage too, not the global help.
    let out = run(&["--help", "-e"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0));
    assert!(
        stdout.starts_with("usage: gk -e 'SCRIPT' SOURCE OUT.wav"),
        "`-e` usage expected for `gk --help -e`: {stdout:?}"
    );
}

#[test]
fn record_help_describes_the_live_take_form() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(args)
            .output()
            .expect("run the CLI")
    };
    for args in [
        ["--record", "0.1", "--help"].as_slice(),
        ["--record", "0.1", "-h"].as_slice(),
        ["--record", "0.1", "-e", "--help"].as_slice(),
        ["--record", "0.1", "run", "--help"].as_slice(),
        ["--help", "--record"].as_slice(),
    ] {
        let out = run(args);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
        assert!(
            stdout.starts_with("usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav"),
            "{args:?}: record usage expected, got {stdout:?}"
        );
        assert!(
            !stdout.contains("Granular rhythm-driven resynthesis"),
            "{args:?}: global help printed instead of record usage: {stdout:?}"
        );
    }
}

#[test]
fn duplicate_single_valued_flags_are_refused_before_recording_or_writing() {
    let dir = std::env::temp_dir().join(format!("gk-dup-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let out = dir.join("out.wav");
    let out = out.to_string_lossy().into_owned();
    let cases: &[(&str, &[&str], &str)] = &[
        (
            "pick",
            &["--pick", "1", "--pick", "2"],
            "--pick given twice",
        ),
        (
            "pick-inline",
            &["--pick=1", "--pick", "2"],
            "--pick given twice",
        ),
        (
            "record",
            &["--record", "0.1", "--record", "0.1"],
            "--record given twice",
        ),
        (
            "record-inline",
            &["--record=0.1", "--record=0.1"],
            "--record given twice",
        ),
        (
            "record-device",
            &[
                "--record",
                "0.1",
                "--record-device",
                "a",
                "--record-device",
                "b",
            ],
            "--record-device given twice",
        ),
        (
            "record-backend",
            &[
                "--record",
                "0.1",
                "--record-backend",
                "ffmpeg",
                "--record-backend",
                "arecord",
            ],
            "--record-backend given twice",
        ),
        (
            "dump-grains",
            &["--dump-grains", "a.tsv", "--dump-grains", "b.tsv"],
            "--dump-grains given twice",
        ),
        (
            "dump-grains-missing-value",
            &["--dump-grains", "a.tsv", "--dump-grains"],
            "--dump-grains given twice",
        ),
    ];
    for (tag, flags, want) in cases {
        let mut args: Vec<String> = flags.iter().map(|w| (*w).to_string()).collect();
        if !flags
            .iter()
            .any(|w| *w == "--record" || w.starts_with("--record="))
        {
            args.extend([
                "-e".to_string(),
                "grid 2".to_string(),
                fixture.to_string(),
                out.clone(),
            ]);
        } else {
            args.extend(["-e".to_string(), "grid 2".to_string(), out.clone()]);
        }
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
        assert!(
            !std::path::Path::new(&out).exists(),
            "{tag}: no output written"
        );
        assert!(
            !dir.join("recordings").exists(),
            "{tag}: the mic was never opened"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lib_reports_out_of_range_integer_flags_as_too_large() {
    let dir = std::env::temp_dir().join(format!("gk-lib-overflow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/cut_fixture_stereo_22050.wav"
    );
    let out = dir.join("out.wav");
    let out = out.to_string_lossy().into_owned();
    let huge = "99999999999999999999999999999999999999999";
    let cases: &[(&str, &[&str], &str)] = &[
        ("clusters", &["--clusters", huge], "--clusters is too large"),
        ("seed", &["--seed", huge], "--seed is too large"),
        (
            "slice-negative-overflow",
            &["--slice", "-99999999999999999999999999999999999999999"],
            "--slice length must be above 0",
        ),
    ];
    for (tag, flag, want) in cases {
        let mut args = vec!["lib".to_string(), fixture.to_string(), out.clone()];
        args.extend(flag.iter().map(|w| (*w).to_string()));
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
        assert!(!err.contains("takes"), "{tag}: {err}");
        assert!(
            !std::path::Path::new(&out).exists(),
            "{tag}: no output written"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_seconds_that_is_not_a_number_before_the_script_command_is_refused_as_seconds() {
    // `gk --record 15s -e 'grid 1' out.wav` and the `run` spelling: `15s` did not parse as
    // seconds, so the option parser left it positional and the record branch used to report
    // "extra words after OUT: 'grid 1', 'out.wav'" instead of naming the bad seconds value.
    let dir = std::env::temp_dir().join(format!("gk-record-badsecs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("take.wav");
    let out = out.to_string_lossy().into_owned();
    let cases: &[(&str, &[&str], &str)] = &[
        (
            "suffix-e",
            &["--record", "15s", "-e", "grid 1"],
            "--record takes seconds, not \"15s\"",
        ),
        (
            "word-e",
            &["--record", "abc", "-e", "grid 1"],
            "--record takes seconds, not \"abc\"",
        ),
        (
            "suffix-run",
            &["--record", "15s", "run", "missing.gk"],
            "--record takes seconds, not \"15s\"",
        ),
        (
            "suffix-shorthand",
            &["--record", "5s", "grid 1"],
            "--record takes seconds, not \"5s\"",
        ),
    ];
    for (tag, prefix, want) in cases {
        let mut args: Vec<String> = prefix.iter().map(|w| (*w).to_string()).collect();
        args.push(out.clone());
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        assert_eq!(run.status.code(), Some(2), "{tag}");
        let err = String::from_utf8_lossy(&run.stderr);
        assert!(err.contains(want), "{tag}: {err}");
        assert!(!err.contains("unexpected extra"), "{tag}: {err}");
    }
    assert!(
        !dir.join("recordings").exists(),
        "bad seconds must not open the mic or create a take directory"
    );
    assert!(!std::path::Path::new(&out).exists(), "no output written");
    let _ = std::fs::remove_dir_all(&dir);
}
