//! Oracle decode check (tests/reference/decode_golden.json, section "Decode mp3, ogg, flac, m4a,
//! aac, webm" in TOLERANCES.md). Decodes the committed F1 encodings plus the ALAC, trimmed Ogg Opus,
//! float64 WAV and WAVEFORMATEX PCM32 WAV layouts, and dumps each as int16 little-endian
//! (round(x * 32768), clipped) to $GK_DECODE_DUMP_DIR/<file>.i16.
//! The comparison is done by tests/reference/rust-oracle (`oracle-compare-decode`). Skips when the env var is unset.

use gk_audio::{read_aac, read_flac, read_m4a, read_mp3, read_ogg, read_wav, read_webm, Audio};
use std::path::PathBuf;

fn dump(audio: &Audio, path: PathBuf) {
    let mut bytes = Vec::with_capacity(audio.samples.len() * 2);
    for s in &audio.samples {
        let v = (s * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, &bytes).expect("write dump");
}

#[test]
fn dump_decode_fixtures() {
    let Ok(dump_dir) = std::env::var("GK_DECODE_DUMP_DIR") else {
        eprintln!("GK_DECODE_DUMP_DIR unset; skipping decode dump");
        return;
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode");
    let out = PathBuf::from(&dump_dir);
    let mp3 = read_mp3(root.join("F1.mp3")).expect("F1.mp3 decodes");
    dump(&mp3, out.join("F1.mp3.i16"));
    let ogg = read_ogg(root.join("F1.ogg")).expect("F1.ogg decodes");
    dump(&ogg, out.join("F1.ogg.i16"));
    let flac = read_flac(root.join("F1.flac")).expect("F1.flac decodes");
    dump(&flac, out.join("F1.flac.i16"));
    let m4a = read_m4a(root.join("F1.m4a")).expect("F1.m4a decodes");
    dump(&m4a, out.join("F1.m4a.i16"));
    let webm = read_webm(root.join("F1.webm")).expect("F1.webm decodes");
    dump(&webm, out.join("F1.webm.i16"));
    let aac = read_aac(root.join("F1.aac")).expect("F1.aac decodes");
    dump(&aac, out.join("F1.aac.i16"));
    let alac = read_m4a(root.join("alac.m4a")).expect("alac.m4a decodes");
    dump(&alac, out.join("alac.m4a.i16"));
    let opus_trim = read_ogg(root.join("opus_trim.ogg")).expect("opus_trim.ogg decodes");
    dump(&opus_trim, out.join("opus_trim.ogg.i16"));
    let f64 = read_wav(root.join("pcm_f64le.wav")).expect("pcm_f64le.wav decodes");
    dump(&f64, out.join("pcm_f64le.wav.i16"));
    let pcm32 = read_wav(root.join("pcm32_fmtex18.wav")).expect("pcm32_fmtex18.wav decodes");
    dump(&pcm32, out.join("pcm32_fmtex18.wav.i16"));
}
