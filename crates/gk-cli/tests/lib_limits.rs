//! `gk lib` bounds extreme flag values instead of asking for an impossible buffer:
//! a slice longer than the source clamps to the source's end (like the script's `slice`), and a
//! tiny `--speed` or `--tempo` is refused with exit 2 before `change_tempo` sizes its buffers.

use std::path::{Path, PathBuf};
use std::process::Command;

fn write_silent_wav(path: &Path, frames: u32) {
    write_silent_wav_at(path, frames, 22050);
}

fn write_silent_wav_at(path: &Path, frames: u32, rate: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

fn run_lib(base: &Path, extra: &[&str]) -> std::process::Output {
    let src = base.join("src.wav");
    write_silent_wav(&src, 22050);
    let out = base.join("out.wav");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_gk"));
    cmd.arg("lib").arg(&src).arg(&out);
    cmd.args(extra);
    cmd.output().expect("the CLI runs")
}

fn run_lib_flags_first(base: &Path, extra: &[&str]) -> std::process::Output {
    let src = base.join("src.wav");
    write_silent_wav(&src, 22050);
    let out = base.join("out.wav");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_gk"));
    cmd.arg("lib").args(extra).arg(&src).arg(&out);
    cmd.output().expect("the CLI runs")
}

fn temp_base(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("gk-lib-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp dir");
    base
}

#[test]
fn a_slice_longer_than_the_source_clamps_with_a_note() {
    let base = temp_base("slice");
    let run = run_lib(&base, &["--slice", "999999999999"]);
    assert!(run.status.success(), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("longer than the source (1000 ms)"),
        "the clamp is named: {stderr:?}"
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains("22050 frames"),
        "one source-length grain, not an exabyte buffer: {stdout:?}"
    );
    assert!(base.join("out.wav").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_overflowing_all_digit_slice_clamps_like_the_script() {
    for written in ["999999999999999999999999", "999999999999999999999999ms"] {
        let base = temp_base("slice-overflow");
        let run = run_lib(&base, &["--slice", written]);
        assert!(run.status.success(), "{written}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains(&format!(
                "note: --slice {written} is longer than the source (1000 ms)"
            )) && !stderr.contains("too large"),
            "{written}: {stderr:?}"
        );
        let stdout = String::from_utf8_lossy(&run.stdout);
        assert!(
            stdout.contains("22050 frames"),
            "{written}: one source-length grain: {stdout:?}"
        );
        assert!(base.join("out.wav").exists(), "{written}: output written");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn a_degraded_lib_run_prints_its_note_on_stderr() {
    let base = temp_base("degraded-note");
    let run = run_lib(&base, &["--clusters", "100"]);
    assert!(run.status.success(), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("note: degraded run:"),
        "the degraded note belongs on stderr like every other note: {stderr:?}"
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        !stdout.contains("note:"),
        "stdout carries only the result line: {stdout:?}"
    );
    assert!(stdout.contains("wrote"), "{stdout:?}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_tiny_or_non_whole_relative_slice_is_refused_before_rendering() {
    let base = temp_base("slice-zero");
    for (tag, flag, want) in [
        (
            "divide",
            "/1000000",
            "--slice /N is shorter than 1 ms, you wrote /1000000 (try --slice /4)",
        ),
        (
            "times",
            "*1e-300",
            "--slice *N needs N as a positive whole number, not '1e-300' (try --slice *4)",
        ),
    ] {
        let run = run_lib(&base, &["--slice", flag]);
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(!base.join("out.wav").exists(), "{tag}: nothing written");
        assert!(!base.join("out.mp3").exists(), "{tag}: nothing written");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_slice_shorter_than_one_frame_at_a_low_rate_is_refused_instead_of_writing_empty_audio() {
    let base = temp_base("slice-zero-frames");
    let out = base.join("out.wav");
    for (tag, frames, rate, flag) in [
        ("default at 1 Hz", 1, 1, "*1"),
        ("1 ms at 400 Hz", 400, 400, "1ms"),
    ] {
        let src = base.join(format!("src-{frames}.wav"));
        write_silent_wav_at(&src, frames, rate);
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("lib")
            .arg(&src)
            .arg(&out)
            .args(["--slice", flag])
            .output()
            .expect("the CLI runs");
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains(&format!("shorter than one frame at {rate} Hz"))
                && stderr.contains(&format!("--slice {flag}")),
            "{tag}: {stderr:?}"
        );
        assert!(!out.exists(), "{tag}: nothing written");
        assert!(!base.join("out.mp3").exists(), "{tag}: nothing written");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_non_finite_slice_form_names_finiteness_and_huge_forms_keep_the_written_text() {
    let base = temp_base("slice-forms");
    for (tag, flag, want) in [
        (
            "divisor",
            "/1e309",
            "--slice /N needs N as a positive finite whole number, got '1e309' (try --slice /4)",
        ),
        (
            "times",
            "*1e309",
            "--slice *N needs N as a positive finite whole number, got '1e309' (try --slice *4)",
        ),
    ] {
        let run = run_lib(&base, &["--slice", flag]);
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(!base.join("out.wav").exists(), "{tag}: nothing written");
    }
    let huge = "*999999999999999999999999";
    let run = run_lib(&base, &["--slice", huge]);
    assert!(run.status.success(), "huge slice clamps: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains(&format!(
            "note: --slice {huge} is longer than the source (1000 ms)"
        )) && !stderr.contains("9223372036854775807"),
        "{stderr:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn relative_slice_forms_require_a_positive_whole_number_like_the_script() {
    let base = temp_base("slice-relative");
    for (tag, flag, want) in [
        (
            "zero divisor",
            "/0",
            "--slice /N needs N above 0, not 0 (try --slice /4)",
        ),
        (
            "negative divisor",
            "/-1",
            "--slice /N needs N above 0, not -1 (try --slice /4)",
        ),
        (
            "negative zero divisor",
            "/-0",
            "--slice /N needs N above 0, not 0 (try --slice /4)",
        ),
        (
            "zero beats",
            "*0",
            "--slice *N needs N above 0, not 0 (try --slice *4)",
        ),
        (
            "negative beats",
            "*-1",
            "--slice *N needs N above 0, not -1 (try --slice *4)",
        ),
        (
            "exponent divisor",
            "/1e2",
            "--slice /N needs N as a positive whole number, not '1e2' (try --slice /4)",
        ),
        (
            "fractional divisor",
            "/1.5",
            "--slice /N needs N as a positive whole number, not '1.5' (try --slice /4)",
        ),
        (
            "exponent beats",
            "*1e2",
            "--slice *N needs N as a positive whole number, not '1e2' (try --slice *4)",
        ),
        (
            "fractional beats",
            "*1.5",
            "--slice *N needs N as a positive whole number, not '1.5' (try --slice *4)",
        ),
        (
            "non-numeric divisor",
            "/abc",
            "--slice /N needs N as a positive whole number, not 'abc' (try --slice /4)",
        ),
        (
            "overflowing divisor",
            "/999999999999999999999999",
            "--slice /N is shorter than 1 ms, you wrote /999999999999999999999999 (try --slice /4)",
        ),
        (
            "negative overflowing divisor",
            "/-999999999999999999999999",
            "--slice /N needs N above 0, not -999999999999999999999999 (try --slice /4)",
        ),
    ] {
        let run = run_lib(&base, &["--slice", flag]);
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(!base.join("out.wav").exists(), "{tag}: nothing written");
    }
    let run = run_lib(&base, &["--slice", "/2"]);
    assert!(run.status.success(), "valid divisor still runs: {run:?}");
    let run = run_lib(&base, &["--slice", "*2"]);
    assert!(run.status.success(), "valid beats still runs: {run:?}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_malformed_slice_length_names_the_reason_like_the_script() {
    let base = temp_base("slice-words");
    for (tag, flag, want) in [
        (
            "non-finite exponent",
            "1e400",
            "--slice length must be a finite whole number of ms, got '1e400' (e.g. --slice 250)",
        ),
        (
            "nan",
            "nan",
            "--slice length must be a finite whole number of ms, got 'nan' (e.g. --slice 250)",
        ),
        (
            "inf",
            "inf",
            "--slice length must be a finite whole number of ms, got 'inf' (e.g. --slice 250)",
        ),
        (
            "capitalized NaN",
            "NaN",
            "--slice length must be a finite whole number of ms, got 'NaN' (e.g. --slice 250)",
        ),
        (
            "capitalized Infinity",
            "Infinity",
            "--slice length must be a finite whole number of ms, got 'Infinity' (e.g. --slice 250)",
        ),
        (
            "fractional",
            "2.5",
            "--slice length must be a whole number of ms, got '2.5' (e.g. --slice 250)",
        ),
        (
            "fractional with ms",
            "2.5ms",
            "--slice length must be a whole number of ms, got '2.5' (e.g. --slice 250)",
        ),
        (
            "non-numeric",
            "abc",
            "--slice length must be a whole number of ms, got 'abc' (e.g. --slice 250)",
        ),
        (
            "zero",
            "0",
            "--slice length must be above 0, not 0 (e.g. --slice 250)",
        ),
        (
            "negative",
            "-5",
            "--slice length must be above 0, not -5 (e.g. --slice 250)",
        ),
        (
            "negative zero",
            "-0",
            "--slice length must be above 0, not -0 (e.g. --slice 250)",
        ),
    ] {
        let run = run_lib(&base, &["--slice", flag]);
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(!base.join("out.wav").exists(), "{tag}: nothing written");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn malformed_lib_operator_flags_name_the_reason_like_the_script() {
    let base = temp_base("operator-words");
    for (tag, extra, want) in [
        (
            "fractional env",
            &["--env", "8.5"][..],
            "--env takes a whole number 0-50, got '8.5' (try --env 8)",
        ),
        (
            "nan env",
            &["--env", "NaN"][..],
            "--env must be a finite whole number 0-50, got 'NaN' (try --env 8)",
        ),
        (
            "large env",
            &["--env", "80"][..],
            "--env is 0-50; you wrote 80 (try --env 8)",
        ),
        (
            "non-numeric env",
            &["--env", "abc"][..],
            "--env takes a whole number 0-50, got 'abc' (try --env 8)",
        ),
        (
            "nan speed",
            &["--speed", "NaN"][..],
            "--speed must be a finite value > 0, got 'NaN' (e.g. --speed 0.9)",
        ),
        (
            "zero speed",
            &["--speed", "0"][..],
            "--speed must be above 0, got 0 (e.g. --speed 0.9)",
        ),
        (
            "non-numeric speed",
            &["--speed", "abc"][..],
            "--speed takes one positive ratio, got 'abc' (e.g. --speed 0.9)",
        ),
        (
            "infinite tempo",
            &["--tempo", "1e400"][..],
            "--tempo must be a finite value > 0, got '1e400' (e.g. --tempo 1.2)",
        ),
        (
            "nan backwards",
            &["--backwards", "NaN"][..],
            "--backwards must be a finite probability 0..1, got 'NaN' (e.g. --backwards 0.5)",
        ),
        (
            "out-of-range backwards",
            &["--backwards", "1.5"][..],
            "--backwards must be a probability 0..1, got 1.5 (e.g. --backwards 0.5)",
        ),
        (
            "non-numeric seed",
            &["--seed", "abc"][..],
            "--seed must be a non-negative whole number, got 'abc' (e.g. --seed 7)",
        ),
        (
            "negative seed",
            &["--seed", "-1"][..],
            "--seed must be a non-negative whole number, not '-1' (e.g. --seed 7)",
        ),
        (
            "infinite seed",
            &["--seed", "1e400"][..],
            "--seed must be a finite non-negative whole number, got '1e400' (e.g. --seed 7)",
        ),
        (
            "huge seed",
            &["--seed", "18446744073709551616"][..],
            "--seed is too large, not '18446744073709551616' (e.g. --seed 7)",
        ),
        (
            "fractional clusters",
            &["--clusters", "1.5"][..],
            "--clusters must be a whole number >= 1, got '1.5' (e.g. --clusters 6)",
        ),
        (
            "nan clusters",
            &["--clusters", "NaN"][..],
            "--clusters must be a finite whole number >= 1, got 'NaN' (e.g. --clusters 6)",
        ),
        (
            "infinite clusters",
            &["--clusters", "1e400"][..],
            "--clusters must be a finite whole number >= 1, got '1e400' (e.g. --clusters 6)",
        ),
        (
            "huge clusters",
            &["--clusters", "99999999999999999999999999"][..],
            "--clusters is too large, not '99999999999999999999999999' (e.g. --clusters 6)",
        ),
        (
            "exponent clusters",
            &["--clusters", "1e2"][..],
            "--clusters must be a whole number >= 1, got '1e2' (e.g. --clusters 6)",
        ),
        (
            "decimal-point clusters",
            &["--clusters", "100.0"][..],
            "--clusters must be a whole number >= 1, got '100.0' (e.g. --clusters 6)",
        ),
        (
            "exponent clusters above i64",
            &["--clusters", "1e30"][..],
            "--clusters is too large, not '1e30' (e.g. --clusters 6)",
        ),
        (
            "negative clusters",
            &["--clusters", "-1"][..],
            "--clusters must be >= 1, not '-1' (e.g. --clusters 6)",
        ),
        (
            "non-numeric clusters",
            &["--clusters", "abc"][..],
            "--clusters must be a whole number >= 1, got 'abc' (e.g. --clusters 6)",
        ),
        (
            "empty clusters",
            &["--clusters="][..],
            "--clusters must be a whole number >= 1, got '' (e.g. --clusters 6)",
        ),
        (
            "unknown policy",
            &["--policy", "SIM"][..],
            "--policy takes sim or con (or similarity/contrast), got 'SIM' (e.g. --policy sim)",
        ),
        (
            "empty policy",
            &["--policy="][..],
            "--policy needs sim|con (or similarity|contrast) (e.g. --policy sim)",
        ),
    ] {
        let run = run_lib(&base, extra);
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(!base.join("out.wav").exists(), "{tag}: nothing written");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_detached_ms_or_percent_suffix_names_the_attached_form() {
    let base = temp_base("detached-suffix");
    for (tag, extra, want) in [
        (
            "slice ms",
            &["--slice", "250", "ms"][..],
            "write the 'ms' suffix attached: --slice 250ms (not --slice 250 ms)",
        ),
        (
            "env percent",
            &["--env", "8", "%"][..],
            "write the '%' suffix attached: --env 8% (not --env 8 %)",
        ),
    ] {
        for (order, run) in [
            ("flags after", run_lib(&base, extra)),
            ("flags before", run_lib_flags_first(&base, extra)),
        ] {
            assert_eq!(run.status.code(), Some(2), "{tag} ({order}): {run:?}");
            let stderr = String::from_utf8_lossy(&run.stderr);
            assert!(stderr.contains(want), "{tag} ({order}): {stderr:?}");
            assert!(
                !base.join("out.wav").exists(),
                "{tag} ({order}): nothing written"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_detached_suffix_with_missing_source_or_out_still_names_the_attached_form() {
    let base = temp_base("detached-missing");
    let src = base.join("src.wav");
    write_silent_wav(&src, 22050);
    for (tag, args, want) in [
        (
            "no positionals",
            vec!["--slice", "250", "ms"],
            "write the 'ms' suffix attached: --slice 250ms (not --slice 250 ms)",
        ),
        (
            "one positional",
            vec!["--env", "8", "%"],
            "write the '%' suffix attached: --env 8% (not --env 8 %)",
        ),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("lib")
            .args(&args)
            .output()
            .expect("the CLI runs");
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
    }
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("lib")
        .args(["--slice", "250", "ms"])
        .arg(&src)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(2), "source given, no out: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("write the 'ms' suffix attached: --slice 250ms (not --slice 250 ms)"),
        "source given, no out: {stderr:?}"
    );
    assert!(!base.join("out.wav").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_detached_suffix_after_source_does_not_become_out() {
    let base = temp_base("detached-out-slot");
    let src = base.join("src.wav");
    write_silent_wav(&src, 22050);
    for (tag, args, bare, want) in [
        (
            "slice ms",
            vec!["--slice", "250", "ms"],
            "ms",
            "write the 'ms' suffix attached: --slice 250ms (not --slice 250 ms)",
        ),
        (
            "env percent",
            vec!["--env", "8", "%"],
            "%",
            "write the '%' suffix attached: --env 8% (not --env 8 %)",
        ),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("lib")
            .arg(&src)
            .args(&args)
            .current_dir(&base)
            .output()
            .expect("the CLI runs");
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(
            !base.join(format!("{bare}.wav")).exists(),
            "{tag}: no output named after the bare suffix"
        );
        assert!(
            !base.join(format!("{bare}.mp3")).exists(),
            "{tag}: no mp3 named after the bare suffix"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn lib_pick_rejects_fractional_non_finite_and_empty_words_with_the_reason() {
    let base = temp_base("pick-words");
    for (tag, extra, want) in [
        (
            "fractional",
            &["--pick", "1.5"][..],
            "--pick must be a whole number >= 1, got \"1.5\" (e.g. --pick 2)",
        ),
        (
            "nan",
            &["--pick", "NaN"][..],
            "--pick must be a finite whole number >= 1, got \"NaN\" (e.g. --pick 2)",
        ),
        (
            "infinite",
            &["--pick", "1e400"][..],
            "--pick must be a finite whole number >= 1, got \"1e400\" (e.g. --pick 2)",
        ),
        (
            "empty",
            &["--pick="][..],
            "--pick needs a number >= 1 (e.g. --pick 2)",
        ),
    ] {
        let run = run_lib(&base, extra);
        assert_eq!(run.status.code(), Some(2), "{tag}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(want), "{tag}: {stderr:?}");
        assert!(!base.join("out.wav").exists(), "{tag}: nothing written");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_empty_source_is_refused_instead_of_writing_a_padded_silent_grain() {
    let base = temp_base("empty");
    let src = base.join("empty.wav");
    write_silent_wav(&src, 0);
    let out = base.join("out.wav");
    let log = base.join("grains.txt");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("lib")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("no audio (0 frames)"), "{stderr:?}");
    assert!(!base.join("out.wav").exists(), "nothing written");
    assert!(!base.join("out.mp3").exists(), "nothing written");
    assert!(!log.exists(), "the grain log is not written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_sub_millisecond_source_is_refused_instead_of_writing_a_padded_grain() {
    let base = temp_base("sub-ms");
    let src = base.join("one-frame.wav");
    write_silent_wav(&src, 1);
    let out = base.join("out.wav");
    let log = base.join("grains.txt");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("lib")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("shorter than 0.5 ms") && stderr.contains("nothing written"),
        "{stderr:?}"
    );
    assert!(!stderr.contains("longer than the source"), "{stderr:?}");
    assert!(!out.exists(), "nothing written");
    assert!(!base.join("out.mp3").exists(), "nothing written");
    assert!(!log.exists(), "the grain log is not written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_tiny_speed_is_refused_before_stretching() {
    let base = temp_base("speed");
    let run = run_lib(&base, &["--speed", "0.000001"]);
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("speed is too small"), "{stderr:?}");
    assert!(!base.join("out.wav").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_zero_band_low_is_refused_at_parse_with_a_clear_message() {
    let base = temp_base("band-low");
    let run = run_lib(&base, &["--band", "0", "1000"]);
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("--band frequencies must be above 0 Hz, got 0"),
        "{stderr:?}"
    );
    assert!(
        !stderr.contains("band filter:"),
        "rejected before rendering: {stderr:?}"
    );
    assert!(!base.join("out.wav").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_malformed_band_flag_names_the_bad_word_like_the_script() {
    let base = temp_base("band-words");
    let cases: &[(&[&str], &str)] = &[
        (
            &["--band", "abc", "def"],
            "--band frequencies must be numbers, got 'abc' and 'def'",
        ),
        (
            &["--band", "abc", "1000"],
            "--band frequencies must be numbers, got 'abc'",
        ),
        (
            &["--band", "100", "abc"],
            "--band frequencies must be numbers, got 'abc'",
        ),
        (
            &["--band", "NaN", "1000"],
            "--band must be two finite frequencies in Hz with low < high, got 'NaN'",
        ),
        (
            &["--band", "100", "Infinity"],
            "--band must be two finite frequencies in Hz with low < high, got 'Infinity'",
        ),
        (
            &["--band", "0", "1000"],
            "--band frequencies must be above 0 Hz, got 0",
        ),
        (
            &["--band", "100", "50"],
            "--band needs low < high, got 100 50",
        ),
        (
            &["--band", "100"],
            "--band takes two frequencies in Hz with low < high (e.g. --band 200 3000)",
        ),
        (
            &["--band", "200", "3000", "foo"],
            "--band takes two frequencies in Hz with low < high, got extra word 'foo' (e.g. --band 200 3000)",
        ),
        (
            &["--band"],
            "--band takes two frequencies in Hz with low < high (e.g. --band 200 3000)",
        ),
    ];
    for (flags, expected) in cases {
        let run = run_lib(&base, flags);
        assert_eq!(run.status.code(), Some(2), "{flags:?}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(expected), "{flags:?}: {stderr:?}");
        assert!(
            !stderr.contains("band filter:"),
            "{flags:?}: rejected before rendering: {stderr:?}"
        );
        assert!(!base.join("out.wav").exists(), "{flags:?}: nothing written");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_tiny_tempo_is_refused_before_stretching() {
    let base = temp_base("tempo");
    let run = run_lib(&base, &["--tempo", "1e-300"]);
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("tempo is too small"), "{stderr:?}");
    assert!(!base.join("out.wav").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_huge_speed_is_refused_instead_of_writing_an_empty_file() {
    let base = temp_base("huge-speed");
    let run = run_lib(&base, &["--speed", "1e300"]);
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("speed is too large"), "{stderr:?}");
    assert!(!base.join("out.wav").exists(), "nothing written");
    assert!(!base.join("out.mp3").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_huge_tempo_is_refused_instead_of_writing_an_empty_file() {
    let base = temp_base("huge-tempo");
    let run = run_lib(&base, &["--tempo", "1e300"]);
    assert_eq!(run.status.code(), Some(2), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("tempo is too large"), "{stderr:?}");
    assert!(!base.join("out.wav").exists(), "nothing written");
    assert!(!base.join("out.mp3").exists(), "nothing written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_output_write_leaves_no_grain_log_behind() {
    let base = temp_base("blocked-out");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("write blocker file");
    let src = base.join("src.wav");
    write_silent_wav(&src, 22050);
    let out = blocker.join("out.wav");
    let log = base.join("grains.txt");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("lib")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("cannot write"), "{stderr:?}");
    assert!(!log.exists(), "a failed render must not leave a grain log");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_mp3_write_names_the_mp3_and_leaves_no_wav() {
    let base = temp_base("blocked-mp3");
    std::fs::create_dir_all(base.join("out.mp3")).expect("block the MP3 path with a directory");
    let run = run_lib(&base, &[]);
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("cannot write") && stderr.contains("out.mp3"),
        "the error must name the MP3 path: {stderr:?}"
    );
    assert!(
        !stderr.contains("out.wav"),
        "the error must not blame the WAV: {stderr:?}"
    );
    assert!(!base.join("out.wav").exists(), "no WAV is left behind");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_grain_log_write_leaves_no_audio_behind() {
    let base = temp_base("blocked-log");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("write blocker file");
    let src = base.join("src.wav");
    write_silent_wav(&src, 22050);
    let out = base.join("out.wav");
    let log = blocker.join("grains.txt");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("lib")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    assert!(!out.exists(), "a failed grain log must not leave the WAV");
    assert!(!base.join("out.mp3").exists(), "nor the MP3");
    let _ = std::fs::remove_dir_all(&base);
}
