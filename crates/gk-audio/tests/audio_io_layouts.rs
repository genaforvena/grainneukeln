//! Oracle layouts check (tests/reference/audio_io_layouts_golden.tsv). Decodes each fixture with
//! `read_wav` and dumps its samples as float32 little-endian to $GK_LAYOUT_DUMP_DIR/<file>.f32.
//! The hash and count comparison is done by tests/reference/compare_audio_io_layouts.py, which
//! reads the dump, so this crate takes no new hashing dependency. Skips when the env var is unset.

use gk_audio::read_wav;
use std::path::PathBuf;

#[test]
fn dump_layout_fixtures() {
    let Ok(dump_dir) = std::env::var("GK_LAYOUT_DUMP_DIR") else {
        eprintln!("GK_LAYOUT_DUMP_DIR unset; skipping layouts dump");
        return;
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference");
    let tsv = std::fs::read_to_string(root.join("audio_io_layouts_golden.tsv"))
        .expect("layouts golden is committed");
    for line in tsv.lines().skip(1) {
        let name = line.split('\t').next().expect("file column");
        let audio = read_wav(root.join(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let mut bytes = Vec::with_capacity(audio.samples.len() * 4);
        for s in &audio.samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let out = PathBuf::from(&dump_dir).join(format!("{name}.f32"));
        std::fs::write(&out, &bytes).expect("write dump");
    }
}
