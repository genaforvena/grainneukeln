//! A render must never write over its own source: `gk -e 'grid 2' song.mp3 song.wav` writes
//! song.wav and song.mp3, which would silently replace the source song.mp3.

use std::path::{Path, PathBuf};
use std::process::Command;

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

#[test]
fn out_naming_the_source_wav_is_refused() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-wav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("same.wav");
    write_silent_wav(&src, 44100);
    let before = std::fs::read(&src).expect("read source");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        src.as_os_str(),
    ]);
    let after = std::fs::read(&src).expect("source still there");
    let err = String::from_utf8_lossy(&run.stderr);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(2), "refused: {err}");
    assert!(err.contains("refusing to overwrite the source"), "{err}");
    assert_eq!(before, after, "the source bytes are untouched");
}

#[test]
fn out_with_the_source_mp3_stem_is_refused() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-mp3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let wav = dir.join("song.wav");
    write_silent_wav(&wav, 44100);
    // Producing the render writes song.mp3; delete song.wav so only the MP3 is the source.
    let made = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        wav.as_os_str(),
        dir.join("seed.wav").as_os_str(),
    ]);
    assert!(made.status.success(), "seed render: {made:?}");
    std::fs::rename(dir.join("seed.wav"), &wav).expect("rename wav");
    std::fs::rename(dir.join("seed.mp3"), dir.join("song.mp3")).expect("rename mp3");
    let src = dir.join("song.mp3");
    let before = std::fs::read(&src).expect("read source");
    let out = dir.join("song.wav");
    std::fs::remove_file(&out).expect("remove the intermediate wav");
    let run = gk(&[
        "-e".as_ref(),
        "grid 4".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
    ]);
    let after = std::fs::read(&src).expect("source still there");
    let err = String::from_utf8_lossy(&run.stderr);
    let out_exists = out.exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(2), "refused: {err}");
    assert!(err.contains("refusing to overwrite the source"), "{err}");
    assert_eq!(before, after, "the source MP3 bytes are untouched");
    assert!(!out_exists, "no partial output was written");
}

#[test]
fn dump_grains_naming_an_output_is_refused() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-dump-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let before = std::fs::read(&src).expect("read source");
    // Both files the render writes: OUT.wav and its MP3 sibling.
    for (out_name, dump_name) in [("out.wav", "out.wav"), ("out.wav", "out.mp3")] {
        let out = dir.join(out_name);
        let dump = dir.join(dump_name);
        let run = gk(&[
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out.as_os_str(),
            "--dump-grains".as_ref(),
            dump.as_os_str(),
        ]);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "refused: {err}");
        assert!(err.contains("refusing to overwrite the output"), "{err}");
        assert!(err.contains("--dump-grains"), "{err}");
        assert!(!out.exists(), "no output was written");
        assert!(!dir.join("out.mp3").exists(), "no MP3 sibling was written");
    }
    let after = std::fs::read(&src).expect("source still there");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(before, after, "the source bytes are untouched");
}

#[test]
fn dump_grains_naming_the_source_is_refused() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-dump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let before = std::fs::read(&src).expect("read source");
    let out = dir.join("out.wav");
    let run = gk(&[
        "-e".as_ref(),
        "grid 2".as_ref(),
        src.as_os_str(),
        out.as_os_str(),
        "--dump-grains".as_ref(),
        src.as_os_str(),
    ]);
    let after = std::fs::read(&src).expect("source still there");
    let err = String::from_utf8_lossy(&run.stderr);
    let out_exists = out.exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(2), "refused: {err}");
    assert!(err.contains("refusing to overwrite the source"), "{err}");
    assert_eq!(before, after, "the source bytes are untouched");
    assert!(!out_exists, "nothing was rendered");
}

#[test]
fn dump_grains_naming_the_script_is_refused() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-dump-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let script = dir.join("script.gk");
    let text = b"grid 2\n";
    std::fs::write(&script, text).expect("write script");
    let out = dir.join("out.wav");
    let run = gk(&[
        "run".as_ref(),
        script.as_os_str(),
        src.as_os_str(),
        out.as_os_str(),
        "--dump-grains".as_ref(),
        script.as_os_str(),
    ]);
    let err = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "refused: {err}");
    assert!(err.contains("refusing to overwrite the script"), "{err}");
    assert!(err.contains("--dump-grains"), "{err}");
    assert_eq!(std::fs::read(&script).expect("script still there"), text);
    assert!(!out.exists(), "nothing was rendered");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn out_naming_the_script_is_refused() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let text = b"grid 2\n";
    // A script file whose name is the WAV or the MP3 sibling the OUT would write.
    for script_name in ["take.wav", "take.mp3"] {
        let script = dir.join(script_name);
        std::fs::write(&script, text).expect("write script");
        let out = dir.join("take.wav");
        let run = gk(&[
            "run".as_ref(),
            script.as_os_str(),
            src.as_os_str(),
            out.as_os_str(),
        ]);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "{script_name} refused: {err}");
        assert!(err.contains("refusing to overwrite the script"), "{err}");
        assert_eq!(
            std::fs::read(&script).expect("script still there"),
            text,
            "{script_name} bytes are untouched"
        );
        assert!(!dir.join("take.wav").exists() || script_name == "take.wav");
        let _ = std::fs::remove_file(&script);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn out_spelling_the_gk_script_writes_siblings_and_keeps_the_script() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-self-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let script = dir.join("script.gk");
    let text = b"grid 2\n";
    std::fs::write(&script, text).expect("write script");
    // OUT equal to the script path has an unknown audio extension, so it writes script.gk.wav and
    // script.gk.mp3, not the script itself; the collision check must not refuse it.
    let run = gk(&[
        "run".as_ref(),
        script.as_os_str(),
        src.as_os_str(),
        script.as_os_str(),
    ]);
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "renders: {err}");
    assert_eq!(std::fs::read(&script).expect("script still there"), text);
    assert!(dir.join("script.gk.wav").exists(), "WAV sibling written");
    assert!(dir.join("script.gk.mp3").exists(), "MP3 sibling written");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn path_conflicts_are_refused_before_the_source_is_resolved() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-url-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("out.wav");
    let script = dir.join("script.gk");
    let text = b"grid 2\n";
    std::fs::write(&script, text).expect("write script");
    let url = std::ffi::OsStr::new("https://127.0.0.1:1/x");

    let cases: Vec<(&str, Vec<&std::ffi::OsStr>, &str)> = vec![
        (
            "-e dump names OUT",
            vec![
                "-e".as_ref(),
                "grid 2".as_ref(),
                url,
                out.as_os_str(),
                "--dump-grains".as_ref(),
                out.as_os_str(),
            ],
            "refusing to overwrite the output",
        ),
        (
            "run dump names the script",
            vec![
                "run".as_ref(),
                script.as_os_str(),
                url,
                out.as_os_str(),
                "--dump-grains".as_ref(),
                script.as_os_str(),
            ],
            "refusing to overwrite the script",
        ),
        (
            "lib dump names OUT",
            vec![
                "lib".as_ref(),
                url,
                out.as_os_str(),
                "--dump-grains".as_ref(),
                out.as_os_str(),
            ],
            "refusing to overwrite the output",
        ),
    ];
    for (tag, args, want) in cases {
        let run = gk(&args);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "{tag}: {err}");
        assert!(err.contains(want), "{tag}: {err}");
        assert!(
            !err.contains("Downloading"),
            "{tag}: SOURCE was resolved before the collision refusal: {err}"
        );
        assert!(
            !dir.join("downloads").exists(),
            "{tag}: a downloads folder was created"
        );
        assert!(!out.exists(), "{tag}: nothing was rendered");
        assert_eq!(
            std::fs::read(&script).expect("script still there"),
            text,
            "{tag}: the script is untouched"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn doomed_scripts_are_refused_before_the_source_is_resolved() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-script-url-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out = dir.join("out.wav");
    let empty_script = dir.join("empty.gk");
    std::fs::write(&empty_script, "# nothing\n").expect("write empty script");
    let bogus_script = dir.join("bogus.gk");
    std::fs::write(&bogus_script, "bogus 3\n").expect("write bogus script");
    let url = std::ffi::OsStr::new("https://127.0.0.1:1/x");

    let cases: Vec<(&str, Vec<&std::ffi::OsStr>, &str)> = vec![
        (
            "empty -e",
            vec!["-e".as_ref(), "".as_ref(), url, out.as_os_str()],
            "the script is empty",
        ),
        (
            "empty script file",
            vec![
                "run".as_ref(),
                empty_script.as_os_str(),
                url,
                out.as_os_str(),
            ],
            "the script is empty",
        ),
        (
            "dropped statement",
            vec!["-e".as_ref(), "bogus 3".as_ref(), url, out.as_os_str()],
            "the script placed no grains: add a placement",
        ),
        (
            "empty mix layer",
            vec!["-e".as_ref(), "mix \"\"".as_ref(), url, out.as_os_str()],
            "the script placed no grains: 'mix \"\"' added no grains",
        ),
        (
            "bogus script file",
            vec![
                "run".as_ref(),
                bogus_script.as_os_str(),
                url,
                out.as_os_str(),
            ],
            "the script placed no grains: add a placement",
        ),
    ];
    for (tag, args, want) in cases {
        let run = gk(&args);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "{tag}: {err}");
        assert!(err.contains(want), "{tag}: {err}");
        assert!(
            !err.contains("Downloading"),
            "{tag}: SOURCE was resolved before the script refusal: {err}"
        );
        assert!(
            !dir.join("downloads").exists(),
            "{tag}: a downloads folder was created"
        );
        assert!(!out.exists(), "{tag}: nothing was rendered");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_folder_before_dotdot_cannot_launder_an_overwrite() {
    // `missing/../d/song.wav` names the source once `create_dir_all` creates `missing` and
    // resolves the `..`; the old parent-canonicalising guard returned false and overwrote it.
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-dotdot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("d")).expect("temp dir");
    let src = dir.join("d").join("song.wav");
    write_silent_wav(&src, 44100);
    let before = std::fs::read(&src).expect("read source");
    let laundered = dir.join("missing").join("..").join("d").join("song.wav");
    let out = dir.join("out.wav");
    let dump = dir.join("out.tsv");
    // Both the OUT and the --dump-grains path go through the same guard.
    for (out_arg, dump_arg) in [(&laundered, None), (&out, Some(&laundered))] {
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out_arg.as_os_str(),
        ];
        if let Some(d) = dump_arg {
            args.push("--dump-grains".as_ref());
            args.push(d.as_os_str());
        }
        let run = gk(&args);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "refused: {err}");
        assert!(err.contains("refusing to overwrite the source"), "{err}");
        assert_eq!(std::fs::read(&src).expect("source still there"), before);
        assert!(!dir.join("missing").exists(), "no folder was created");
        assert!(
            !dir.join("d").join("song.mp3").exists(),
            "no MP3 was written"
        );
        assert!(!out.exists(), "no output was written");
        assert!(!dump.exists(), "no grain log was written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_hard_link_to_the_source_is_refused_like_a_symlink() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-overwrite-hardlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("song.wav");
    write_silent_wav(&src, 44100);
    let link = dir.join("link.wav");
    std::fs::hard_link(&src, &link).expect("hard link to source");
    let out = dir.join("out.wav");
    let before = std::fs::read(&src).expect("read source");
    // OUT naming the hard link, and --dump-grains naming it: both are the source file.
    for (out_arg, dump_arg) in [(&link, None), (&out, Some(&link))] {
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "-e".as_ref(),
            "grid 2".as_ref(),
            src.as_os_str(),
            out_arg.as_os_str(),
        ];
        if let Some(d) = dump_arg {
            args.push("--dump-grains".as_ref());
            args.push(d.as_os_str());
        }
        let run = gk(&args);
        let err = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(2), "refused: {err}");
        assert!(err.contains("refusing to overwrite the source"), "{err}");
        assert_eq!(std::fs::read(&src).expect("source still there"), before);
        assert_eq!(std::fs::read(&link).expect("link still there"), before);
        assert!(!out.exists(), "no output was written");
        assert!(!dir.join("out.mp3").exists(), "no MP3 was written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
