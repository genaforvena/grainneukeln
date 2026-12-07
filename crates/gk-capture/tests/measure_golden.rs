//! Oracle check: `measure_wav` and `describe` against `tests/reference/capture_measure_golden.json`.
//!
//! Each case rebuilds the WAV bytes from the golden's recipe (16-bit PCM; loud = square wave of 12000 and
//! -12000 in runs of 50 frames, silent = zeros; "streamed" = 0xFFFFFFFF placeholder sizes), then compares
//! every measured field exactly and the describe line exactly. The expected values are copied from the golden
//! by `make_capture_measure_reference.py`; regenerate it there, never to match a Rust result.

use gk_capture::{describe, measure_wav, Holder};

struct Case {
    name: &'static str,
    rate: u32,
    channels: u16,
    frames: u32,
    loud: bool,
    streamed: bool,
    holders: Vec<Holder>,
    duration_s: f64,
    rms: u64,
    peak: u64,
    silent: bool,
    too_short: bool,
    describe: &'static str,
}

fn holder(device: &str, pid: u32, command: &str) -> Holder {
    Holder {
        device: device.into(),
        pid,
        command: command.into(),
    }
}

fn wav(rate: u32, channels: u16, frames: u32, loud: bool, streamed: bool) -> Vec<u8> {
    let mut data = Vec::new();
    for i in 0..frames {
        for _ in 0..channels {
            let v: i16 = if !loud {
                0
            } else if (i / 50) % 2 == 0 {
                12000
            } else {
                -12000
            };
            data.extend_from_slice(&v.to_le_bytes());
        }
    }
    let (riff, dsize) = if streamed {
        (0xFFFF_FFFFu32, 0xFFFF_FFFFu32)
    } else {
        (36 + data.len() as u32, data.len() as u32)
    };
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&riff.to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    b.extend_from_slice(&(channels * 2).to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&dsize.to_le_bytes());
    b.extend_from_slice(&data);
    b
}

#[test]
fn measure_and_describe_match_the_golden_for_every_case() {
    let cases = vec![
        Case {
            name: "loud_mono_44100_1s",
            rate: 44100,
            channels: 1,
            frames: 44100,
            loud: true,
            streamed: false,
            holders: vec![],
            duration_s: 1.0,
            rms: 12000,
            peak: 12000,
            silent: false,
            too_short: false,
            describe: "✓ 1.0s · 44100Hz · 1ch · rms 12000 · peak 12000",
        },
        Case {
            name: "silent_mono_44100_1s",
            rate: 44100,
            channels: 1,
            frames: 44100,
            loud: false,
            streamed: false,
            holders: vec![],
            duration_s: 1.0,
            rms: 0,
            peak: 0,
            silent: true,
            too_short: false,
            describe: "SILENT capture — 1.0s · 44100Hz · 1ch · rms 0 · peak 0 (below rms 8: nothing was on the input)",
        },
        Case {
            name: "silent_with_a_holder_mono_44100_1s",
            rate: 44100,
            channels: 1,
            frames: 44100,
            loud: false,
            streamed: false,
            holders: vec![
                holder("pcm0D0c", 4242, "arecord -D hw:0,0 -f S16_LE /tmp/x.wav"),
                holder("pcm0D0c", 9, "/usr/bin/grainneukeln-cli --record 3"),
            ],
            duration_s: 1.0,
            rms: 0,
            peak: 0,
            silent: true,
            too_short: false,
            describe: "SILENT capture — 1.0s · 44100Hz · 1ch · rms 0 · peak 0 (below rms 8: nothing was on the input) · pcm0D0c is held by pid 4242: arecord -D hw:0,0 -f S16_LE /tmp/x.wav",
        },
        Case {
            name: "short_loud_stereo_16000_0.4s",
            rate: 16000,
            channels: 2,
            frames: 6400,
            loud: true,
            streamed: false,
            holders: vec![],
            duration_s: 0.4,
            rms: 12000,
            peak: 12000,
            silent: false,
            too_short: true,
            describe: "TOO SHORT — 0.4s · 16000Hz · 2ch · rms 12000 · peak 12000 (under 0.5s: no pulse to latch)",
        },
        Case {
            name: "empty_data_mono_44100",
            rate: 44100,
            channels: 1,
            frames: 0,
            loud: true,
            streamed: false,
            holders: vec![],
            duration_s: 0.0,
            rms: 0,
            peak: 0,
            silent: true,
            too_short: true,
            describe: "TOO SHORT — 0.0s · 44100Hz · 1ch · rms 0 · peak 0 (under 0.5s: no pulse to latch)",
        },
        Case {
            name: "streamed_header_loud_mono_44100_1s",
            rate: 44100,
            channels: 1,
            frames: 44100,
            loud: true,
            streamed: true,
            holders: vec![],
            duration_s: 1.0,
            rms: 12000,
            peak: 12000,
            silent: false,
            too_short: false,
            describe: "✓ 1.0s · 44100Hz · 1ch · rms 12000 · peak 12000",
        },
    ];
    for c in cases {
        let bytes = wav(c.rate, c.channels, c.frames, c.loud, c.streamed);
        let m = measure_wav(&bytes).unwrap_or_else(|e| panic!("{}: {}", c.name, e.0));
        assert_eq!(m.duration_s, c.duration_s, "{} duration_s", c.name);
        assert_eq!(m.rate, c.rate, "{} rate", c.name);
        assert_eq!(m.channels, c.channels, "{} channels", c.name);
        assert_eq!(m.frames, c.frames as u64, "{} frames", c.name);
        assert_eq!(m.rms, c.rms, "{} rms", c.name);
        assert_eq!(m.peak, c.peak, "{} peak", c.name);
        assert_eq!(m.silent, c.silent, "{} silent", c.name);
        assert_eq!(m.too_short, c.too_short, "{} too_short", c.name);
        assert_eq!(describe(&m, &c.holders), c.describe, "{} describe", c.name);
    }
}
