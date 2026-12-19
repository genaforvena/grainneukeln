//! `--` ends options, so a SOURCE, OUT, OUTDIR or script whose name starts with `--` can be
//! passed to `gk -e`, `gk run`, `gk repl` and `gk lib`; an unknown `--flag` before `--` is still
//! refused.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Mono 16-bit 22050 Hz silent WAV of `frames` zero samples (44-byte header).
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gk-dashdash-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn gk(dir: &Path, args: &[&str], stdin: Option<&str>) -> (Option<i32>, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_gk"));
    cmd.current_dir(dir).args(args);
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("the CLI runs");
    if let Some(text) = stdin {
        child
            .stdin
            .as_mut()
            .expect("piped stdin")
            .write_all(text.as_bytes())
            .expect("write stdin");
    }
    let out = child.wait_with_output().expect("the CLI finishes");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn dash_prefixed_source_and_output_work_after_double_dash() {
    let dir = temp_dir("exprun");
    let src = dir.join("--src.wav");
    write_silent_wav(&src, 44100);
    let before = std::fs::read(&src).expect("read source");

    let (code, err) = gk(
        &dir,
        &["-e", "grid 2", "--", "--src.wav", "--out.wav"],
        None,
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("--out.wav").is_file(), "OUT written literally");
    assert!(dir.join("--out.mp3").is_file(), "MP3 written literally");
    assert_eq!(std::fs::read(&src).expect("read source"), before);

    std::fs::write(dir.join("--script.gk"), "grid 2\n").expect("script file");
    let (code, err) = gk(
        &dir,
        &["run", "--", "--script.gk", "--src.wav", "--runout.wav"],
        None,
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("--runout.wav").is_file());

    let (code, err) = gk(&dir, &["lib", "--", "--src.wav", "--libout.wav"], None);
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("--libout.wav").is_file());

    let (code, err) = gk(
        &dir,
        &["repl", "--", "--src.wav", "--takes"],
        Some("grid 1\n:q\n"),
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("--takes/001.wav").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dash_prefixed_source_named_like_flags_is_data_after_double_dash() {
    let dir = temp_dir("flagpaths");
    write_silent_wav(&dir.join("--help"), 44100);
    let (code, err) = gk(&dir, &["-e", "grid 2", "--", "--help", "helpout.wav"], None);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("cannot read source --help"),
        "--help after -- is a SOURCE, not the help flag: {err}"
    );

    write_silent_wav(&dir.join("--tui"), 44100);
    let (code, err) = gk(&dir, &["-e", "grid 2", "--", "--tui", "tuiout.wav"], None);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("cannot read source --tui"),
        "--tui after -- is a SOURCE, not the removed TUI: {err}"
    );

    // `gk lib` used to scan every word for `-h`/`--help` before parsing, so `-- --help` printed
    // help instead of taking `--help` as the OUT word (the `--` rule says every later word is a path).
    write_silent_wav(&dir.join("--libsrc.wav"), 44100);
    let (code, err) = gk(&dir, &["lib", "--", "--libsrc.wav", "--help"], None);
    assert_eq!(code, Some(0), "{err}");
    assert!(
        dir.join("--help.wav").is_file() && dir.join("--help.mp3").is_file(),
        "OUT --help after -- is written literally, not read as the help flag: {err}"
    );

    write_silent_wav(&dir.join("--replsrc.wav"), 44100);
    let (code, err) = gk(
        &dir,
        &["repl", "--", "--replsrc.wav", "-e"],
        Some("grid 1\n:q\n"),
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("-e/001.wav").is_file(), "OUTDIR -e is a path");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unknown_flag_before_double_dash_is_still_refused() {
    let dir = temp_dir("bogus");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let (code, err) = gk(
        &dir,
        &["-e", "grid 2", "--bogus", "src.wav", "out.wav"],
        None,
    );
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("unknown flag --bogus"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn script_hint_after_double_dash_points_at_run_and_dash_paths_get_usage() {
    let dir = temp_dir("hintdash");
    // A `.gk` file after `--` is a script path, not inline script text: `gk -- typo.gk a.wav`
    // used to suggest `gk -e 'grid 2 | pick random' typo.gk a.wav`, reading the script as audio.
    for (args, want) in [
        (
            &["--", "typo.gk", "a.wav"][..],
            "gk run typo.gk SOURCE OUT.wav",
        ),
        (
            &["--", "typo.gk", "a.wav", "out.wav"][..],
            "gk run typo.gk SOURCE OUT.wav",
        ),
        (
            &["--", "-typo.gk", "a.wav", "out.wav"][..],
            "gk run -- -typo.gk SOURCE OUT.wav",
        ),
        (
            &["--", "--typo.gk", "a.wav"][..],
            "gk run -- --typo.gk SOURCE OUT.wav",
        ),
    ] {
        let (code, err) = gk(&dir, args, None);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(
            err.contains("is a gk script") && err.contains(want),
            "{args:?}: expected the run hint {want:?}, got {err}"
        );
        assert!(
            !err.contains("missing -e") && !err.contains("needs a script"),
            "{args:?}: script path given as an inline-script example: {err}"
        );
    }
    // A dash-prefixed first positional (only possible after `--`) is a path, not a script to quote
    // into `-e`; `gk -e '-x' ...` could never run as printed.
    for args in [
        &["--", "-x", "a.wav", "out.wav"][..],
        &["--", "-e", "grid 2", "a.wav", "out.wav"][..],
    ] {
        let (code, err) = gk(&dir, args, None);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(
            err.starts_with("usage: gk -e 'SCRIPT' SOURCE OUT.wav"),
            "{args:?}: expected the plain usage line, got {err}"
        );
        assert!(
            !err.contains("is missing -e before the script"),
            "{args:?}: dash-prefixed path quoted as a script: {err}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_takes_a_gk_file_as_the_script_shorthand_before_and_after_double_dash() {
    let dir = temp_dir("recordscript");
    // `gk --record 0.1 foo.gk out.wav` and the `--` spelling mean "record a take, run foo.gk over
    // it". The `.gk` run hint used to fire first and send the user to `gk run`, never the record
    // branch; that branch reads the script (and refuses a missing one) before opening the mic.
    for args in [
        &["--record", "0.1", "missing.gk", "take.wav"][..],
        &["--record", "0.1", "--", "missing.gk", "take.wav"][..],
    ] {
        let (code, err) = gk(&dir, args, None);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(
            !err.contains("is a gk script"),
            "{args:?}: record shorthand taken for a bare script path: {err}"
        );
        assert!(
            err.contains("cannot read script missing.gk"),
            "{args:?}: expected the record branch to read the script, got {err}"
        );
        assert!(
            !dir.join("recordings").exists(),
            "{args:?}: no take directory may be created before the script reads"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_does_not_take_a_command_word_from_after_double_dash() {
    let dir = temp_dir("recorddash");
    // `--record 1 -- -e 'grid 2' take.wav`: `-e` is positional data after `--`, so this is three
    // positional words (usage), not the `--record -e SCRIPT OUT` form. It used to open the mic.
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&dir)
        .args(["--record", "0.1", "--", "-e", "grid 2", "take.wav"])
        .stdin(Stdio::null())
        .output()
        .expect("the CLI runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout={stdout} stderr={stderr}"
    );
    assert!(
        stderr.contains("usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav"),
        "{stderr}"
    );
    assert!(
        !stdout.contains("Recording"),
        "must refuse before opening the mic: {stdout}"
    );
    assert!(
        !dir.join("recordings").exists(),
        "no take directory is created for a usage error"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn consumed_option_values_are_paths_not_help_or_double_dash() {
    // `--dump-grains --`: the `--` is the grain-log PATH, not the end of options; SOURCE and OUT
    // after it still run the script.
    let dir = temp_dir("valueterm");
    write_silent_wav(&dir.join("src.wav"), 44100);
    let (code, err) = gk(
        &dir,
        &["-e", "grid 2", "--dump-grains", "--", "src.wav", "out.wav"],
        None,
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("out.wav").is_file(), "OUT written: {err}");
    assert!(
        dir.join("--").is_file(),
        "grain log written to the literal -- path"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // `--dump-grains --help`: `--help` is the grain-log PATH, not a help request, in the script
    // form both trailing and leading, and in `gk lib`.
    for (tag, args) in [
        (
            "trailing",
            &[
                "-e",
                "grid 2",
                "src.wav",
                "out.wav",
                "--dump-grains",
                "--help",
            ][..],
        ),
        (
            "leading",
            &[
                "--dump-grains",
                "--help",
                "-e",
                "grid 2",
                "src.wav",
                "out.wav",
            ][..],
        ),
        (
            "lib",
            &["lib", "src.wav", "out.wav", "--dump-grains", "--help"][..],
        ),
    ] {
        let dir = temp_dir(&format!("valuehelp-{tag}"));
        write_silent_wav(&dir.join("src.wav"), 44100);
        let (code, err) = gk(&dir, args, None);
        assert_eq!(code, Some(0), "{tag}: {err}");
        assert!(
            dir.join("out.wav").is_file(),
            "{tag}: help printed instead of rendering: {err}"
        );
        assert!(
            dir.join("--help").is_file(),
            "{tag}: grain log written to the literal --help path: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // `--record-device --`: the `--` is the device value, so `-e` is still the script command.
    let dir = temp_dir("devicedash");
    let (code, err) = gk(
        &dir,
        &["--record", "1", "--record-device", "--", "-e", "grid 2", ""],
        None,
    );
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("OUT is empty"),
        "reached the record OUT check: {err}"
    );
    assert!(
        !err.contains("usage: gk --record"),
        "`--` consumed as the device value is not the option terminator: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // A consumed option value never triggers the help, removed TUI or repl-only scans.
    let dir = temp_dir("valuescans");
    let (code, err) = gk(
        &dir,
        &[
            "--record-device",
            "--help",
            "-e",
            "grid 2",
            "src.wav",
            "out.wav",
        ],
        None,
    );
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("--record-device only applies with --record"),
        "`--help` as a device value is not a help request: {err}"
    );
    let (code, err) = gk(
        &dir,
        &[
            "--record",
            "1",
            "--record-device",
            "--play",
            "-e",
            "grid 2",
            "",
        ],
        None,
    );
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("OUT is empty"),
        "`--play` as a device value is not a repl-only flag: {err}"
    );
    write_silent_wav(&dir.join("src.wav"), 44100);
    let (code, err) = gk(&dir, &["--dump-grains", "-e", "src.wav", "out.wav"], None);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("needs a script"),
        "`-e` as a grain-log path is not a misplaced script flag: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // A global flag after a `--` consumed as the grain-log path is still a global flag: the option
    // terminator has not been seen, so the language reader must not report `unknown flag`.
    let dir = temp_dir("valuedashglobal");
    write_silent_wav(&dir.join("src.wav"), 44100);
    let (code, err) = gk(
        &dir,
        &[
            "-e",
            "grid 2",
            "--dump-grains",
            "--",
            "--low-memory",
            "src.wav",
            "out.wav",
        ],
        None,
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(dir.join("out.wav").is_file(), "OUT written: {err}");
    assert!(
        dir.join("--").is_file(),
        "grain log written to the literal -- path"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
