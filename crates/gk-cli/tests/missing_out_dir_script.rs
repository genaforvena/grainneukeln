//! The script form (`gk -e`) names the directory it could not create, as the amc form does
//! (novice finding #1004, 2026-12-09; the script path was still saying only "permission denied").

use std::process::Command;

#[test]
fn script_output_under_an_unmakeable_directory_names_the_directory() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    // A file sits where the directory should be, so create_dir_all fails on every platform.
    let base = std::env::temp_dir().join(format!("gk-script-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker file");
    let out_path = blocker.join("out.wav");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2", source])
        .arg(&out_path)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a file, not a folder; remove it or choose another path",
            blocker.display()
        )),
        "stderr does not say the blocking file is not a folder: {stderr}"
    );
    assert!(!stderr.contains("os error"), "raw errno in: {stderr}");
    assert!(!stderr.contains("File exists"), "raw errno in: {stderr}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_grain_log_with_a_missing_folder_before_dotdot_writes_the_resolved_file() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let base = std::env::temp_dir().join(format!("gk-log-dotdot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let log = base.join("missing").join("..").join("log.tsv");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2", source])
        .arg(base.join("out.wav"))
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let wrote_log = base.join("log.tsv").exists();
    let stray_dir = base.join("missing").exists();
    let _ = std::fs::remove_dir_all(&base);
    assert!(out.status.success(), "render failed: {stderr}");
    assert!(
        wrote_log,
        "the log is written at the resolved path: {stderr}"
    );
    assert!(!stray_dir, "the missing folder before .. is not created");
}

#[test]
fn a_grain_log_under_a_file_says_the_file_is_not_a_folder() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let base = std::env::temp_dir().join(format!("gk-log-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker file");
    let log = blocker.join("grains.tsv");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2", source])
        .arg(base.join("out.wav"))
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a file, not a folder; remove it or choose another path",
            blocker.display()
        )),
        "stderr does not say the blocking file is not a folder: {stderr}"
    );
    assert!(
        !base.join("out.wav").exists() && !base.join("out.mp3").exists(),
        "no audio is written when the grain log path is blocked: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
fn broken_symlink_base(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let base = std::env::temp_dir().join(format!("gk-broken-link-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let src = base.join("src.wav");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    std::fs::copy(source, &src).expect("copy source");
    let link = base.join("broken");
    std::os::unix::fs::symlink("missing-folder", &link).expect("dangling symlink");
    (base, src, link)
}

#[cfg(unix)]
#[test]
fn a_broken_symlink_where_an_output_folder_must_be_is_named() {
    let (base, src, link) = broken_symlink_base("out");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2"])
        .arg(&src)
        .arg(link.join("out.wav"))
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a broken symlink (it points to missing-folder, which does not exist), not a folder",
            link.display()
        )),
        "stderr does not name the broken symlink: {stderr}"
    );
    assert!(!stderr.contains("File exists"), "raw errno in: {stderr}");
    assert!(
        !base.join("out.wav").exists() && !base.join("out.mp3").exists(),
        "nothing is written: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_broken_symlink_named_as_a_folder_out_is_refused() {
    let (base, src, link) = broken_symlink_base("outfolder");
    for suffix in ["/", "/.", "/.."] {
        let mut out = link.as_os_str().to_os_string();
        out.push(suffix);
        let out = std::path::PathBuf::from(out);
        let res = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(["-e", "grid 2"])
            .arg(&src)
            .arg(&out)
            .output()
            .expect("run the CLI");
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert_eq!(res.status.code(), Some(2), "suffix {suffix} exit: {res:?}");
        assert!(
            stderr.contains(&format!(
                "{} is a broken symlink (it points to missing-folder, which does not exist), not a folder; remove it or choose another name",
                link.display()
            )),
            "suffix {suffix} stderr does not name the broken symlink: {stderr}"
        );
        assert!(
            !base.join("broken.wav").exists() && !base.join("broken.mp3").exists(),
            "nothing is written beside the link for {suffix}: {stderr}"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_grain_log_under_a_broken_symlink_is_refused_before_audio_or_recording() {
    let (base, src, link) = broken_symlink_base("log");
    let log = link.join("grains.tsv");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .args(["-e", "grid 2"])
        .arg(&src)
        .arg("out.wav")
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains("is a broken symlink") && stderr.contains("missing-folder"),
        "stderr does not name the broken symlink: {stderr}"
    );
    assert!(
        !base.join("out.wav").exists(),
        "no audio is written: {stderr}"
    );

    // `gk --record` must refuse the same log before opening the mic or creating recordings/.
    let rec = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "grid 2", "take.wav"])
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&rec.stderr);
    assert_eq!(rec.status.code(), Some(3), "record exit: {rec:?}");
    assert!(
        stderr.contains("is a broken symlink") && stderr.contains("missing-folder"),
        "record stderr does not name the broken symlink: {stderr}"
    );
    assert!(
        !stderr.contains("Recording"),
        "no recording started: {stderr}"
    );
    assert!(
        !base.join("recordings").exists(),
        "no take directory created"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_missing_output_folder_under_an_unwritable_parent_names_both() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("gk-missing-under-locked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let locked = base.join("locked");
    std::fs::create_dir_all(&locked).expect("locked dir");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555))
        .expect("chmod locked");
    let missing = locked.join("missing");
    let expected = format!(
        "folder {} does not exist and cannot be created because {} is not writable; create the folder first or choose a writable folder",
        missing.display(),
        locked.display()
    );

    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2"])
        .arg(source)
        .arg(missing.join("out.wav"))
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "exit: {out:?}");
    assert!(
        stderr.contains("UNKNOWN: cannot write") && stderr.contains(&expected),
        "stderr does not name the missing folder and unwritable parent: {stderr}"
    );
    assert!(
        !stderr.contains("permission denied"),
        "missing folder is blamed on permissions: {stderr}"
    );

    let log = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2"])
        .arg(source)
        .arg(base.join("out.wav"))
        .arg("--dump-grains")
        .arg(missing.join("log.tsv"))
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&log.stderr);
    assert_eq!(log.status.code(), Some(3), "log exit: {log:?}");
    assert!(
        stderr.contains("UNKNOWN: cannot write grain log") && stderr.contains(&expected),
        "log stderr does not name the missing folder and unwritable parent: {stderr}"
    );
    assert!(
        !base.join("out.wav").exists() && !base.join("out.mp3").exists(),
        "no audio written when the grain log's folder is unusable: {stderr}"
    );

    let repl = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["repl"])
        .arg(source)
        .arg(&missing)
        .output()
        .expect("run repl");
    let stderr = String::from_utf8_lossy(&repl.stderr);
    assert_eq!(repl.status.code(), Some(2), "repl exit: {repl:?}");
    assert!(
        stderr.contains(&format!(
            "cannot write in {}: {expected}",
            missing.display()
        )),
        "repl stderr does not name the missing outdir and unwritable parent: {stderr}"
    );

    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))
        .expect("restore locked");
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_read_only_repl_outdir_is_refused_at_start() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("gk-readonly-repl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let src = base.join("src.wav");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    std::fs::copy(source, &src).expect("copy source");
    let outdir = base.join("locked");
    std::fs::create_dir_all(&outdir).expect("outdir");
    std::fs::set_permissions(&outdir, std::fs::Permissions::from_mode(0o555))
        .expect("chmod outdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["repl"])
        .arg(&src)
        .arg(&outdir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn repl");
    // The repl refuses the outdir before reading stdin, so it may exit before the write lands.
    if let Err(e) = child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(b"grid 2\n:q\n")
    {
        assert_eq!(
            e.kind(),
            std::io::ErrorKind::BrokenPipe,
            "unexpected stdin write error: {e}"
        );
    }
    let out = child.wait_with_output().expect("run repl");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "cannot write in {}: permission denied; choose a writable folder",
            outdir.display()
        )),
        "stderr does not name the unwritable outdir: {stderr}"
    );
    assert!(
        !stderr.contains("UNKNOWN") && !stderr.contains("wrote"),
        "no render was attempted: {stderr}"
    );
    std::fs::set_permissions(&outdir, std::fs::Permissions::from_mode(0o755))
        .expect("restore outdir");
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_grain_log_under_a_read_only_folder_is_refused_before_recording() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("gk-readonly-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let src = base.join("src.wav");
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    std::fs::copy(source, &src).expect("copy source");
    let locked = base.join("locked");
    std::fs::create_dir_all(&locked).expect("locked dir");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555))
        .expect("chmod locked");
    let log = locked.join("log.tsv");
    let rec = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "grid 2", "take.wav"])
        .arg("--dump-grains")
        .arg(&log)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&rec.stderr);
    assert_eq!(rec.status.code(), Some(3), "record exit: {rec:?}");
    assert!(
        stderr.contains("cannot write grain log") && stderr.contains("permission denied"),
        "stderr does not name the unwritable log: {stderr}"
    );
    assert!(
        !stderr.contains("Recording"),
        "no recording started: {stderr}"
    );
    assert!(
        !base.join("recordings").exists(),
        "no take directory created"
    );
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))
        .expect("restore locked");
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_read_only_recordings_folder_is_refused_before_recording() {
    use std::os::unix::fs::PermissionsExt;
    let base = std::env::temp_dir().join(format!("gk-readonly-recdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let recordings = base.join("recordings");
    std::fs::create_dir_all(&recordings).expect("recordings dir");
    std::fs::set_permissions(&recordings, std::fs::Permissions::from_mode(0o555))
        .expect("chmod recordings");
    let rec = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "grid 2", "take.wav"])
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&rec.stderr);
    assert_eq!(rec.status.code(), Some(1), "record exit: {rec:?}");
    assert!(
        stderr.contains("cannot write in") && stderr.contains("recordings"),
        "stderr does not name the unwritable recordings folder: {stderr}"
    );
    assert!(
        stderr.contains("permission denied") && stderr.contains("choose a writable folder"),
        "stderr does not give the writable-folder advice: {stderr}"
    );
    assert!(
        !stderr.contains("Recording"),
        "no recording started: {stderr}"
    );
    assert!(
        std::fs::read_dir(&recordings)
            .expect("read recordings")
            .next()
            .is_none(),
        "no take written in recordings"
    );
    assert!(!base.join("take.wav").exists(), "no output written");
    std::fs::set_permissions(&recordings, std::fs::Permissions::from_mode(0o755))
        .expect("restore recordings");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_file_named_recordings_is_refused_before_recording() {
    let base = std::env::temp_dir().join(format!("gk-file-recdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let recordings = base.join("recordings");
    std::fs::write(&recordings, b"keep").expect("recordings file");
    let rec = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "grid 2", "take.wav"])
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&rec.stderr);
    assert_eq!(rec.status.code(), Some(1), "record exit: {rec:?}");
    assert!(
        stderr.contains("recordings is a file, not a folder"),
        "stderr does not say what blocks the folder: {stderr}"
    );
    assert!(
        !stderr.contains("Recording"),
        "no recording started: {stderr}"
    );
    assert_eq!(std::fs::read(&recordings).expect("read file"), b"keep");
    assert!(!base.join("take.wav").exists(), "no output written");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_record_out_ending_in_dotdot_resolves_the_take_folder_without_creating_the_missing_folder() {
    let base = std::env::temp_dir().join(format!("gk-rec-dotdot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    // A file at ./recordings blocks the resolved take folder; the error names ./recordings,
    // proving `newdir/..` resolved to `.` lexically without creating `newdir`. (No capture
    // backend is planned here, so with no blocker no take folder would be created either.)
    std::fs::write(base.join("recordings"), b"keep").expect("recordings file");
    let rec = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "grid 2", "newdir/.."])
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&rec.stderr);
    assert_eq!(rec.status.code(), Some(1), "record exit: {rec:?}");
    let resolved = std::path::Path::new(".").join("recordings");
    let expected = format!("{} is a file, not a folder", resolved.display());
    assert!(
        stderr.contains(&expected),
        "the take folder is beside the resolved output ({expected}): {stderr}"
    );
    assert!(
        !base.join("newdir").exists(),
        "newdir/.. must not create a missing newdir: {stderr}"
    );
    assert_eq!(
        std::fs::read(base.join("recordings")).expect("read file"),
        b"keep"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_broken_symlink_as_repl_outdir_is_named() {
    let (base, src, link) = broken_symlink_base("repl");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["repl"])
        .arg(&src)
        .arg(&link)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a broken symlink (it points to missing-folder, which does not exist), not a folder",
            link.display()
        )),
        "stderr does not name the broken symlink: {stderr}"
    );
    assert!(!stderr.contains("File exists"), "raw errno in: {stderr}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn repl_refuses_an_unusable_outdir_before_resolving_the_source() {
    let base = std::env::temp_dir().join(format!("gk-repl-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let outfile = base.join("outfile");
    std::fs::write(&outfile, b"keep").expect("outfile");
    // A directory as SOURCE is refused by source resolution; with the order fixed the OUTDIR
    // error wins, so a YouTube search/download cannot start for a folder that cannot take a take.
    let src = base.join("as_dir");
    std::fs::create_dir_all(&src).expect("source dir");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["repl"])
        .arg(&src)
        .arg(&outfile)
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "exit: {out:?}");
    assert!(
        stderr.contains(&format!(
            "{} is a file, not a folder; give a folder name or delete the file",
            outfile.display()
        )),
        "stderr does not name the OUTDIR blocker: {stderr}"
    );
    assert!(
        !stderr.contains("cannot read source"),
        "source was resolved before OUTDIR was refused: {stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "no search/download output before the refusal: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read(&outfile).expect("outfile"), b"keep");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn output_write_blockers_are_refused_before_the_source_is_resolved() {
    let base = std::env::temp_dir().join(format!("gk-out-preflight-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("temp base");
    let blocker = base.join("blocker");
    std::fs::write(&blocker, b"x").expect("blocker file");
    let missing = base.join("missing.wav");
    let url = std::ffi::OsStr::new("https://127.0.0.1:1/x");

    // A file where the output folder must be: `gk -e`, `gk run` and `gk lib` refuse the output
    // path before resolving SOURCE, with the same exit 3 and message the write reports.
    let blocked_out = blocker.join("out.wav");
    for (tag, args) in [
        (
            "gk -e",
            vec![
                "-e".as_ref(),
                "grid 2".as_ref(),
                url,
                blocked_out.as_os_str(),
            ],
        ),
        ("gk lib", vec!["lib".as_ref(), url, blocked_out.as_os_str()]),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(&args)
            .output()
            .expect("run the CLI");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(3), "{tag}: {run:?}");
        assert!(
            stderr.contains("UNKNOWN: cannot write")
                && stderr.contains(&format!(
                    "{} is a file, not a folder; remove it or choose another path",
                    blocker.display()
                )),
            "{tag}: {stderr}"
        );
        assert!(
            !stderr.contains("cannot read source") && !stderr.contains("Downloading"),
            "{tag}: SOURCE was resolved before the output refusal: {stderr}"
        );
        assert!(!base.join("downloads").exists(), "{tag}: downloads created");
    }

    // A directory sitting at the MP3 target names the MP3, and does it before SOURCE.
    let mp3_dir = base.join("mp3block");
    std::fs::create_dir_all(mp3_dir.join("out.mp3")).expect("mp3 dir");
    let run = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2"])
        .arg(&missing)
        .arg(mp3_dir.join("out.wav"))
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(3), "mp3 dir: {run:?}");
    assert!(
        stderr.contains("cannot write")
            && stderr.contains("out.mp3")
            && !stderr.contains("out.wav"),
        "the error must name the MP3 target only: {stderr}"
    );
    assert!(
        !stderr.contains("cannot read source"),
        "source was resolved before the MP3 refusal: {stderr}"
    );

    // `gk --record` refuses the same blocked output before opening the mic or creating recordings/.
    let rec = Command::new(env!("CARGO_BIN_EXE_gk"))
        .current_dir(&base)
        .env("PATH", "/nonexistent")
        .args(["--record", "0.1", "-e", "grid 2"])
        .arg(blocker.join("take.wav"))
        .output()
        .expect("run the CLI");
    let stderr = String::from_utf8_lossy(&rec.stderr);
    assert_eq!(rec.status.code(), Some(3), "record: {rec:?}");
    assert!(
        stderr.contains("is a file, not a folder") && !stderr.contains("Recording"),
        "record did not refuse the output before the mic: {stderr}"
    );
    assert!(!base.join("recordings").exists(), "no recordings/ folder");

    #[cfg(unix)]
    {
        // A read-only output folder is refused before SOURCE, too.
        use std::os::unix::fs::PermissionsExt;
        let locked = base.join("locked");
        std::fs::create_dir_all(&locked).expect("locked dir");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555))
            .expect("chmod locked");
        let run = Command::new(env!("CARGO_BIN_EXE_gk"))
            .args(["-e", "grid 2"])
            .arg(&missing)
            .arg(locked.join("out.wav"))
            .output()
            .expect("run the CLI");
        let stderr = String::from_utf8_lossy(&run.stderr);
        let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755));
        assert_eq!(run.status.code(), Some(3), "read-only: {run:?}");
        assert!(
            stderr.contains("cannot write") && stderr.contains("permission denied"),
            "read-only stderr: {stderr}"
        );
        assert!(
            !stderr.contains("cannot read source"),
            "source was resolved before the read-only refusal: {stderr}"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}
