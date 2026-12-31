//! `gk repl SOURCE OUTDIR` keeps the session going after a bad line: the bad line prints its note, the
//! next script still renders as 001.wav (the numbering counts rendered scripts only), and `:q` leaves.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header).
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

#[test]
fn a_bad_line_does_not_end_the_session() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    let mut child = Command::new(cli)
        .arg("repl")
        .arg(&src)
        .arg(&outdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"frobnicate 9\ngrid 2\n:q\ngrid 1\n")
        .expect("write the session");
    let run = child.wait_with_output().expect("the session ends");
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    let rendered_first = outdir.join("001.wav").exists();
    let rendered_second = outdir.join("002.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "the session exits 0: {stderr}");
    assert!(
        stderr.contains("unknown operator 'frobnicate'"),
        "the bad line says why: {stderr}"
    );
    assert!(
        rendered_first,
        "the line after the bad one renders as 001.wav"
    );
    assert!(!rendered_second, ":q ends the session before the last line");
}

#[test]
fn an_unknown_colon_command_is_a_repl_error_not_a_script_line() {
    // Novice PROGRAM #2765: `:help` and `:qu` were parsed as unknown script operators and then
    // reported as a script that placed no grains. Any `:word` is a REPL command: unknown ones
    // name the real commands (with a did-you-mean) and render nothing.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-cmd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    let (ok, stderr) = run_repl(
        cli,
        &[],
        &src,
        &outdir,
        b":help\n:frob\n:qu\n:h\n:he\n:zz\n:98\n:\xe4\xb8\xad\xe6\x96\x87\n:stop\ngrid 2\n:q\ngrid 1\n",
    );
    let rendered_first = outdir.join("001.wav").exists();
    let rendered_second = outdir.join("002.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(stderr.contains("REPL commands:"), "{stderr}");
    assert!(
        stderr.contains("Script ranges:")
            && stderr.contains("@ 25..50")
            && stderr.contains("from C..D"),
        ":help teaches ranges: {stderr}"
    );
    assert!(
        stderr.contains("':qu' is not a REPL command; did you mean ':q'?"),
        "{stderr}"
    );
    assert!(
        stderr.contains("':h' is not a REPL command; did you mean ':help'?"),
        "a prefix of :help suggests :help, not :q (which quits): {stderr}"
    );
    assert!(
        stderr.contains("':he' is not a REPL command; did you mean ':help'?"),
        "a prefix of :help suggests :help, not :q (which quits): {stderr}"
    );
    assert!(
        stderr.contains("':frob' is not a REPL command; the REPL commands are"),
        "{stderr}"
    );
    for bad in [":zz", ":98", ":中文"] {
        assert!(
            stderr.contains(&format!(
                "'{bad}' is not a REPL command; the REPL commands are"
            )),
            "a short unrelated command gets no did-you-mean hint: {stderr}"
        );
    }
    assert!(
        stderr.contains(":q or :quit (quit)"),
        "the unknown-command list names :quit like :help does: {stderr}"
    );
    assert!(!stderr.contains("unknown operator"), "{stderr}");
    assert!(!stderr.contains("placed no grains"), "{stderr}");
    assert!(rendered_first, "grid 2 still renders as 001.wav: {stderr}");
    assert!(
        !rendered_second,
        ":q leaves before grid 1; commands consume no take number"
    );
}

#[test]
fn repl_patterns_command_lists_names_and_slot_characters() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-patterns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b":patterns\n:q\n");
    let rendered = outdir.join("001.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(
        stderr.contains("Built-in pattern names") && stderr.contains("tresillo"),
        ":patterns prints the pattern table: {stderr}"
    );
    assert!(
        stderr.contains("hits x X 1 # o") && stderr.contains("rests . - _ 0"),
        ":patterns prints the slot characters: {stderr}"
    );
    assert!(
        stderr.contains("pat tresillo @ 25..50") && stderr.contains("from C..D"),
        ":patterns teaches ranges: {stderr}"
    );
    assert!(!rendered, ":patterns is informational and renders no take");
}

#[test]
fn classic_mac_cr_line_endings_separate_repl_lines() {
    // A lone CR ends a line like LF/CRLF in scripts; in the REPL it must also end a line, so
    // `:q` on its own CR-separated line quits instead of being evaluated as a script statement.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-cr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\r:q\rgrid 1\r");
    let rendered_first = outdir.join("001.wav").exists();
    let rendered_second = outdir.join("002.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(
        !stderr.contains("unknown operator ':q'"),
        ":q is a REPL command: {stderr}"
    );
    assert!(rendered_first, "grid 2 renders as 001.wav: {stderr}");
    assert!(!rendered_second, ":q leaves before grid 1");
}

/// Run `gk repl` (with `extra` flags) over `src` feeding `input` on stdin; returns (status success, stderr).
fn run_repl(cli: &Path, extra: &[&str], src: &Path, outdir: &Path, input: &[u8]) -> (bool, String) {
    let mut child = Command::new(cli)
        .arg("repl")
        .args(extra)
        .arg(src)
        .arg(outdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI runs");
    // The CLI may reject a flag or --play and exit before reading stdin, so the pipe can close
    // under us; BrokenPipe is expected then, not a test failure.
    let mut stdin = child.stdin.take().expect("stdin");
    if let Err(e) = stdin.write_all(input) {
        assert_eq!(
            e.kind(),
            std::io::ErrorKind::BrokenPipe,
            "write the session: {e}"
        );
    }
    drop(stdin);
    let run = child.wait_with_output().expect("the session ends");
    (
        run.status.success(),
        String::from_utf8_lossy(&run.stderr).into_owned(),
    )
}

#[test]
fn reopening_a_nonempty_outdir_keeps_its_takes() {
    // Oracle #1637: the numbering restarted at 001 on every session, so a second session overwrote the
    // first take. The next free number is used instead, and the earlier files are untouched.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-reopen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    std::fs::create_dir_all(&outdir).expect("out dir");
    let first = outdir.join("001.wav");
    std::fs::write(&first, b"an earlier take").expect("seed the first take");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\n:q\n");
    let second = outdir.join("002.wav").exists();
    let kept = std::fs::read(&first).ok();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert_eq!(
        kept.as_deref(),
        Some(&b"an earlier take"[..]),
        "the earlier take is not overwritten"
    );
    assert!(second, "the new take is 002.wav");
}

#[cfg(unix)]
#[test]
fn a_broken_symlink_at_a_take_number_is_kept_and_the_next_number_is_used() {
    // `exists()` follows a dangling symlink and says false, so the REPL chose 001.wav and its
    // atomic rename replaced the user's symlink. An occupied take name is skipped like any file.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-symlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    std::fs::create_dir_all(&outdir).expect("out dir");
    let dangling = outdir.join("001.wav");
    std::os::unix::fs::symlink("missing-target.wav", &dangling).expect("dangling symlink");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\n:q\n");
    let is_still_link = std::fs::symlink_metadata(&dangling)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    let target_absent = !outdir.join("missing-target.wav").exists();
    let no_mp3 = !outdir.join("001.mp3").exists();
    let second = outdir.join("002.wav").exists() && outdir.join("002.mp3").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(is_still_link, "the dangling symlink is not replaced");
    assert!(target_absent, "the symlink target is not written");
    assert!(no_mp3, "001.mp3 is not written beside the kept symlink");
    assert!(second, "the take renders as 002.wav and 002.mp3: {stderr}");
}

#[test]
fn play_needs_a_terminal_and_piped_input_stays_export_only() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-play-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    // The CLI rejects the pipe before reading it. An empty input still makes stdin
    // a pipe, without racing a write against that expected exit.
    let (ok, stderr) = run_repl(cli, &["--play"], &src, &dir.join("out"), b"");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!ok, "--play with piped input is refused: {stderr}");
    assert!(
        stderr.contains("--play needs a terminal"),
        "the refusal says why: {stderr}"
    );
}

#[test]
fn a_missing_outdir_is_created() {
    // `gk repl SRC NEWDIR` used to fail every render ("cannot write ... could not be created"): nothing
    // created OUTDIR, while `gk -e` and `gk run` write into a new path. The session creates it at start.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-mkdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("fresh").join("out");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\n:q\n");
    let rendered = outdir.join("001.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(
        rendered,
        "the first take is written into the new OUTDIR: {stderr}"
    );
}

#[test]
fn a_missing_outdir_with_a_trailing_slash_or_dot_is_created() {
    // `gk repl SRC NEWDIR/.` failed with "cannot create NEWDIR/.: no such file" because
    // `fs::create_dir_all` cannot create NEWDIR through a trailing `/.` while NEWDIR is missing.
    // Both spellings name NEWDIR, so the folder is created and the first take lands inside it.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-mkdir-dot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let fresh = dir.join("fresh");
    for suffix in ["/.", "/", "/./"] {
        let _ = std::fs::remove_dir_all(&fresh);
        let outdir = format!("{}{suffix}", fresh.display());
        let (ok, stderr) = run_repl(cli, &[], &src, Path::new(&outdir), b"grid 2\n:q\n");
        let rendered = fresh.join("001.wav").exists();
        assert!(ok, "the session exits 0 for {suffix}: {stderr}");
        assert!(
            rendered,
            "the first take is written into the new OUTDIR for {suffix}: {stderr}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_repl_outdir_with_a_missing_folder_before_dotdot_resolves_without_creating_it() {
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-middotdot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("missing").join("..").join("takes");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\n:q\n");
    let rendered = dir.join("takes").join("001.wav").exists();
    let stray = dir.join("missing").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(
        rendered,
        "the take is written into the resolved OUTDIR: {stderr}"
    );
    assert!(
        !stray,
        "the missing folder before .. is not created: {stderr}"
    );
}

#[test]
fn a_repl_outdir_ending_in_dotdot_resolves_without_creating_the_missing_folder() {
    // `gk repl SRC NEWDIR/..` names the folder above NEWDIR (`.` here), like `gk -e`'s OUT.
    // `create_dir_all("newdir/..")` used to create `newdir` as a side effect and then write
    // through `newdir/..`; no `newdir` should be left behind.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-dotdot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let fresh = dir.join("fresh");
    let outdir = format!("{}/..", fresh.display());
    let (ok, stderr) = run_repl(cli, &[], &src, Path::new(&outdir), b"grid 2\n:q\n");
    let rendered = dir.join("001.wav").exists();
    let fresh_created = fresh.exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(
        rendered,
        "the first take is written into the folder NEWDIR/.. names: {stderr}"
    );
    assert!(
        !fresh_created,
        "the missing NEWDIR is not created: {stderr}"
    );
}

#[test]
fn an_outdir_that_is_a_file_says_so_without_the_os_error_suffix() {
    // `gk repl SRC SOME_FILE` printed "File exists (os error 17)" like a raw Rust error; every
    // other write/read error reads plainly (no `(os error N)` suffix).
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-outfile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("not-a-dir");
    std::fs::write(&outdir, b"x").expect("blocking file");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\n");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!ok, "an OUTDIR that is a file is refused: {stderr}");
    assert!(stderr.contains("is a file, not a folder"), "{stderr}");
    assert!(
        stderr.contains("give a folder name or delete the file"),
        "{stderr}"
    );
    assert!(!stderr.contains("(os error"), "{stderr}");
}

#[test]
fn an_unknown_flag_is_rejected_before_the_source_is_read() {
    // Same rule as the script forms (novice #2614): `gk repl SRC OUT --bogus` must not
    // be taken as a path; it is refused with exit 2 before any session starts.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-flag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let (ok, stderr) = run_repl(cli, &["--bogus"], &src, &dir.join("out"), b"grid 2\n");
    let (ok_short, stderr_short) = run_repl(cli, &["-x"], &src, &dir.join("out"), b"grid 2\n");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!ok, "an unknown repl flag is refused: {stderr}");
    assert!(stderr.contains("unknown flag --bogus"), "{stderr}");
    assert!(
        !ok_short,
        "a single-dash repl flag is refused: {stderr_short}"
    );
    assert!(stderr_short.contains("unknown flag -x"), "{stderr_short}");
}

#[test]
fn reopening_an_outdir_with_only_an_mp3_keeps_that_file() {
    // A take has two files (NNN.wav and NNN.mp3); the next-free scan checked only the WAV, so an
    // existing 001.mp3 was silently overwritten when the new take wrote its MP3.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-mp3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    std::fs::create_dir_all(&outdir).expect("out dir");
    let earlier_mp3 = outdir.join("001.mp3");
    std::fs::write(&earlier_mp3, b"an earlier mp3").expect("seed the earlier file");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\n:q\n");
    let kept = std::fs::read(&earlier_mp3).ok();
    let new_wav = outdir.join("002.wav").exists();
    let new_mp3 = outdir.join("002.mp3").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert_eq!(
        kept.as_deref(),
        Some(&b"an earlier mp3"[..]),
        "the earlier MP3 is not overwritten"
    );
    assert!(new_wav && new_mp3, "the new take is 002.wav and 002.mp3");
}

#[test]
fn a_take_number_that_names_the_source_skips_to_the_next_free_number() {
    // A source inside OUTDIR named 002.wav: the first line renders 001.wav, then take 002
    // collides with the source. The line must not be dropped or overwrite the source; it
    // renders as 003.wav and the source bytes are untouched.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-src-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let outdir = dir.join("out");
    std::fs::create_dir_all(&outdir).expect("out dir");
    let src = outdir.join("002.wav");
    write_silent_wav(&src, 44100);
    let before = std::fs::read(&src).expect("read source");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2\ngrid 2\n:q\n");
    let first = outdir.join("001.wav");
    let third = outdir.join("003.wav");
    let third_mp3 = outdir.join("003.mp3");
    let after = std::fs::read(&src).ok();
    let rendered_first = first.exists();
    let rendered_third = third.exists() && third_mp3.exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert_eq!(
        after.as_deref(),
        Some(&before[..]),
        "the source file is untouched"
    );
    assert!(rendered_first, "the first line renders 001.wav: {stderr}");
    assert!(
        rendered_third,
        "the second line skips the source take 002 and renders 003.wav: {stderr}"
    );
    assert!(
        stderr.contains("is the source; skipping to the next free take"),
        "the collision says why the number was skipped: {stderr}"
    );
}

#[test]
fn a_repl_url_source_downloads_inside_the_outdir() {
    // `source::resolve` downloads into the parent of its destination. Passing OUTDIR as if it
    // were a file put the source beside OUTDIR (OUTDIR/../downloads) instead of with the takes;
    // a writable OUTDIR with a read-only parent could not download at all.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-url-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fixture = dir.join("fixture.wav");
    write_silent_wav(&fixture, 44100);
    let body = std::fs::read(&fixture).expect("read fixture");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local server");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let port = listener.local_addr().expect("server address").port();
    let server = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // Windows' accept inherits the listener's nonblocking mode; force blocking
                    // so a split request is read to its end, not dropped as WouldBlock.
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    // Read the request headers to their end and close with a FIN only after the
                    // client leaves: closing with unread request bytes sends an RST on Windows
                    // (error 10053) that can abort the client before it reads the response.
                    let mut req = Vec::with_capacity(1024);
                    let mut chunk = [0u8; 1024];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") && req.len() < 64 * 1024 {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => req.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                    let mut sink = [0u8; 256];
                    while matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
                    return true;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => return false,
            }
        }
    });
    let outdir = dir.join("takes").join("run");
    let url = format!("http://127.0.0.1:{port}/remote.wav");
    let (ok, stderr) = run_repl(cli, &[], Path::new(&url), &outdir, b":q\n");
    let served = server.join().unwrap_or(false);
    let inside = outdir.join("downloads").join("remote.wav").exists();
    let beside = dir.join("takes").join("downloads").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(served, "the local server received the download: {stderr}");
    assert!(
        inside,
        "the URL source is saved in OUTDIR/downloads: {stderr}"
    );
    assert!(!beside, "the download is not beside OUTDIR in its parent");
}

#[test]
fn a_line_that_is_not_utf8_is_dropped_and_the_session_goes_on() {
    // Invalid bytes used to end the REPL silently (exit 0, no note, later lines lost). A bad line
    // is dropped with a note like any other bad statement, and the next line still renders.
    let cli = Path::new(env!("CARGO_BIN_EXE_gk"));
    let dir = std::env::temp_dir().join(format!("gk-repl-utf8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let outdir = dir.join("out");
    let (ok, stderr) = run_repl(cli, &[], &src, &outdir, b"grid 2 \xff\n\ngrid 2\n:q\n");
    let rendered_first = outdir.join("001.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ok, "the session exits 0: {stderr}");
    assert!(
        stderr.contains("that line is not valid UTF-8; dropped"),
        "the bad line says why it was dropped: {stderr}"
    );
    assert!(
        rendered_first,
        "the line after the bad one renders as 001.wav: {stderr}"
    );
}
