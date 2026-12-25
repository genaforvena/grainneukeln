//! The README's output naming rule: a `.wav`/`.mp3` OUT swaps the other extension, an existing
//! folder gets `out.wav`/`out.mp3` inside it, and any other name gets both extensions appended
//! (`notes.txt` writes `notes.txt.wav` and `notes.txt.mp3`).

use std::path::{Path, PathBuf};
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

fn gk(args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(args)
        .output()
        .expect("the CLI runs")
}

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    // Tests run in parallel threads of one binary, so the PID alone is not unique: a shared
    // tag (`mp3`) let the dotfile test's cleanup delete the render's folder mid-write.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-outname-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    (dir, src)
}

#[test]
fn other_out_name_gets_both_extensions_appended() {
    let (dir, src) = setup("dotted");
    let out = dir.join("notes.txt");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let wav_exists = dir.join("notes.txt.wav").exists();
    let mp3_exists = dir.join("notes.txt.mp3").exists();
    let replaced_exists = dir.join("notes.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "render failed: {stderr}");
    assert!(wav_exists, "notes.txt.wav written");
    assert!(mp3_exists, "notes.txt.mp3 written");
    assert!(!replaced_exists, "notes.wav must not be written");
}

#[test]
fn mp3_out_name_keeps_both_halves() {
    let (dir, src) = setup("mp3");
    let out = dir.join("friend.mp3");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let wav_exists = dir.join("friend.wav").exists();
    let mp3_exists = dir.join("friend.mp3").exists();
    let appended_exists = dir.join("friend.mp3.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "render failed: {stderr}");
    assert!(wav_exists, "friend.wav written");
    assert!(mp3_exists, "friend.mp3 written");
    assert!(!appended_exists, "friend.mp3.wav must not be written");
}

#[test]
fn dotdot_wav_out_keeps_its_name_and_swaps_the_other_extension() {
    for (tag, out_name, other_name) in [
        ("dotdotwav", "..wav", "..mp3"),
        ("dotdotmp3", "..mp3", "..wav"),
    ] {
        let (dir, src) = setup(tag);
        let out = dir.join(out_name);
        let run = gk(&[
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        let named_exists = dir.join(out_name).exists();
        let other_exists = dir.join(other_name).exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(run.status.success(), "{out_name} render failed: {stderr}");
        assert!(named_exists, "{out_name} written under its own name");
        assert!(other_exists, "{other_name} written as the swapped half");
    }
}

#[test]
fn existing_out_folder_gets_out_names_inside() {
    let (dir, src) = setup("folder");
    let folder = dir.join("takes");
    std::fs::create_dir_all(&folder).expect("folder");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        folder.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let wav_exists = folder.join("out.wav").exists();
    let mp3_exists = folder.join("out.mp3").exists();
    let sibling_exists = dir.join("takes.wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "render failed: {stderr}");
    assert!(wav_exists, "takes/out.wav written");
    assert!(mp3_exists, "takes/out.mp3 written");
    assert!(!sibling_exists, "takes.wav must not be written");
}

#[test]
fn missing_out_with_trailing_separator_writes_stem_not_hidden_files() {
    let (dir, src) = setup("trailslash");
    let mut raw = dir.join("newdir").into_os_string();
    raw.push("/");
    let out = PathBuf::from(raw);
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let wav_exists = dir.join("newdir.wav").exists();
    let mp3_exists = dir.join("newdir.mp3").exists();
    let folder_exists = dir.join("newdir").exists();
    let hidden_wav = dir.join("newdir").join(".wav").exists();
    let hidden_mp3 = dir.join("newdir").join(".mp3").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "render failed: {stderr}");
    assert!(wav_exists, "newdir.wav written");
    assert!(mp3_exists, "newdir.mp3 written");
    assert!(!folder_exists, "newdir/ was not created for hidden files");
    assert!(!hidden_wav && !hidden_mp3, "no hidden .wav/.mp3 written");
}

#[test]
fn trailing_dotdot_out_resolves_to_the_folder_it_names() {
    let (dir, src) = setup("dotdotout");
    let out = dir.join("newdir").join("..");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let wav_exists = dir.join("out.wav").exists();
    let mp3_exists = dir.join("out.mp3").exists();
    let stray_dir = dir.join("newdir").exists();
    let hidden_like = dir.join("newdir").join("...wav").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(run.status.success(), "render failed: {stderr}");
    assert!(
        wav_exists,
        "newdir/.. names the existing folder, so out.wav is written in it"
    );
    assert!(mp3_exists, "out.mp3 is written beside out.wav");
    assert!(
        !stray_dir,
        "newdir/ is not created just to reach its parent"
    );
    assert!(!hidden_like, "no ...wav is written under newdir/");
}

#[test]
fn a_missing_folder_before_dotdot_is_resolved_without_creating_it_and_keeps_folder_style_refusal() {
    let (dir, src) = setup("middotdot");
    let out = dir.join("missing").join("..").join("out.wav");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let wrote = dir.join("out.wav").exists() && dir.join("out.mp3").exists();
    let stray = dir.join("missing").exists();
    assert!(run.status.success(), "render failed: {stderr}");
    assert!(
        wrote,
        "missing/../out.wav writes out.wav in the folder it names"
    );
    assert!(!stray, "the missing folder before .. is not created");

    let victim = dir.join("victim.wav");
    std::fs::write(&victim, b"keep me").expect("seed the victim");
    let mut raw = std::ffi::OsString::from(dir.join("missing2").join("..").join("victim.wav"));
    raw.push("/");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        raw.as_os_str(),
    ]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let kept = std::fs::read(&victim).expect("victim still there");
    let stray = dir.join("missing2").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(2), "stderr: {stderr}");
    assert!(
        stderr.contains("is a file, not a folder"),
        "the existing victim is named as a file: {stderr}"
    );
    assert_eq!(kept, b"keep me", "the folder-style OUT did not replace it");
    assert!(!stray, "the missing folder before .. is not created");
}

#[test]
fn out_trailing_separator_on_an_existing_file_is_refused_before_writing() {
    for (tag, out_name, old_other) in [
        ("victimwav", "victim.wav", None),
        ("victimmp3", "victim.mp3", Some("victim.wav")),
    ] {
        let (dir, src) = setup(tag);
        let victim = dir.join(out_name);
        std::fs::write(&victim, b"keep me").expect("seed the file");
        if let Some(other) = old_other {
            std::fs::write(dir.join(other), b"keep the other").expect("seed the other half");
        }
        let mut raw = victim.into_os_string();
        raw.push("/");
        let out = PathBuf::from(raw);
        let run = gk(&[
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        let victim_bytes = std::fs::read(dir.join(out_name)).expect("victim still there");
        let other_bytes = old_other.map(|n| std::fs::read(dir.join(n)).expect("other half"));
        let unexpected = ["out.wav", "out.mp3"].iter().any(|n| dir.join(n).exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(run.status.code(), Some(2), "stderr: {stderr}");
        assert!(
            stderr.contains("is a file, not a folder"),
            "names the existing file: {stderr}"
        );
        assert_eq!(victim_bytes, b"keep me", "victim unchanged for {out_name}");
        if let Some(bytes) = other_bytes {
            assert_eq!(bytes, b"keep the other", "other half unchanged");
        }
        assert!(!unexpected, "no new output written for {out_name}");
    }
    // `gk lib` takes the same OUT path rule.
    let (dir, src) = setup("libvictim");
    let victim = dir.join("victim.wav");
    std::fs::write(&victim, b"keep me").expect("seed the file");
    let mut raw = victim.into_os_string();
    raw.push("/");
    let out = PathBuf::from(raw);
    let run = gk(&["lib".as_ref(), src.as_os_str(), out.as_os_str()]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let bytes = std::fs::read(dir.join("victim.wav")).expect("victim still there");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(2), "lib stderr: {stderr}");
    assert!(
        stderr.contains("is a file, not a folder"),
        "lib names the existing file: {stderr}"
    );
    assert_eq!(bytes, b"keep me", "lib leaves the victim unchanged");
}

#[test]
fn out_dot_folder_spelling_on_an_existing_file_is_refused_before_writing() {
    for (tag, suffix) in [("dot", "/."), ("dotdot", "/..")] {
        let (dir, src) = setup(tag);
        let victim = dir.join("victim.wav");
        std::fs::write(&victim, b"keep me").expect("seed the file");
        let mut raw = victim.into_os_string();
        raw.push(suffix);
        let out = PathBuf::from(raw);
        let run = gk(&[
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        let victim_bytes = std::fs::read(dir.join("victim.wav")).expect("victim still there");
        let unexpected = ["out.wav", "out.mp3"].iter().any(|n| dir.join(n).exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(run.status.code(), Some(2), "suffix {suffix}: {stderr}");
        assert!(
            stderr.contains("is a file, not a folder"),
            "suffix {suffix} names the existing file: {stderr}"
        );
        assert_eq!(victim_bytes, b"keep me", "victim unchanged for {suffix}");
        assert!(!unexpected, "no new output written for {suffix}");
    }
    // `gk lib` takes the same OUT path rule.
    let (dir, src) = setup("libdotvictim");
    let victim = dir.join("victim.wav");
    std::fs::write(&victim, b"keep me").expect("seed the file");
    let mut raw = victim.into_os_string();
    raw.push("/.");
    let out = PathBuf::from(raw);
    let run = gk(&["lib".as_ref(), src.as_os_str(), out.as_os_str()]);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let bytes = std::fs::read(dir.join("victim.wav")).expect("victim still there");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(2), "lib stderr: {stderr}");
    assert!(
        stderr.contains("is a file, not a folder"),
        "lib names the existing file: {stderr}"
    );
    assert_eq!(bytes, b"keep me", "lib leaves the victim unchanged");
}

#[test]
fn dotfile_wav_and_mp3_out_names_keep_their_name_and_swap_the_other() {
    for (out_name, wav_name, mp3_name, forbidden) in [
        (".wav", ".wav", ".mp3", ".wav.wav"),
        (".mp3", ".wav", ".mp3", ".mp3.wav"),
    ] {
        let (dir, src) = setup(out_name.trim_start_matches('.'));
        let out = dir.join(out_name);
        let run = gk(&[
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        let wav_exists = dir.join(wav_name).exists();
        let mp3_exists = dir.join(mp3_name).exists();
        let forbidden_exists = dir.join(forbidden).exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            run.status.success(),
            "render failed for {out_name}: {stderr}"
        );
        assert!(wav_exists, "{wav_name} written for OUT {out_name}");
        assert!(mp3_exists, "{mp3_name} written for OUT {out_name}");
        assert!(!forbidden_exists, "{forbidden} must not be written");
    }
}

#[test]
fn uppercase_wav_and_mp3_out_names_swap_the_other_extension() {
    // A user typing OUT.WAV expects OUT.WAV and its MP3 sibling, just like out.wav/out.mp3,
    // and on Windows/macOS the extension is the same file name case-insensitively.
    for (tag, out_name, wav_name, mp3_name, forbidden) in [
        (
            "upperwav",
            "Friend.WAV",
            "Friend.WAV",
            "Friend.mp3",
            "Friend.WAV.wav",
        ),
        (
            "uppermp3",
            "Friend.MP3",
            "Friend.wav",
            "Friend.MP3",
            "Friend.MP3.wav",
        ),
    ] {
        let (dir, src) = setup(tag);
        let out = dir.join(out_name);
        let run = gk(&[
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&run.stderr);
        let wav_exists = dir.join(wav_name).exists();
        let mp3_exists = dir.join(mp3_name).exists();
        let forbidden_exists = dir.join(forbidden).exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            run.status.success(),
            "render failed for {out_name}: {stderr}"
        );
        assert!(wav_exists, "{wav_name} written for OUT {out_name}");
        assert!(mp3_exists, "{mp3_name} written for OUT {out_name}");
        assert!(!forbidden_exists, "{forbidden} must not be written");
    }
}

#[test]
fn empty_out_dump_and_outdir_are_refused_without_writing() {
    let (dir, src) = setup("empty");
    let cli = env!("CARGO_BIN_EXE_gk");
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(cli)
            .current_dir(&dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("the CLI runs")
    };
    let script: &std::ffi::OsStr = "grid 2".as_ref();
    let out = dir.join("out.wav");

    let run_expr = run(&["-e".as_ref(), script, src.as_os_str(), "".as_ref()]);
    assert_eq!(run_expr.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&run_expr.stderr).contains("OUT is empty"),
        "{run_expr:?}"
    );

    let run_lib = run(&["lib".as_ref(), src.as_os_str(), "".as_ref()]);
    assert_eq!(run_lib.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&run_lib.stderr).contains("OUT is empty"),
        "{run_lib:?}"
    );

    let run_dump = run(&[
        "-e".as_ref(),
        script,
        src.as_os_str(),
        out.as_os_str(),
        "--dump-grains".as_ref(),
        "".as_ref(),
    ]);
    assert_eq!(run_dump.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&run_dump.stderr).contains("--dump-grains needs a PATH"),
        "{run_dump:?}"
    );

    let run_repl = run(&["repl".as_ref(), src.as_os_str(), "".as_ref()]);
    assert_eq!(run_repl.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&run_repl.stderr).contains("OUTDIR is empty"),
        "{run_repl:?}"
    );

    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("read temp dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(names, ["src.wav"], "nothing written for an empty path");
}

#[test]
fn a_whitespace_only_source_is_refused_before_a_youtube_search() {
    let (dir, _src) = setup("blank-source");
    let cli = env!("CARGO_BIN_EXE_gk");
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(cli)
            .current_dir(&dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("the CLI runs")
    };
    let script: &std::ffi::OsStr = "grid 2".as_ref();
    let out = dir.join("out.wav");

    let cases: Vec<(&str, Vec<&std::ffi::OsStr>)> = vec![
        (
            "-e",
            vec!["-e".as_ref(), script, "   ".as_ref(), out.as_os_str()],
        ),
        (
            "lib",
            vec!["lib".as_ref(), " \t ".as_ref(), out.as_os_str()],
        ),
        (
            "repl",
            vec!["repl".as_ref(), "\n ".as_ref(), "takes".as_ref()],
        ),
    ];
    for (name, args) in cases {
        let got = run(&args);
        let stderr = String::from_utf8_lossy(&got.stderr);
        assert_eq!(got.status.code(), Some(2), "{name}: {got:?}");
        assert!(stderr.contains("SOURCE is empty"), "{name}: {stderr}");
        let stdout = String::from_utf8_lossy(&got.stdout);
        assert!(
            !stdout.contains("Searching YouTube"),
            "{name} searched YouTube: {stdout}"
        );
    }
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("read temp dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(names, ["src.wav"], "nothing written for a blank SOURCE");
}
