//! Set source: the cutter the pult and the TUI load (Python `SampleCutter._load_audio` and `_detect_beats`,
//! run by `tui/app.py::_real_loader` and `pult/server.py::Pult._load_worker`).
//!
//! Decode, downmix to mono, librosa `beat_track` (tightness 100, trim on) on the onset envelope, then the
//! rhythm-hallucination floor (`beat_grid_floor`: fewer than 4 beats become an even 500 ms grid, never an error
//! on noise). Then the step, the beat period and the sample length, as the Python constructor sets them.
//!
//! The detector is never made smarter here: noise must keep producing a grid (`docs/rust-port.md`, "The character
//! to preserve").

use crate::audio_ms;
use gk_audio::{read_source, Audio};

/// The state the Python cutter holds after loading: what `Pult.snapshot()` and the grind read.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedCutter {
    /// The file that was decoded (Python `self.audio_file_path`).
    pub audio_file_path: String,
    /// Length of the decoded audio in ms (pydub `len`).
    pub audio_ms: i64,
    /// Beat positions in ms, after the floor.
    pub beats: Vec<i64>,
    /// Python `calculate_step(beats)`.
    pub step: i64,
    /// Python `beat_interval(beats)`: 0 when the beat is unknowable.
    pub beat: i64,
    /// Python `self.sample_length`: the beat when there is one, else the step.
    pub sample_length: i64,
}

/// Decode `path` and build the cutter. The error is the decoder's message, shown as `load failed: …`.
pub fn load_cutter(path: &str) -> Result<LoadedCutter, String> {
    let audio = read_source(path).map_err(|e| e.to_string())?;
    Ok(cutter_from_audio(path, &audio))
}

/// The cutter for already-decoded audio. Split out so the beat chain is testable without a file.
pub fn cutter_from_audio(path: &str, audio: &Audio) -> LoadedCutter {
    let beats = detect_beats(audio);
    let step = gk_grains::calculate_step(&beats);
    let beat = gk_grains::beat_interval(&beats);
    LoadedCutter {
        audio_file_path: path.to_string(),
        audio_ms: audio_ms(audio),
        step,
        beat,
        sample_length: if beat > 0 { beat } else { step },
        beats,
    }
}

/// Python `_detect_beats`: mono float32 in [-1, 1], librosa `beat_track(units="frames")`, frames to ms by
/// truncation (`astype(int)`), then `beat_grid_floor` on the audio length.
pub fn detect_beats(audio: &Audio) -> Vec<i64> {
    let mono = downmix(&audio.samples, audio.channels);
    let sr = audio.sample_rate;
    let env = gk_onset::beat_onset_envelope(&mono, sr);
    let (_bpm, frames) = gk_onset::beat_track(&env, sr, gk_onset::TIGHTNESS, true);
    let positions: Vec<i64> = gk_onset::beat_times_s(&frames, sr)
        .into_iter()
        .map(|t| (t * 1000.0) as i64)
        .collect();
    gk_grid::beat_grid_floor(&positions, audio_ms(audio) as f64, 500, 4)
}

/// Python: a stereo source is averaged to mono (`reshape((-1, 2)).mean(axis=1)`); mono passes through.
/// Other channel counts are averaged the same way, which the Python path never reaches (pydub reads 1 or 2).
fn downmix(samples: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    if ch == 1 {
        return samples.to_vec();
    }
    samples
        .chunks_exact(ch)
        .map(|frame| frame.iter().sum::<f32>() / ch as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle-independent check of the chain on the reference click fixture: 120 BPM, 12 s, 23 beats. The expected
    /// positions are what Python's `_detect_beats` chain gives on the same WAV (librosa 0.11.0, run in `.venv`):
    /// the list in the test below, step 510, beat 510.
    #[test]
    fn click_120_loads_the_python_beats() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/reference/seam2_click_120bpm_22050.wav"
        );
        let c = load_cutter(path).expect("the reference wav loads");
        assert_eq!(c.audio_ms, 12000);
        let python = [
            534, 1044, 1532, 2043, 2530, 3041, 3529, 4040, 4527, 5038, 5526, 6037, 6524, 7035,
            7523, 8034, 8544, 9032, 9543, 10031, 10541, 11029, 11540,
        ];
        assert_eq!(c.beats, python, "the full Python beat list, not a summary");
        assert_eq!(c.step, 510);
        assert_eq!(c.beat, 510);
        assert_eq!(c.sample_length, 510);
    }

    /// Noise gets a grid, never an error: a beatless source is floored to an even 500 ms grid.
    #[test]
    fn beatless_audio_is_floored_to_a_grid_not_refused() {
        let sr = 22050u32;
        // Deterministic pseudo-noise, 4 s, mono.
        let mut x: u32 = 0x1234_5678;
        let samples: Vec<f32> = (0..(4 * sr as usize))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32) * 2.0 - 1.0
            })
            .collect();
        let audio = Audio {
            samples,
            channels: 1,
            sample_rate: sr,
        };
        let c = cutter_from_audio("noise", &audio);
        assert!(
            c.beats.len() >= 4,
            "noise must still produce a grid: {:?}",
            c.beats
        );
        assert!(c.beats.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn stereo_is_averaged_to_mono() {
        assert_eq!(downmix(&[1.0, 0.0, -1.0, 0.5], 2), vec![0.5, -0.25]);
        assert_eq!(downmix(&[0.1, 0.2], 1), vec![0.1, 0.2]);
    }
}
