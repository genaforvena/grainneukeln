//! Audio I/O for the grainneukeln Rust port (seam 1).
//!
//! Decoding returns interleaved `f32` samples in [-1.0, 1.0], the same scaling that
//! `soundfile.read(dtype="float32")` uses: integer PCM is divided by 2^(bits-1).
//! Only WAV is handled here; other containers come later in this seam.

use std::io::{Read, Seek, Write};
use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Decoded audio: interleaved f32 samples plus the stream layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Audio {
    /// Number of frames (samples per channel).
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }
}

#[derive(Debug)]
pub enum AudioError {
    Io(std::io::Error),
    Wav(hound::Error),
    Decode(String),
    Unsupported(String),
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioError::Io(e) => write!(f, "io error: {e}"),
            AudioError::Wav(e) => write!(f, "wav error: {e}"),
            AudioError::Decode(s) => write!(f, "decode error: {s}"),
            AudioError::Unsupported(s) => write!(f, "unsupported audio: {s}"),
        }
    }
}

impl std::error::Error for AudioError {}

impl From<hound::Error> for AudioError {
    fn from(e: hound::Error) -> Self {
        AudioError::Wav(e)
    }
}

impl From<std::io::Error> for AudioError {
    fn from(e: std::io::Error) -> Self {
        AudioError::Io(e)
    }
}

/// Decode a WAV stream into f32 samples.
pub fn decode_wav<R: Read + Seek>(reader: R) -> Result<Audio, AudioError> {
    let mut wav = WavReader::new(reader)?;
    let spec = wav.spec();
    let samples = match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => wav.samples::<f32>().collect::<Result<Vec<f32>, _>>()?,
        (SampleFormat::Int, 8..=32) => {
            let scale = 2f32.powi(spec.bits_per_sample as i32 - 1);
            // Read as i32 so 8/16/24/32-bit PCM share one path; the division is exact
            // for every width up to 24 bits and matches soundfile's float32 scaling.
            wav.samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<f32>, _>>()?
        }
        (fmt, bits) => return Err(AudioError::Unsupported(format!("{fmt:?} {bits}-bit WAV"))),
    };
    Ok(Audio {
        samples,
        channels: spec.channels,
        sample_rate: spec.sample_rate,
    })
}

/// Decode a WAV file from disk.
pub fn read_wav(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let file = std::fs::File::open(path)?;
    decode_wav(std::io::BufReader::new(file))
}

/// Decode a compressed stream (mp3 for now) with symphonia, a pure-Rust decoder.
/// `extension` is a format hint such as "mp3". Output is interleaved f32 in [-1, 1]
/// for the first decodable track; decode errors other than end-of-stream are returned.
pub fn decode_symphonia(
    source: Box<dyn MediaSource>,
    extension: Option<&str>,
) -> Result<Audio, AudioError> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = extension {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                // Trim encoder delay and padding (LAME/Xing for mp3), as ffmpeg and pydub do.
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(e.to_string()))?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| AudioError::Unsupported("no decodable track".into()))?
        .clone();
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .ok_or_else(|| AudioError::Unsupported("unknown channel layout".into()))?;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| AudioError::Unsupported("unknown sample rate".into()))?;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(AudioError::Decode(e.to_string())),
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = decoder
            .decode(&packet)
            .map_err(|e| AudioError::Decode(e.to_string()))?;
        let spec = *decoded.spec();
        let sb =
            buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        sb.copy_interleaved_ref(decoded);
        samples.extend_from_slice(sb.samples());
    }
    Ok(Audio {
        samples,
        channels,
        sample_rate,
    })
}

/// Decode an mp3 file from disk.
pub fn read_mp3(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let file = std::fs::File::open(path)?;
    decode_symphonia(Box::new(file), Some("mp3"))
}

/// Decode an ogg (Vorbis) file from disk.
pub fn read_ogg(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let file = std::fs::File::open(path)?;
    decode_symphonia(Box::new(file), Some("ogg"))
}

/// Decode a flac file from disk.
pub fn read_flac(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let file = std::fs::File::open(path)?;
    decode_symphonia(Box::new(file), Some("flac"))
}

/// Encode audio as 16-bit PCM WAV. Samples are clamped to [-1, 1] before scaling.
pub fn encode_wav_i16<W: Write + Seek>(writer: W, audio: &Audio) -> Result<(), AudioError> {
    let spec = WavSpec {
        channels: audio.channels,
        sample_rate: audio.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut w = WavWriter::new(writer, spec)?;
    for &s in &audio.samples {
        // Inverse of soundfile's PCM_16 read (value / 32768): floor, then clip to i16.
        // An int16 -> f32 -> int16 round trip is exact; +1.0 clips to i16::MAX.
        let v = (s.clamp(-1.0, 1.0) * 32768.0)
            .floor()
            .clamp(-32768.0, 32767.0) as i16;
        w.write_sample(v)?;
    }
    w.finalize()?;
    Ok(())
}

/// Encode audio as 32-bit float WAV, lossless for the f32 samples.
pub fn encode_wav_f32<W: Write + Seek>(writer: W, audio: &Audio) -> Result<(), AudioError> {
    let spec = WavSpec {
        channels: audio.channels,
        sample_rate: audio.sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut w = WavWriter::new(writer, spec)?;
    for &s in &audio.samples {
        w.write_sample(s)?;
    }
    w.finalize()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample_audio() -> Audio {
        Audio {
            samples: vec![0.0, 0.5, -0.5, 1.0, -1.0, 0.25],
            channels: 2,
            sample_rate: 44100,
        }
    }

    #[test]
    fn three_channel_odd_rate_float_round_trip_keeps_layout() {
        // No oracle golden yet for >2 channels or odd rates; this only pins that the
        // decoder keeps channel count, rate and interleaving. Parity row stays `todo`.
        let a = Audio {
            samples: vec![0.1, -0.2, 0.3, 0.4, -0.5, 0.6],
            channels: 3,
            sample_rate: 22050,
        };
        let mut buf = Cursor::new(Vec::new());
        encode_wav_f32(&mut buf, &a).unwrap();
        buf.set_position(0);
        let b = decode_wav(buf).unwrap();
        assert_eq!(a, b);
        assert_eq!(b.frames(), 2);
    }

    #[test]
    fn f32_round_trip_is_exact() {
        let a = sample_audio();
        let mut buf = Cursor::new(Vec::new());
        encode_wav_f32(&mut buf, &a).unwrap();
        buf.set_position(0);
        let b = decode_wav(buf).unwrap();
        assert_eq!(a, b);
        assert_eq!(b.frames(), 3);
    }

    #[test]
    fn i16_round_trip_within_one_lsb() {
        let a = sample_audio();
        let mut buf = Cursor::new(Vec::new());
        encode_wav_i16(&mut buf, &a).unwrap();
        buf.set_position(0);
        let b = decode_wav(buf).unwrap();
        assert_eq!(b.channels, 2);
        assert_eq!(b.sample_rate, 44100);
        for (x, y) in a.samples.iter().zip(&b.samples) {
            assert!((x - y).abs() <= 1.0 / 32768.0 + 1e-6, "{x} vs {y}");
        }
    }

    #[test]
    fn int16_scaling_matches_soundfile_float32() {
        // soundfile reads PCM_16 as value / 32768. Build a raw int16 WAV and check.
        let spec = WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = WavWriter::new(&mut buf, spec).unwrap();
            for v in [i16::MIN, -16384, 0, 16384, i16::MAX] {
                w.write_sample(v).unwrap();
            }
            w.finalize().unwrap();
        }
        buf.set_position(0);
        let a = decode_wav(buf).unwrap();
        assert_eq!(a.samples, vec![-1.0, -0.5, 0.0, 0.5, 32767.0 / 32768.0]);
    }

    #[test]
    fn pcm_u8_is_unsigned_and_scales_like_soundfile() {
        // Hand-built RIFF/WAVE with unsigned 8-bit PCM: bytes 0, 128, 255 mean -1.0, 0.0, +127/128.
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + 3).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&3u32.to_le_bytes());
        wav.extend_from_slice(&[0u8, 128, 255]);
        let a = decode_wav(Cursor::new(wav)).unwrap();
        assert_eq!(a.samples, vec![-1.0, 0.0, 127.0 / 128.0]);
    }

    #[test]
    fn mp3_garbage_is_a_decode_error_not_a_panic() {
        let junk = Cursor::new(vec![0u8; 256]);
        let r = decode_symphonia(Box::new(junk), Some("mp3"));
        assert!(matches!(
            r,
            Err(AudioError::Decode(_)) | Err(AudioError::Unsupported(_))
        ));
    }

    #[test]
    fn ogg_and_flac_garbage_are_decode_errors_not_panics() {
        for ext in ["ogg", "flac"] {
            let junk = Cursor::new(vec![0u8; 256]);
            let r = decode_symphonia(Box::new(junk), Some(ext));
            assert!(
                matches!(
                    r,
                    Err(AudioError::Decode(_)) | Err(AudioError::Unsupported(_))
                ),
                "{ext} garbage should be an error"
            );
        }
    }

    #[test]
    fn clamps_out_of_range_on_encode() {
        let a = Audio {
            samples: vec![2.0, -3.0],
            channels: 1,
            sample_rate: 22050,
        };
        let mut buf = Cursor::new(Vec::new());
        encode_wav_i16(&mut buf, &a).unwrap();
        buf.set_position(0);
        let b = decode_wav(buf).unwrap();
        assert_eq!(b.samples, vec![32767.0 / 32768.0, -1.0]); // -1.0 is i16::MIN, as in soundfile
    }
}
