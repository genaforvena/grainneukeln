//! `gk -e SCRIPT SOURCE OUT --dump-grains PATH` writes the edit list as `place_ms source_ms reversed` lines, the
//! same columns the grid modes log, so the script's edit list can be diffed against tests/reference goldens from
//! the release binary (oracle's ask, 2026-12-10). The places are those of gk_lang_pat_golden.tsv (beat 500 ms,
//! source 2000 ms, tresillo), and `backwards` marks every grain reversed.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header), as odd_sources.rs writes.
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

/// Run `gk -e SCRIPT SRC OUT --dump-grains LOG` on a 2-second source and return the dumped lines.
fn dump(script: &str, tag: &str) -> Vec<String> {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log = dir.join("grains.txt");
    let run = Command::new(cli)
        .arg("-e")
        .arg(script)
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert!(
        run.status.success(),
        "script {script:?} must run: {:?}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    let text = std::fs::read_to_string(&log).expect("the grain log is written");
    let _ = std::fs::remove_dir_all(&dir);
    text.lines().map(str::to_string).collect()
}

#[test]
fn tresillo_dump_has_the_golden_places_and_identity_sources() {
    let lines = dump("grid 1 | pat tresillo", "pat");
    let places: Vec<i64> = lines
        .iter()
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(
        places.first(),
        Some(&0),
        "the first tresillo hit is at 0 ms"
    );
    assert!(
        places.windows(2).all(|w| w[0] <= w[1]),
        "lines are sorted by place"
    );
    for l in &lines {
        let cols: Vec<&str> = l.split(' ').collect();
        assert_eq!(cols.len(), 3, "place source reversed: {l}");
        assert_eq!(
            cols[0], cols[1],
            "identity source: a grain reads its own slot: {l}"
        );
        assert_eq!(cols[2], "0", "no backwards in the script: {l}");
    }
}

#[test]
fn backwards_dump_marks_every_grain_reversed() {
    let lines = dump("grid 1 | pat tresillo | backwards", "back");
    assert!(!lines.is_empty());
    for l in &lines {
        assert!(l.ends_with(" 1"), "every grain is reversed: {l}");
    }
}

#[test]
fn a_missing_grain_log_folder_is_created() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-mkdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log = dir.join("logs").join("new").join("grains.txt");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert!(
        run.status.success(),
        "the grain log folder must be created: {:?}\n{}",
        run.status,
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        log.is_file(),
        "the grain log is written at {}",
        log.display()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_dump_grains_flag_is_refused() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-twice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let a = dir.join("a.txt");
    let b = dir.join("b.txt");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&a)
        .arg("--dump-grains")
        .arg(&b)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{err}");
    assert!(err.contains("--dump-grains given twice"), "{err}");
    assert!(!a.exists() && !b.exists(), "no grain log is written");
    assert!(!out.exists(), "nothing is rendered");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_output_write_leaves_no_grain_log_behind() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-blocked-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"x").expect("write blocker file");
    let out = blocker.join("out.wav");
    let log = dir.join("grains.txt");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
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
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_mp3_write_names_the_mp3_and_leaves_the_wav_alone() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-blocked-mp3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log = dir.join("grains.txt");
    std::fs::create_dir_all(dir.join("out.mp3")).expect("block the MP3 path with a directory");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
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
    assert!(!out.exists(), "a failed audio write must not leave the WAV");
    assert!(!log.exists(), "nor the grain log");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_audio_write_does_not_replace_an_existing_wav() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-keep-wav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    std::fs::write(&out, b"keep me").expect("write existing output");
    std::fs::create_dir_all(dir.join("out.mp3")).expect("block the MP3 path with a directory");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    assert_eq!(
        std::fs::read(&out).expect("existing WAV remains"),
        b"keep me",
        "a failed MP3 write must not overwrite the old WAV"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_grain_log_write_leaves_no_audio_behind() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-blocked-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"x").expect("write blocker file");
    let out = dir.join("out.wav");
    let log = blocker.join("grains.txt");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("cannot write grain log"), "{stderr:?}");
    assert!(!out.exists(), "a failed grain log must not leave the WAV");
    assert!(!dir.join("out.mp3").exists(), "nor the MP3");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_grain_log_write_does_not_replace_existing_audio() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-keep-audio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let mp3 = dir.join("out.mp3");
    std::fs::write(&out, b"keep wav").expect("write existing WAV");
    std::fs::write(&mp3, b"keep mp3").expect("write existing MP3");
    let log = dir.join("logdir");
    std::fs::create_dir(&log).expect("block the grain log path with a directory");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("cannot write grain log") && stderr.contains("logdir"),
        "the error must name the grain log: {stderr:?}"
    );
    assert_eq!(
        std::fs::read(&out).expect("existing WAV remains"),
        b"keep wav",
        "a failed grain log must not overwrite the old WAV"
    );
    assert_eq!(
        std::fs::read(&mp3).expect("existing MP3 remains"),
        b"keep mp3",
        "a failed grain log must not overwrite the old MP3"
    );
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .expect("list dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".gk-tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "no temp files left: {leftovers:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_existing_directory_grain_log_is_refused_as_a_folder_with_a_file_hint() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-dir-hint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let logdir = dir.join("logdir");
    std::fs::create_dir(&logdir).expect("make the grain log path a folder");
    let hint = logdir.join("log.tsv");
    for (name, args) in [
        (
            "script",
            vec![
                "-e".to_string(),
                "grid 1 | pat tresillo".to_string(),
                src.display().to_string(),
                dir.join("expr.wav").display().to_string(),
                "--dump-grains".to_string(),
                logdir.display().to_string(),
            ],
        ),
        (
            "lib",
            vec![
                "lib".to_string(),
                src.display().to_string(),
                dir.join("lib.wav").display().to_string(),
                "--dump-grains".to_string(),
                logdir.display().to_string(),
            ],
        ),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("the CLI runs");
        assert_eq!(run.status.code(), Some(3), "{name}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains("names a folder, not a file")
                && stderr.contains(&format!("write a file path such as {}", hint.display())),
            "{name}: an existing directory must get the folder explanation and a file hint: {stderr:?}"
        );
    }
    assert!(
        !dir.join("expr.wav").exists(),
        "no audio written for the script form"
    );
    assert!(
        !dir.join("lib.wav").exists(),
        "no audio written for the lib form"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_style_grain_log_path_is_refused_before_audio_is_written() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-folder-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let mp3 = dir.join("out.mp3");
    std::fs::write(&out, b"keep wav").expect("write existing WAV");
    std::fs::write(&mp3, b"keep mp3").expect("write existing MP3");
    let missing = dir.join("missing");
    let log = PathBuf::from(format!(
        "{}{}",
        missing.display(),
        std::path::MAIN_SEPARATOR
    ));
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("cannot write grain log") && stderr.contains("names a folder"),
        "the error must explain the folder path: {stderr:?}"
    );
    assert_eq!(
        std::fs::read(&out).expect("existing WAV remains"),
        b"keep wav",
        "a folder-style grain log must not overwrite the old WAV"
    );
    assert_eq!(
        std::fs::read(&mp3).expect("existing MP3 remains"),
        b"keep mp3",
        "a folder-style grain log must not overwrite the old MP3"
    );
    assert!(
        !missing.exists(),
        "a refused grain log must not create its folder"
    );
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .expect("list dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".gk-tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "no temp files left: {leftovers:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dot_folder_spellings_of_a_grain_log_are_refused_before_audio_is_written() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-dot-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let missing = dir.join("missing");
    for suffix in [".", ".."] {
        let out = dir.join("out.wav");
        let mp3 = dir.join("out.mp3");
        std::fs::write(&out, b"keep wav").expect("write existing WAV");
        std::fs::write(&mp3, b"keep mp3").expect("write existing MP3");
        let log = PathBuf::from(format!("{}/{suffix}", missing.display()));
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("-e")
            .arg("grid 1 | pat tresillo")
            .arg(&src)
            .arg(&out)
            .arg("--dump-grains")
            .arg(&log)
            .output()
            .expect("the CLI runs");
        assert_eq!(run.status.code(), Some(3), "{suffix}: {run:?}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains("cannot write grain log") && stderr.contains("names a folder"),
            "{suffix}: the error must explain the folder path: {stderr:?}"
        );
        assert_eq!(
            std::fs::read(&out).expect("existing WAV remains"),
            b"keep wav",
            "{suffix}: must not overwrite the old WAV"
        );
        assert_eq!(
            std::fs::read(&mp3).expect("existing MP3 remains"),
            b"keep mp3",
            "{suffix}: must not overwrite the old MP3"
        );
        assert!(
            !missing.exists(),
            "{suffix}: a refused grain log must not create its folder"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .expect("list dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".gk-tmp-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "{suffix}: no temp files left: {leftovers:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_audio_write_keeps_an_existing_grain_log() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-keep-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log = dir.join("grains.txt");
    std::fs::write(&log, b"old log").expect("write existing log");
    std::fs::create_dir_all(dir.join("out.mp3")).expect("block the MP3 path with a directory");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("-e")
        .arg("grid 1 | pat tresillo")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    assert_eq!(run.status.code(), Some(3), "run: {run:?}");
    assert_eq!(
        std::fs::read(&log).expect("existing log remains"),
        b"old log",
        "a failed audio write must not overwrite the old grain log"
    );
    assert!(!out.exists(), "no fresh WAV is written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_dangling_grain_log_symlink_to_the_output_is_refused() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-dangling-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let link = dir.join("link.txt");
    std::os::unix::fs::symlink("out.wav", &link).expect("symlink");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&link)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{err}");
    assert!(err.contains("refusing to overwrite the output"), "{err}");
    assert!(!out.exists(), "nothing is rendered");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dump_grains_folder_must_not_change_a_missing_out_name() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-missing-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    // OUT `take` is missing when gk starts, so its outputs are `take.wav`/`take.mp3`; the grain
    // log is inside a folder of the same name, and staging that log must not create `take` before
    // the output names are chosen (which used to make the log replace `take/out.wav`).
    let out = dir.join("take");
    let log = dir.join("take/out.wav");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{err}");
    let wav = dir.join("take.wav");
    let bytes = std::fs::read(&wav).expect("the audio is written to take.wav");
    assert_eq!(
        &bytes[..4],
        b"RIFF",
        "take.wav is the WAV, not the grain log"
    );
    assert!(dir.join("take.mp3").is_file(), "take.mp3 is written");
    let text = std::fs::read_to_string(&log).expect("the grain log is written");
    assert!(text.lines().all(|l| l.split(' ').count() == 3), "{text}");
    assert!(
        !dir.join("take/out.mp3").exists(),
        "the dump folder must not turn OUT into a folder"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_grain_log_inside_or_containing_an_output_target_is_refused() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-nested-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);

    // OUT `take` writes `take.wav`/`take.mp3`; a log under `take.mp3/` used to create the
    // folder `take.mp3` while staging and then fail writing the MP3, leaving a stray folder.
    let out = dir.join("take");
    let inside_mp3 = dir.join("take.mp3").join("log.tsv");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&inside_mp3)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{err}");
    assert!(
        err.contains("refusing to overwrite the output")
            && err.contains("take.mp3")
            && err.contains("inside it"),
        "{err}"
    );
    assert!(!dir.join("take.wav").exists(), "no WAV is written");
    assert!(
        !dir.join("take.mp3").exists(),
        "no folder or MP3 is created at the output path"
    );

    // The other direction: OUT `dir/out.wav` with the grain log at `dir` used to render the
    // audio first and then fail when replacing the log over the folder just created.
    let folder = dir.join("into");
    let nested_out = folder.join("out.wav");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&nested_out)
        .arg("--dump-grains")
        .arg(&folder)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{err}");
    assert!(
        err.contains("refusing to overwrite the output") && err.contains("folder containing it"),
        "{err}"
    );
    assert!(
        !folder.exists(),
        "the grain log path must not become an output folder"
    );

    // `gk lib` shares the same conflict check.
    let run = Command::new(cli)
        .arg("lib")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&inside_mp3)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{err}");
    assert!(
        err.contains("refusing to overwrite the output") && err.contains("inside it"),
        "{err}"
    );
    assert!(!dir.join("take.mp3").exists(), "nothing is created");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dump_grains_inline_value_is_accepted() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-inline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log = dir.join("grains.txt");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .arg(format!("--dump-grains={}", log.display()))
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{err}");
    assert!(
        log.is_file(),
        "the grain log is written at {}",
        log.display()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn record_script_forwards_dump_grains() {
    use std::os::unix::fs::PermissionsExt;
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf = std::env::temp_dir().join(format!("gk-record-dump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/cut_fixture_stereo_22050.wav");
    let stub = dir.join("pw-record");
    std::fs::write(
        &stub,
        "#!/bin/sh\nfor a in \"$@\"; do last=$a; done\ncp \"$GK_STUB_FIXTURE\" \"$last\"\n",
    )
    .expect("write stub");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let out = dir.join("take.wav");
    let log = dir.join("grains.txt");
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let run = Command::new(cli)
        .env("PATH", path)
        .env("GK_STUB_FIXTURE", &fixture)
        .arg("--record")
        .arg("1")
        .arg("--record-backend")
        .arg("pw-record")
        .arg("-e")
        .arg("grid 2")
        .arg(&out)
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{err}");
    assert!(out.is_file(), "the render is written");
    assert!(log.is_file(), "the grain log is written");
    assert!(
        dir.join("recordings").is_dir(),
        "the take is kept beside OUT"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn a_doomed_grain_log_is_refused_before_the_source_is_resolved() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-early-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let missing = dir.join("missing.wav");
    let dumps = dir.join("dumps");
    let log = format!("{}{}", dumps.display(), std::path::MAIN_SEPARATOR);
    for (name, args) in [
        (
            "expr",
            vec![
                "-e".to_string(),
                "grid 2".to_string(),
                missing.display().to_string(),
                dir.join("expr.wav").display().to_string(),
                "--dump-grains".to_string(),
                log.clone(),
            ],
        ),
        (
            "lib",
            vec![
                "lib".to_string(),
                missing.display().to_string(),
                dir.join("lib.wav").display().to_string(),
                "--dump-grains".to_string(),
                log.clone(),
            ],
        ),
    ] {
        let run = Command::new(cli)
            .args(&args)
            .output()
            .expect("the CLI runs");
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(3), "{name}: {err}");
        assert!(
            err.contains("cannot write grain log") && err.contains("names a folder"),
            "{name}: the grain-log path must be refused first: {err}"
        );
        assert!(
            !err.contains("cannot read source"),
            "{name}: the source must not be resolved before the grain-log check: {err}"
        );
    }
    assert!(!dumps.exists(), "the refused grain log creates no folder");
    assert!(!dir.join("expr.wav").exists());
    assert!(!dir.join("lib.wav").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A grain log that names a FIFO or device must be refused by name, not replace the FIFO with
/// a regular file or report the parent folder as unwritable ("permission denied").
#[cfg(unix)]
#[test]
fn a_fifo_or_device_grain_log_is_refused_not_replaced() {
    use std::os::unix::fs::FileTypeExt;

    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-dump-nonregular-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);

    let fifo = dir.join("grains.fifo");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed: {made:?}");

    let out = dir.join("out.wav");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out)
        .arg("--dump-grains")
        .arg(&fifo)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(3), "fifo log: {err}");
    assert!(
        err.contains("not a regular file") && err.contains("cannot write grain log"),
        "the FIFO must be named as a non-regular file: {err}"
    );
    assert!(
        !err.contains("permission denied"),
        "not a parent-folder permission error: {err}"
    );
    let meta = std::fs::symlink_metadata(&fifo).expect("the FIFO still exists");
    assert!(
        meta.file_type().is_fifo(),
        "the FIFO must not be replaced by a regular file"
    );
    assert!(!out.exists(), "no audio is written when the log is refused");

    // /dev/null exists on every Unix host; it is a character device, refused as such rather
    // than as an unwritable folder.
    let out2 = dir.join("out2.wav");
    let run = Command::new(cli)
        .arg("-e")
        .arg("grid 2")
        .arg(&src)
        .arg(&out2)
        .arg("--dump-grains")
        .arg("/dev/null")
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(3), "device log: {err}");
    assert!(
        err.contains("not a regular file"),
        "a device must be named as a non-regular file: {err}"
    );
    assert!(
        !err.contains("permission denied"),
        "not a parent-folder permission error: {err}"
    );
    assert!(!out2.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

/// A FIFO sitting at OUT.wav must be refused, not replaced by the rendered WAV (its MP3 sibling
/// is not written either).
#[cfg(unix)]
#[test]
fn a_fifo_audio_output_is_refused_not_replaced() {
    use std::os::unix::fs::FileTypeExt;

    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-out-nonregular-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);

    for (tag, make_args) in [
        ("e", vec!["-e".to_string(), "grid 2".to_string()]),
        ("lib", vec!["lib".to_string()]),
    ] {
        let fifo = dir.join(format!("{tag}.wav"));
        let made = Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "mkfifo failed: {made:?}");
        let mp3 = dir.join(format!("{tag}.mp3"));
        let run = Command::new(cli)
            .args(&make_args)
            .arg(&src)
            .arg(&fifo)
            .output()
            .expect("the CLI runs");
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(3), "{tag}: {err}");
        assert!(
            err.contains("not a regular file") && err.contains("cannot write"),
            "{tag}: the FIFO output must be refused as a non-regular file: {err}"
        );
        let meta = std::fs::symlink_metadata(&fifo).expect("the FIFO still exists");
        assert!(
            meta.file_type().is_fifo(),
            "{tag}: the FIFO must not be replaced by a WAV"
        );
        assert!(!mp3.exists(), "{tag}: no MP3 sibling is written");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
