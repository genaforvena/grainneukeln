//! Oracle check (owned by oracle): `onset_detect_times_s` on F1 against the librosa 0.11 golden
//! `tests/reference/onset_detect_f1_golden.json` (made by `tests/reference/make_onset_detect_reference.py`).
//! Tolerance (fixed before comparison, see the golden's "tolerance" field): onset sample indices exact.
//! Run: cargo test -p gk-onset --test onset_detect_f1_oracle

const GOLDEN_SR: u32 = 22050;
const GOLDEN_ONSET_SAMPLES: [usize; 7] = [9216, 17920, 26624, 35328, 44544, 53248, 61952];

#[test]
fn onset_detect_f1_matches_librosa_golden() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/reference/m1/m1_F1_canonical.wav"
    );
    let audio = gk_audio::read_wav(path).expect("F1 wav");
    assert_eq!(
        audio.sample_rate, GOLDEN_SR,
        "F1 must be 22050 Hz for this golden"
    );
    let mono = gk_onset::mono(&audio.samples, audio.channels);
    let times = gk_onset::detect::onset_detect_times_s(&mono, audio.sample_rate);
    let ours: Vec<usize> = times
        .iter()
        .map(|t| (t * GOLDEN_SR as f64).round() as usize)
        .collect();
    assert_eq!(
        ours,
        GOLDEN_ONSET_SAMPLES.to_vec(),
        "onset sample indices differ from librosa golden"
    );
}
