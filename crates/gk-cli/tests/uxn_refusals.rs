//! Bad Uxn tick arguments are refused with a note and a nonzero exit, never a silent empty run
//! (novice PROGRAM #1325: `--uxn-ticks -1` used to exit 0 and write nothing).

use std::process::Command;

fn refused(args: &[&str]) -> String {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let dir = std::env::temp_dir().join(format!(
        "gk-uxn-refuse-{}-{}",
        std::process::id(),
        args.join("_").replace('-', "")
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make output dir");
    let out = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("--uxn-ctrl")
        .args(args)
        .arg(source)
        .arg(&dir)
        .output()
        .expect("run the CLI");
    assert!(!out.status.success(), "{args:?} must not exit 0");
    assert_eq!(
        std::fs::read_dir(&dir).expect("output dir").count(),
        0,
        "{args:?} must write nothing"
    );
    std::fs::remove_dir_all(&dir).expect("clean up");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn negative_ticks_are_refused_with_a_note() {
    let err = refused(&["--uxn-ticks", "-1"]);
    assert!(err.contains("--uxn-ticks must be 0 or more"), "{err}");
}

#[test]
fn zero_stride_and_negative_start_are_refused_with_a_note() {
    let err = refused(&["--uxn-stride", "0"]);
    assert!(err.contains("--uxn-stride must be 1 or more"), "{err}");
    let err = refused(&["--uxn-start", "-3"]);
    assert!(err.contains("--uxn-start must be 0 or more"), "{err}");
}
