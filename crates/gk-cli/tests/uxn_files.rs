//! Every Uxn tick leaves its own WAV (Python names carry the params, so no tick overwrites another).

use std::process::Command;

#[test]
fn four_uxn_ticks_leave_four_files() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/seam2_click_120bpm_22050.wav"
    );
    let dir = std::env::temp_dir().join(format!("gk-uxn-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(env!("CARGO_BIN_EXE_grainneukeln-cli"))
        .args(["--uxn-ctrl", "--uxn-ticks", "4", "--uxn-stride", "3"])
        .args(["--uxn-start", "2", source])
        .arg(&dir)
        .status()
        .expect("run the CLI");
    assert!(status.success());
    assert_eq!(std::fs::read_dir(&dir).expect("output dir").count(), 4);
    std::fs::remove_dir_all(&dir).expect("clean up");
}
