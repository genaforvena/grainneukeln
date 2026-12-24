//! Native recording on macOS (CoreAudio) and Windows (WASAPI) through cpal, owner order #705 (2026-12-08).
//! Linux does not build this module: it keeps the platform-recorder ladder (`pick_backend`), because cpal
//! there links libasound. The take writes the default input device's own sample rate and channel count as
//! 16-bit PCM WAV (`I16`, or `F32` converted), and stops after `seconds` or when `stop` is set.

use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;

/// Records the default input device to `path` for `seconds`, or until `stop` is set. Returns the frames written.
pub fn record_wav(path: &Path, seconds: f64, stop: &AtomicBool) -> Result<u64, String> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| "no input device found (native capture)".to_string())?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("input config: {e}"))?;
    let format = config.sample_format();
    let spec = hound::WavSpec {
        channels: config.channels(),
        sample_rate: config.sample_rate(),
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let writer = hound::WavWriter::create(path, spec).map_err(|e| format!("create wav: {e}"))?;
    let writer = Arc::new(Mutex::new(Some(writer)));
    let err_fn = |e: cpal::Error| {
        let _ = writeln!(std::io::stderr().lock(), "capture stream: {e}");
    };
    let stream_config: cpal::StreamConfig = config.into();
    let w = writer.clone();
    let stream = match format {
        SampleFormat::I16 => device.build_input_stream(
            stream_config,
            move |data: &[i16], _: &_| push(&w, data.iter().copied()),
            err_fn,
            None,
        ),
        SampleFormat::F32 => device.build_input_stream(
            stream_config,
            move |data: &[f32], _: &_| push(&w, data.iter().map(|&s| to_i16(s))),
            err_fn,
            None,
        ),
        other => return Err(format!("unsupported native input sample format {other}")),
    }
    .map_err(|e| format!("build input stream: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("start input stream: {e}"))?;
    let started = std::time::Instant::now();
    let limit = Duration::from_secs_f64(seconds.max(0.0));
    while !stop.load(Ordering::Relaxed) && started.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
    let writer = writer
        .lock()
        .map_err(|_| "capture writer poisoned".to_string())?
        .take()
        .ok_or_else(|| "capture writer already taken".to_string())?;
    let frames = writer.len() as u64 / u64::from(spec.channels.max(1));
    writer
        .finalize()
        .map_err(|e| format!("finalize wav: {e}"))?;
    Ok(frames)
}

fn to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn push(
    w: &Arc<Mutex<Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>>>,
    samples: impl Iterator<Item = i16>,
) {
    if let Ok(mut guard) = w.lock() {
        if let Some(writer) = guard.as_mut() {
            for s in samples {
                let _ = writer.write_sample(s);
            }
        }
    }
}
