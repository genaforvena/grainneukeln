//! Audio I/O for the grainneukeln Rust port (seam 1).
//!
//! Decoding returns interleaved `f32` samples in [-1.0, 1.0], the same scaling that
//! `soundfile.read(dtype="float32")` uses: integer PCM is divided by 2^(bits-1).
//! Only WAV is handled here; other containers come later in this seam.

pub mod loudness;
mod qcelp;
mod qdm2;
mod qdmc;

use std::io::{Read, Seek, Write};
use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::TrackType;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;

/// The most interleaved `f32` samples one decoded source may hold: 2^26 samples (256 MiB).
/// A download is bounded by the 512 MiB URL body cap; decoding expands compressed audio to
/// interleaved f32, so this caps the decoded source itself. A source that decodes past it is
/// refused before the sample vector grows past the limit (deliberate divergence from the
/// Python reference, which reads unbounded).
pub const MAX_SOURCE_SAMPLES: usize = 1 << 26;

/// Largest source file on disk accepted before decoding, in bytes: 512 MiB of 64-bit float
/// samples at [`MAX_SOURCE_SAMPLES`], plus 1 MiB of headroom for headers and tags. The
/// whole-file decoders (`fs::read` in `read_wav`'s repair pass, MP3, Ogg, FLAC, M4A, AAC, WebM)
/// would otherwise pull a multi-GiB file into memory before the decoded-sample cap could refuse
/// it. Mirrors the 512 MiB URL body cap in `gk-youtube`.
pub const MAX_SOURCE_BYTES: u64 = (MAX_SOURCE_SAMPLES as u64) * 8 + 1024 * 1024;

/// Highest sample rate gk accepts: 768 kHz, the highest standard PCM audio rate. The beat
/// tracker's 8-second tempogram window is `8 s * sr / hop` frames, so an absurd header rate
/// (a u32 Hz field) made beat tracking take minutes and huge FFT buffers (a 13 MHz WAV hung;
/// rates near u32::MAX would exhaust memory). Rates above this are refused at decode time.
pub const MAX_SAMPLE_RATE: u32 = 768_000;

fn check_sample_rate(rate: u32) -> Result<(), AudioError> {
    if rate > MAX_SAMPLE_RATE {
        return Err(AudioError::Decode(format!(
            "the header declares {rate} Hz, above the {MAX_SAMPLE_RATE} Hz (768 kHz) maximum sample rate gk supports"
        )));
    }
    Ok(())
}

/// The decode error for a source file that is larger than [`MAX_SOURCE_BYTES`] on disk.
fn source_file_limit(bytes: u64) -> AudioError {
    AudioError::Decode(format!(
        "the source file is too large: {bytes} bytes exceeds the {MAX_SOURCE_BYTES}-byte file limit ({} MiB; a source must decode to at most {MAX_SOURCE_SAMPLES} samples)",
        MAX_SOURCE_BYTES / (1024 * 1024)
    ))
}

/// The decode error for a source whose decoded samples would pass [`MAX_SOURCE_SAMPLES`].
pub(crate) fn source_sample_limit(samples: usize, channels: usize) -> AudioError {
    AudioError::Decode(format!(
        "decoded source is too large: {samples} interleaved samples in {channels} channel(s) exceed the {MAX_SOURCE_SAMPLES}-sample limit (2^26 f32 samples, 256 MiB)"
    ))
}

/// Refuse `current + add` interleaved samples before a decoder grows its sample vector past
/// [`MAX_SOURCE_SAMPLES`]. `channels` is only used for the error message.
pub(crate) fn ensure_source_room(
    current: usize,
    add: usize,
    channels: usize,
) -> Result<(), AudioError> {
    ensure_source_samples_under(current, add, channels, MAX_SOURCE_SAMPLES)
}

/// Like [`ensure_source_room`], with an internal limit that can be `MAX_SOURCE_SAMPLES` plus
/// room for samples a documented post-decode trim (WebM pre-skip/DiscardPadding) removes.
pub(crate) fn ensure_source_samples_under(
    current: usize,
    add: usize,
    channels: usize,
    limit: usize,
) -> Result<(), AudioError> {
    let total = current.saturating_add(add);
    if total > limit {
        return Err(source_sample_limit(total, channels));
    }
    Ok(())
}

/// Initial capacity for a decoder's sample vector: the estimate clipped so a huge header or
/// payload cannot make the allocation jump past the cap before samples are decoded.
fn initial_sample_capacity(estimate: usize) -> usize {
    estimate.min(MAX_SOURCE_SAMPLES).min(1 << 20)
}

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

impl AudioError {
    /// A short sentence for a person; the caller adds the path. Io errors say what went wrong
    /// (no such file, permission denied) instead of the Rust debug form.
    pub fn plain(&self) -> String {
        match self {
            AudioError::Io(e) => plain_io(e),
            AudioError::Decode(s) => s.clone(),
            AudioError::Wav(_) => {
                "not a readable WAV (its content is not WAV audio, or it is truncated or damaged; the header or audio data is incomplete)"
                    .to_string()
            }
            other => other.to_string(),
        }
    }
}

/// `no such file`, `permission denied`, or the OS message for any other io error
/// without its raw `(os error N)` suffix.
pub fn plain_io(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "no such file".to_string(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_string(),
        _ => {
            let text = e.to_string();
            match text.find(" (os error") {
                Some(i) => text[..i].to_string(),
                None => text,
            }
        }
    }
}

#[cfg(test)]
mod plain_io_tests {
    use super::plain_io;

    #[test]
    fn other_errors_drop_the_raw_errno() {
        let e = std::io::Error::from_raw_os_error(21);
        let text = plain_io(&e);
        assert!(!text.contains("os error"), "{text}");
        assert!(!text.is_empty());
    }
}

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
    if spec.sample_rate == 0 || spec.channels == 0 {
        // soundfile and ffmpeg refuse such a header; letting 0 Hz reach gk_eval divides by zero
        // and turns the duration into an unbounded grid.
        return Err(AudioError::Decode(
            "not a readable WAV: the header declares 0 Hz or 0 channels".to_string(),
        ));
    }
    check_sample_rate(spec.sample_rate)?;
    let channels = spec.channels as usize;
    let mut samples: Vec<f32> = Vec::new();
    match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => {
            for sample in wav.samples::<f32>() {
                let sample = sample?;
                ensure_source_room(samples.len(), 1, channels)?;
                samples.push(sample);
            }
        }
        (SampleFormat::Int, 8..=32) => {
            let scale = 2f32.powi(spec.bits_per_sample as i32 - 1);
            // Read as i32 so 8/16/24/32-bit PCM share one path; the division is exact
            // for every width up to 24 bits and matches soundfile's float32 scaling.
            for sample in wav.samples::<i32>() {
                let sample = sample?;
                ensure_source_room(samples.len(), 1, channels)?;
                samples.push(sample as f32 / scale);
            }
        }
        (fmt, bits) => return Err(AudioError::Unsupported(format!("{fmt:?} {bits}-bit WAV"))),
    };
    Ok(Audio {
        samples,
        channels: spec.channels,
        sample_rate: spec.sample_rate,
    })
}

/// True when hound's streaming WAV decode would not match ffmpeg's for the first
/// `fmt ` chunk: WAVE_FORMATEXTENSIBLE valid bits (ffmpeg 6.1.1 selects the codec
/// from them), non-byte or 64-bit PCM/float widths, a block alignment that
/// disagrees with the codec's sample width (including Audition "24.0 float": PCM
/// bits 24 in a 4-byte frame, which ffmpeg decodes as scaled float32), or a short
/// WAVEFORMAT `fmt ` whose missing bits ffmpeg defaults to 8.
fn wav_fmt_needs_rebuild(fmt: &[u8]) -> bool {
    if fmt.len() < 14 {
        return false;
    }
    if fmt.len() < 16 {
        return true;
    }
    let rd16 = |o: usize| u16::from_le_bytes([fmt[o], fmt[o + 1]]) as usize;
    let format_tag = rd16(0);
    let channels = rd16(2);
    let block_align = rd16(12);
    let bits = rd16(14);
    let (tag, effective) = if format_tag == 0xFFFE {
        // ffmpeg parses WAVEFORMATEXTENSIBLE only when cbSize covers its 22 extra bytes.
        if fmt.len() < 40 || rd16(16) < 22 {
            return true;
        }
        let subformat = rd16(24);
        let valid = rd16(18);
        (subformat, if valid != 0 { valid } else { bits })
    } else {
        (format_tag, bits)
    };
    if !matches!(tag, 1 | 3) || channels == 0 {
        return false;
    }
    let width = effective.div_ceil(8);
    effective != bits || effective == 0 || effective > 32 || block_align != channels * width
}

/// What [`wav_read_plan`] found in a WAV stream's chunk headers.
enum WavReadPlan {
    /// Let hound decode it directly.
    Hound,
    /// Walk the chunks with [`rebuild_wav`] (the first `fmt ` rules, or ffmpeg's chunk
    /// selection: first `fmt `, last nonzero `data` with a zero-size `data` taking the
    /// rest of the file, and a `data` chunk before `fmt `).
    Rebuild,
    /// The RIFF/WAVE walk never found a `fmt ` chunk, as when an odd-sized chunk omits
    /// its RIFF pad byte and shifts every later chunk header: ffmpeg rejects it (no
    /// `fmt ` tag found) instead of letting hound's more forgiving reader decode it.
    /// Carries the first non-`data` chunk whose declared size overruns the file, if any.
    MissingFmt(Option<String>),
    /// The walk found `fmt ` but no nonzero `data` chunk, as when an unpadded odd-sized
    /// chunk between them shifts the `data` header: ffmpeg rejects it (no `data` tag
    /// found) and Python's `wave` fails, so do not let hound's forgiving reader decode it.
    /// Carries the first non-`data` chunk whose declared size overruns the file, if any.
    MissingData(Option<String>),
}

/// Scan a WAV stream's chunk headers and pick the decode path. Seeks; any unreadable
/// structure goes to [`WavReadPlan::Hound`] so the normal path reports it. A complete
/// walk that misses `fmt ` or nonzero `data` is rejected like ffmpeg.
fn wav_read_plan<R: Read + Seek>(reader: &mut R) -> WavReadPlan {
    use std::io::SeekFrom;
    let len = match reader.seek(SeekFrom::End(0)) {
        Ok(n) => n,
        Err(_) => return WavReadPlan::Hound,
    };
    if len < 12 {
        return WavReadPlan::Hound;
    }
    let mut head = [0u8; 12];
    if reader.seek(SeekFrom::Start(0)).is_err() || reader.read_exact(&mut head).is_err() {
        return WavReadPlan::Hound;
    }
    let rf64 = &head[0..4] == b"RF64";
    if (!rf64 && &head[0..4] != b"RIFF") || &head[8..12] != b"WAVE" {
        return WavReadPlan::Hound;
    }
    let mut saw_fmt = false;
    let mut saw_data = false;
    let mut overrun: Option<String> = None;
    let mut at = 12u64;
    while at.saturating_add(8) <= len {
        if reader.seek(SeekFrom::Start(at)).is_err() {
            return WavReadPlan::Hound;
        }
        let mut ch = [0u8; 8];
        if reader.read_exact(&mut ch).is_err() {
            return WavReadPlan::Hound;
        }
        let raw = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
        let body = at + 8;
        if &ch[0..4] == b"fmt " {
            if saw_fmt {
                return WavReadPlan::Rebuild;
            }
            saw_fmt = true;
            let take = u64::from(raw).min(len.saturating_sub(body)).min(64) as usize;
            let mut fmt = vec![0u8; take];
            if take > 0 && reader.read_exact(&mut fmt).is_err() {
                return WavReadPlan::Hound;
            }
            if wav_fmt_needs_rebuild(&fmt) {
                return WavReadPlan::Rebuild;
            }
        } else if &ch[0..4] == b"data" {
            if saw_data || !saw_fmt || raw == 0 || raw == u32::MAX {
                return WavReadPlan::Rebuild;
            }
            saw_data = true;
        }
        let next = body
            .saturating_add(u64::from(raw))
            .saturating_add(u64::from(raw & 1));
        if body.saturating_add(u64::from(raw)) > len && &ch[0..4] != b"data" && overrun.is_none() {
            overrun = Some(format!(
                "chunk '{}' at byte {at} declares {raw} bytes but the file is only {len} bytes",
                String::from_utf8_lossy(&ch[0..4])
            ));
        }
        if next >= len {
            break;
        }
        at = next;
    }
    match (saw_fmt, saw_data) {
        (true, true) => WavReadPlan::Hound,
        (true, false) => WavReadPlan::MissingData(overrun),
        (false, _) => WavReadPlan::MissingFmt(overrun),
    }
}

/// The error for a WAV whose chunk walk found no `fmt ` or nonzero `data` chunk, naming an
/// overrunning chunk when the walk stopped at one.
fn incomplete_wav_error(detail: Option<String>) -> AudioError {
    let base = "not a readable WAV (its content is not WAV audio, or it is truncated or damaged; the header or audio data is incomplete)";
    match detail {
        Some(d) => AudioError::Decode(format!("{base}; {d}")),
        None => AudioError::Decode(base.to_string()),
    }
}

/// Decode WAV bytes whose leading ID3v2 tag (if any) has been stripped, using the same
/// chunk-header plan as [`read_wav`]: reject a complete walk that misses `fmt ` or nonzero
/// `data` like ffmpeg, rebuild disagreeing `fmt ` or existing odd chunks, else hound.
fn decode_wav_body(data: &[u8]) -> Result<Audio, AudioError> {
    match wav_read_plan(&mut std::io::Cursor::new(data)) {
        WavReadPlan::Rebuild => {
            if let Some(fixed) = rebuild_wav(data)? {
                if let Ok(audio) = decode_wav(std::io::Cursor::new(fixed)) {
                    return Ok(audio);
                }
            }
        }
        WavReadPlan::MissingFmt(detail) | WavReadPlan::MissingData(detail) => {
            return Err(incomplete_wav_error(detail));
        }
        WavReadPlan::Hound => {}
    }
    match decode_wav(std::io::Cursor::new(data)) {
        Err(e @ (AudioError::Wav(_) | AudioError::Unsupported(_))) => match rebuild_wav(data)? {
            Some(fixed) => decode_wav(std::io::Cursor::new(fixed)),
            None => Err(e),
        },
        other => other,
    }
}

/// Decode a WAV file from disk.
pub fn read_wav(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let path = path.as_ref();
    let mut file = std::fs::File::open(path)?;
    // hound decodes common WAVs without reading the whole file, but its format rules
    // differ from ffmpeg's for WAVE_FORMATEXTENSIBLE valid bits, Audition "24.0 float"
    // and non-byte PCM widths: use the normalizing rebuild when it would disagree.
    match wav_read_plan(&mut file) {
        WavReadPlan::Rebuild => {
            let bytes = std::fs::read(path)?;
            let body = &bytes[skip_id3v2(&bytes)..];
            if let Some(fixed) = rebuild_wav(body)? {
                if let Ok(audio) = decode_wav(std::io::Cursor::new(fixed)) {
                    return Ok(audio);
                }
            }
        }
        WavReadPlan::MissingFmt(detail) | WavReadPlan::MissingData(detail) => {
            return Err(incomplete_wav_error(detail));
        }
        WavReadPlan::Hound => {}
    }
    drop(file);
    let file = std::fs::File::open(path)?;
    match decode_wav(std::io::BufReader::new(file)) {
        // hound rejects a few valid layouts Python's readers accept: an odd-sized chunk before
        // `data` (it does not skip the RIFF pad byte), a cut `data` chunk, a 32-bit PCM
        // WAVEFORMATEX fmt chunk (18/40 bytes) and 64-bit float samples. Walk the chunk list
        // ourselves and decode a normalized copy; the file is read again only in this case.
        Err(e @ (AudioError::Wav(_) | AudioError::Unsupported(_))) => {
            let bytes = std::fs::read(path)?;
            // Some taggers prepend an ID3v2 tag to a WAV; ffmpeg skips it (the WAV demuxer reads
            // ID3 like its other demuxers), so strip the tag before the chunk walk.
            let tag = skip_id3v2(&bytes);
            if tag > 0 {
                return decode_wav_body(&bytes[tag..]);
            }
            match rebuild_wav(&bytes)? {
                Some(fixed) => match decode_wav(std::io::Cursor::new(fixed)) {
                    Ok(audio) => Ok(audio),
                    Err(second) => Err(second),
                },
                None => Err(e),
            }
        }
        other => other,
    }
}

/// ITU-T G.711 μ-law byte to 16-bit linear PCM, the table ffmpeg decodes `pcm_mulaw` to
/// (checked against ffmpeg for all 256 codes).
fn mulaw_to_i16(u: u8) -> i16 {
    let u = !u;
    let t = ((((u & 0x0f) as i32) << 3) + 0x84) << ((u & 0x70) >> 4);
    if u & 0x80 != 0 {
        (0x84 - t) as i16
    } else {
        (t - 0x84) as i16
    }
}

/// ITU-T G.711 A-law byte to 16-bit linear PCM (checked against ffmpeg for all 256 codes).
fn alaw_to_i16(a: u8) -> i16 {
    let a = a ^ 0x55;
    let t = ((a & 0x0f) as i32) << 4;
    let seg = (a & 0x70) >> 4;
    let t = if seg == 0 {
        t + 8
    } else if seg == 1 {
        t + 0x108
    } else {
        (t + 0x108) << (seg - 1)
    };
    if a & 0x80 != 0 {
        t as i16
    } else {
        -(t as i16)
    }
}

/// IMA ADPCM step table and nibble index adjustments (shared by WAV IMA and AIFF `ima4`).
const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

/// Decode AIFF-C `ima4` packets (QuickTime IMA4: 34 bytes per channel and packet, a 2-byte
/// big-endian header with a 9-bit predictor and 7-bit step index, then 32 bytes of low-nibble-
/// first samples = 64 frames) into interleaved f32, following ffmpeg 6.1.1's
/// `adpcm_ima_qt` decoder. Channel packets are concatenated within each packet. Persistent
/// per-channel state is reset from the header unless the step index matches and the header
/// predictor is within 0x7f of the running predictor (ffmpeg's staleness heuristic). A packet
/// whose step index exceeds 88 is dropped without aborting later packets, as ffmpeg's CLI
/// decoder does; no complete decodable packet in non-empty data is an error.
fn aiff_ima4_to_f32(audio: &[u8], channels: usize) -> Result<Vec<f32>, AudioError> {
    const PACKET: usize = 34;
    const FRAMES: usize = 64;
    let block = PACKET * channels;
    let mut out: Vec<f32> = Vec::with_capacity(initial_sample_capacity(
        (audio.len() / block) * FRAMES * channels,
    ));
    let mut pred = vec![0i32; channels];
    let mut idx = vec![0u8; channels];
    let mut packet_out = vec![0i16; FRAMES * channels];
    for packet in audio.chunks_exact(block) {
        let mut ok = true;
        for ch in 0..channels {
            let p = &packet[ch * PACKET..(ch + 1) * PACKET];
            let h = i16::from_be_bytes([p[0], p[1]]) as i32;
            let hdr_idx = (h & 0x7f) as u8;
            let hdr_pred = h & !0x7f;
            if idx[ch] != hdr_idx || (hdr_pred - pred[ch]).abs() > 0x7f {
                idx[ch] = hdr_idx;
                pred[ch] = hdr_pred;
            }
            if idx[ch] > 88 {
                ok = false;
                break;
            }
            for (bi, &byte) in p[2..].iter().enumerate() {
                for (k, nib) in [byte & 0x0f, byte >> 4].into_iter().enumerate() {
                    let nib = nib as usize;
                    let step = IMA_STEP_TABLE[idx[ch] as usize];
                    let mut diff = step >> 3;
                    if nib & 4 != 0 {
                        diff += step;
                    }
                    if nib & 2 != 0 {
                        diff += step >> 1;
                    }
                    if nib & 1 != 0 {
                        diff += step >> 2;
                    }
                    pred[ch] = if nib & 8 != 0 {
                        pred[ch] - diff
                    } else {
                        pred[ch] + diff
                    }
                    .clamp(-32768, 32767);
                    idx[ch] = (i32::from(idx[ch]) + IMA_INDEX_TABLE[nib]).clamp(0, 88) as u8;
                    packet_out[(bi * 2 + k) * channels + ch] = pred[ch] as i16;
                }
            }
        }
        if ok {
            ensure_source_room(out.len(), FRAMES * channels, channels)?;
            out.extend(packet_out.iter().map(|&s| s as f32 / 32768.0));
        }
    }
    if out.is_empty() && !audio.is_empty() {
        return Err(AudioError::Decode(
            "not a readable AIFF file: the IMA4 audio data has no valid packet".to_string(),
        ));
    }
    Ok(out)
}

/// Decode AIFF-C `ADP4` (Westwood Studios IMA ADPCM, 4:1) into interleaved f32, following
/// ffmpeg 6.1.1's `adpcm_ima_ws` decoder as the AIFF demuxer feeds it: one byte per channel
/// per group, the low nibbles forming the first frame and the high nibbles the second, with
/// IMA state (predictor 0, step index 0, shift 3) carried across the whole stream. ffmpeg
/// accepts at most 2 channels; a trailing partial group (one byte for stereo) yields one
/// zero frame, matching its packet-size sample count.
fn aiff_adp4_to_f32(audio: &[u8], channels: usize) -> Result<Vec<f32>, AudioError> {
    if channels > 2 {
        return Err(AudioError::Decode(
            "not a readable AIFF file: ADP4 supports at most 2 channels".to_string(),
        ));
    }
    let groups = audio.len() / channels;
    let extra = (audio.len() % channels) * 2 / channels;
    let mut out = Vec::with_capacity(initial_sample_capacity((groups * 2 + extra) * channels));
    let mut pred = [0i32; 2];
    let mut idx = [0usize; 2];
    let mut expand = |ch: usize, nib: u8| -> i16 {
        let nib = nib as usize;
        let step = IMA_STEP_TABLE[idx[ch]];
        idx[ch] = (idx[ch] as i32 + IMA_INDEX_TABLE[nib]).clamp(0, 88) as usize;
        let delta = (nib & 7) as i32;
        let diff = ((2 * delta + 1) * step) >> 3;
        let p = if nib & 8 != 0 {
            pred[ch] - diff
        } else {
            pred[ch] + diff
        };
        pred[ch] = p.clamp(-32768, 32767);
        pred[ch] as i16
    };
    for g in 0..groups {
        let base = g * channels;
        let start = out.len();
        ensure_source_room(start, 2 * channels, channels)?;
        out.resize(start + 2 * channels, 0.0);
        for ch in 0..channels {
            let byte = audio[base + ch];
            let low = expand(ch, byte & 0x0f);
            let high = expand(ch, byte >> 4);
            out[start + ch] = low as f32 / 32768.0;
            out[start + channels + ch] = high as f32 / 32768.0;
        }
    }
    ensure_source_room(out.len(), extra * channels, channels)?;
    out.resize(out.len() + extra * channels, 0.0);
    Ok(out)
}

/// Decode AIFF-C `CBD2` (Cuberoot-Delta-Exact) and `SDX2` (Squareroot-Delta-Exact)
/// into interleaved f32, following ffmpeg 6.1.1's `dpcm` decoder: one byte per sample
/// alternating channels, an even byte resets that channel's predictor to 0, then the
/// byte's signed delta (cube/64 for CBD2, sign(i)*2*i*i for SDX2) is added with int16
/// clipping. Up to 2 channels; a trailing odd stereo byte is dropped.
fn aiff_dpcm_to_f32(
    audio: &[u8],
    channels: usize,
    compression: &[u8; 4],
) -> Result<Vec<f32>, AudioError> {
    if channels > 2 {
        return Err(AudioError::Decode(format!(
            "not a readable AIFF file: {} supports at most 2 channels",
            String::from_utf8_lossy(compression)
        )));
    }
    let mut delta = [0i16; 256];
    for i in -128i32..128 {
        let v = if compression == b"cbd2" {
            i * i * i / 64
        } else {
            let square = i * i * 2;
            if i < 0 {
                -square
            } else {
                square
            }
        };
        delta[(i + 128) as usize] = v as i16;
    }
    let n = audio.len() / channels * channels;
    if !audio.is_empty() && n == 0 {
        return Err(AudioError::Decode(
            "not a readable AIFF file: the DPCM packet is too small".to_string(),
        ));
    }
    ensure_source_room(0, n, channels)?;
    let mut out = Vec::with_capacity(initial_sample_capacity(n));
    let mut sample = [0i32; 2];
    let mut ch = 0usize;
    for &byte in &audio[..n] {
        if byte & 1 == 0 {
            sample[ch] = 0;
        }
        let s =
            (sample[ch] + delta[(byte as i8 as i32 + 128) as usize] as i32).clamp(-32768, 32767);
        sample[ch] = s;
        out.push(s as f32 / 32768.0);
        if channels == 2 {
            ch ^= 1;
        }
    }
    Ok(out)
}

// MACE tables from ffmpeg 6.1.1 libavcodec/mace.c (MACEtab1/MACEtab3 are small).
const MACE_TAB1: [i16; 8] = [-13, 8, 76, 222, 222, 76, 8, -13];
const MACE_TAB3: [i16; 4] = [-18, 140, 140, -18];
const MACE_TAB2: [[i16; 4]; 128] = [
    [37, 116, 206, 330],
    [39, 121, 216, 346],
    [41, 127, 225, 361],
    [42, 132, 235, 377],
    [44, 137, 245, 392],
    [46, 144, 256, 410],
    [48, 150, 267, 428],
    [51, 157, 280, 449],
    [53, 165, 293, 470],
    [55, 172, 306, 490],
    [58, 179, 319, 511],
    [60, 187, 333, 534],
    [63, 195, 348, 557],
    [66, 205, 364, 583],
    [69, 214, 380, 609],
    [72, 223, 396, 635],
    [75, 233, 414, 663],
    [79, 244, 433, 694],
    [82, 254, 453, 725],
    [86, 265, 472, 756],
    [90, 278, 495, 792],
    [94, 290, 516, 826],
    [98, 303, 538, 862],
    [102, 316, 562, 901],
    [107, 331, 588, 942],
    [112, 345, 614, 983],
    [117, 361, 641, 1027],
    [122, 377, 670, 1074],
    [127, 394, 701, 1123],
    [133, 411, 732, 1172],
    [139, 430, 764, 1224],
    [145, 449, 799, 1280],
    [152, 469, 835, 1337],
    [159, 490, 872, 1397],
    [166, 512, 911, 1459],
    [173, 535, 951, 1523],
    [181, 558, 993, 1590],
    [189, 584, 1038, 1663],
    [197, 610, 1085, 1738],
    [206, 637, 1133, 1815],
    [215, 665, 1183, 1895],
    [225, 695, 1237, 1980],
    [235, 726, 1291, 2068],
    [246, 759, 1349, 2161],
    [257, 792, 1409, 2257],
    [268, 828, 1472, 2357],
    [280, 865, 1538, 2463],
    [293, 903, 1606, 2572],
    [306, 944, 1678, 2688],
    [319, 986, 1753, 2807],
    [334, 1030, 1832, 2933],
    [349, 1076, 1914, 3065],
    [364, 1124, 1999, 3202],
    [380, 1174, 2088, 3344],
    [398, 1227, 2182, 3494],
    [415, 1281, 2278, 3649],
    [434, 1339, 2380, 3811],
    [453, 1398, 2486, 3982],
    [473, 1461, 2598, 4160],
    [495, 1526, 2714, 4346],
    [517, 1594, 2835, 4540],
    [540, 1665, 2961, 4741],
    [564, 1740, 3093, 4953],
    [589, 1818, 3232, 5175],
    [615, 1898, 3375, 5405],
    [643, 1984, 3527, 5647],
    [671, 2072, 3683, 5898],
    [701, 2164, 3848, 6161],
    [733, 2261, 4020, 6438],
    [766, 2362, 4199, 6724],
    [800, 2467, 4386, 7024],
    [836, 2578, 4583, 7339],
    [873, 2692, 4786, 7664],
    [912, 2813, 5001, 8008],
    [952, 2938, 5223, 8364],
    [995, 3070, 5457, 8739],
    [1039, 3207, 5701, 9129],
    [1086, 3350, 5956, 9537],
    [1134, 3499, 6220, 9960],
    [1185, 3655, 6497, 10404],
    [1238, 3818, 6788, 10869],
    [1293, 3989, 7091, 11355],
    [1351, 4166, 7407, 11861],
    [1411, 4352, 7738, 12390],
    [1474, 4547, 8084, 12946],
    [1540, 4750, 8444, 13522],
    [1609, 4962, 8821, 14126],
    [1680, 5183, 9215, 14756],
    [1756, 5415, 9626, 15415],
    [1834, 5657, 10057, 16104],
    [1916, 5909, 10505, 16822],
    [2001, 6173, 10975, 17574],
    [2091, 6448, 11463, 18356],
    [2184, 6736, 11974, 19175],
    [2282, 7037, 12510, 20032],
    [2383, 7351, 13068, 20926],
    [2490, 7679, 13652, 21861],
    [2601, 8021, 14260, 22834],
    [2717, 8380, 14897, 23854],
    [2838, 8753, 15561, 24918],
    [2965, 9144, 16256, 26031],
    [3097, 9553, 16982, 27193],
    [3236, 9979, 17740, 28407],
    [3380, 10424, 18532, 29675],
    [3531, 10890, 19359, 31000],
    [3688, 11375, 20222, 32382],
    [3853, 11883, 21125, 32767],
    [4025, 12414, 22069, 32767],
    [4205, 12967, 23053, 32767],
    [4392, 13546, 24082, 32767],
    [4589, 14151, 25157, 32767],
    [4793, 14783, 26280, 32767],
    [5007, 15442, 27452, 32767],
    [5231, 16132, 28678, 32767],
    [5464, 16851, 29957, 32767],
    [5708, 17603, 31294, 32767],
    [5963, 18389, 32691, 32767],
    [6229, 19210, 32767, 32767],
    [6507, 20067, 32767, 32767],
    [6797, 20963, 32767, 32767],
    [7101, 21899, 32767, 32767],
    [7418, 22876, 32767, 32767],
    [7749, 23897, 32767, 32767],
    [8095, 24964, 32767, 32767],
    [8456, 26078, 32767, 32767],
    [8833, 27242, 32767, 32767],
    [9228, 28457, 32767, 32767],
    [9639, 29727, 32767, 32767],
];
const MACE_TAB4: [[i16; 2]; 128] = [
    [64, 216],
    [67, 226],
    [70, 236],
    [74, 246],
    [77, 257],
    [80, 268],
    [84, 280],
    [88, 294],
    [92, 307],
    [96, 321],
    [100, 334],
    [104, 350],
    [109, 365],
    [114, 382],
    [119, 399],
    [124, 416],
    [130, 434],
    [136, 454],
    [142, 475],
    [148, 495],
    [155, 519],
    [162, 541],
    [169, 564],
    [176, 590],
    [185, 617],
    [193, 644],
    [201, 673],
    [210, 703],
    [220, 735],
    [230, 767],
    [240, 801],
    [251, 838],
    [262, 876],
    [274, 914],
    [286, 955],
    [299, 997],
    [312, 1041],
    [326, 1089],
    [341, 1138],
    [356, 1188],
    [372, 1241],
    [388, 1297],
    [406, 1354],
    [424, 1415],
    [443, 1478],
    [462, 1544],
    [483, 1613],
    [505, 1684],
    [527, 1760],
    [551, 1838],
    [576, 1921],
    [601, 2007],
    [628, 2097],
    [656, 2190],
    [686, 2288],
    [716, 2389],
    [748, 2496],
    [781, 2607],
    [816, 2724],
    [853, 2846],
    [891, 2973],
    [930, 3104],
    [972, 3243],
    [1016, 3389],
    [1061, 3539],
    [1108, 3698],
    [1158, 3862],
    [1209, 4035],
    [1264, 4216],
    [1320, 4403],
    [1379, 4599],
    [1441, 4806],
    [1505, 5019],
    [1572, 5244],
    [1642, 5477],
    [1715, 5722],
    [1792, 5978],
    [1872, 6245],
    [1955, 6522],
    [2043, 6813],
    [2134, 7118],
    [2229, 7436],
    [2329, 7767],
    [2432, 8114],
    [2541, 8477],
    [2655, 8854],
    [2773, 9250],
    [2897, 9663],
    [3026, 10094],
    [3162, 10546],
    [3303, 11016],
    [3450, 11508],
    [3604, 12020],
    [3765, 12556],
    [3933, 13118],
    [4108, 13703],
    [4292, 14315],
    [4483, 14953],
    [4683, 15621],
    [4892, 16318],
    [5111, 17046],
    [5339, 17807],
    [5577, 18602],
    [5826, 19433],
    [6086, 20300],
    [6358, 21205],
    [6642, 22152],
    [6938, 23141],
    [7248, 24173],
    [7571, 25252],
    [7909, 26380],
    [8262, 27557],
    [8631, 28786],
    [9016, 30072],
    [9419, 31413],
    [9839, 32767],
    [10278, 32767],
    [10737, 32767],
    [11216, 32767],
    [11717, 32767],
    [12240, 32767],
    [12786, 32767],
    [13356, 32767],
    [13953, 32767],
    [14576, 32767],
    [15226, 32767],
    [15906, 32767],
    [16615, 32767],
];

/// Per-channel MACE decoder state (ffmpeg `ChannelData`), int16 like the C struct.
#[derive(Default)]
struct MaceChannel {
    index: i16,
    factor: i16,
    prev2: i16,
    previous: i16,
    level: i16,
}

/// ffmpeg's MACE version of `av_clip_int16`: the low clip is -32767, not -32768.
fn mace_broken_clip_int16(n: i32) -> i16 {
    if n > 32767 {
        32767
    } else if n < -32768 {
        -32767
    } else {
        n as i16
    }
}

/// ffmpeg's `QT_8S_2_16S`: keep the high byte and replicate it into the low byte.
fn mace_qt_8s_2_16s(x: i32) -> i16 {
    ((x & 0xFF00) | ((x >> 8) & 0xFF)) as i16
}

/// Read one 3/2-bit code from the MACE tables (`tab_idx` 0 and 2 use MACEtab1/2,
/// `tab_idx` 1 uses MACEtab3/4; the value 4..7 or 2..3 mirrors the row) and advance the
/// step index, clamped at zero.
fn mace_read_table(chd: &mut MaceChannel, val: u8, tab_idx: usize) -> i16 {
    let row = ((chd.index as i32 & 0x7f0) >> 4) as usize;
    let val = val as usize;
    let (current, step) = if tab_idx == 1 {
        let current = if val < 2 {
            MACE_TAB4[row][val]
        } else {
            -1 - MACE_TAB4[row][3 - val]
        };
        (current, MACE_TAB3[val])
    } else {
        let current = if val < 4 {
            MACE_TAB2[row][val]
        } else {
            -1 - MACE_TAB2[row][7 - val]
        };
        (current, MACE_TAB1[val])
    };
    let idx = chd.index as i32 + step as i32 - (chd.index as i32 >> 5);
    chd.index = idx as i16;
    if chd.index < 0 {
        chd.index = 0;
    }
    current
}

/// MACE 3:1 step: one sample per 3-bit code, with the predictor feedback level.
fn mace_chomp3(chd: &mut MaceChannel, val: u8, tab_idx: usize) -> i16 {
    let current = mace_read_table(chd, val, tab_idx);
    let clipped = mace_broken_clip_int16(current as i32 + chd.level as i32) as i32;
    chd.level = (clipped - (clipped >> 3)) as i16;
    mace_qt_8s_2_16s(clipped)
}

/// MACE 6:1 step: one code expands to two interpolated samples, with an adaptive factor.
fn mace_chomp6(chd: &mut MaceChannel, val: u8, tab_idx: usize, out: &mut [i16; 2]) {
    let current = mace_read_table(chd, val, tab_idx) as i32;
    if ((chd.previous as i32) ^ current) >= 0 {
        chd.factor = (chd.factor as i32 + 506).min(32767) as i16;
    } else {
        let f = chd.factor as i32 - 314;
        chd.factor = if f < -32768 { -32767 } else { f as i16 };
    }
    let clipped = mace_broken_clip_int16(current + chd.level as i32) as i32;
    chd.level = ((clipped * chd.factor as i32) >> 15) as i16;
    let current = clipped >> 1;
    let prev2 = chd.prev2 as i32;
    out[0] = mace_qt_8s_2_16s(chd.previous as i32 + prev2 - ((prev2 - current) >> 2));
    out[1] = mace_qt_8s_2_16s(chd.previous as i32 + current + ((prev2 - current) >> 2));
    chd.prev2 = chd.previous;
    chd.previous = current as i16;
}

/// Decode AIFF-C `MAC3`/`MAC6` (Macintosh Audio Compression/Expansion 3:1 and 6:1) into
/// interleaved f32, following ffmpeg 6.1.1's `mace3`/`mace6` decoder as the AIFF demuxer
/// feeds it: 1 or 2 channels, bytes grouped per channel (2 bytes per channel per MACE3
/// group, 1 for MACE6); a trailing partial group is dropped, and a payload that drops to
/// zero is refused. Each channel carries persistent state across the stream.
fn aiff_mace_to_f32(audio: &[u8], channels: usize, mace3: bool) -> Result<Vec<f32>, AudioError> {
    let tag = if mace3 { "MAC3" } else { "MAC6" };
    if channels == 0 || channels > 2 {
        return Err(AudioError::Decode(format!(
            "not a readable AIFF file: {tag} supports 1 or 2 channels"
        )));
    }
    let unit = if mace3 { channels * 2 } else { channels };
    let mut buf_size = audio.len();
    if !buf_size.is_multiple_of(unit) {
        buf_size -= buf_size % unit;
        if buf_size == 0 {
            return Err(AudioError::Decode(format!(
                "not a readable AIFF file: the {tag} packet is too small"
            )));
        }
    }
    let frames = 3 * (buf_size * if mace3 { 1 } else { 2 }) / channels;
    ensure_source_room(0, frames * channels, channels)?;
    let mut channels_data: Vec<Vec<i16>> = Vec::with_capacity(channels);
    for i in 0..channels {
        let mut chd = MaceChannel::default();
        let mut data = Vec::with_capacity(initial_sample_capacity(frames));
        if mace3 {
            for j in 0..buf_size / (channels * 2) {
                for k in 0..2 {
                    let pkt = audio[(i << 1) + j * (channels << 1) + k];
                    let vals = [pkt & 7, (pkt >> 3) & 3, pkt >> 5];
                    for (l, &v) in vals.iter().enumerate() {
                        data.push(mace_chomp3(&mut chd, v, l));
                    }
                }
            }
        } else {
            for j in 0..buf_size / channels {
                let pkt = audio[i + j * channels];
                let vals = [pkt >> 5, (pkt >> 3) & 3, pkt & 7];
                for (l, &v) in vals.iter().enumerate() {
                    let mut pair = [0i16; 2];
                    mace_chomp6(&mut chd, v, l, &mut pair);
                    data.extend_from_slice(&pair);
                }
            }
        }
        channels_data.push(data);
    }
    let mut out = Vec::with_capacity(initial_sample_capacity(frames * channels));
    for f in 0..frames {
        for chan in &channels_data {
            out.push(chan[f] as f32 / 32768.0);
        }
    }
    Ok(out)
}

// G.722 tables and predictor from ffmpeg 6.1.1 libavcodec/g722.c.
const G722_INV_LOG2: [i16; 32] = [
    2048, 2093, 2139, 2186, 2233, 2282, 2332, 2383, 2435, 2489, 2543, 2599, 2656, 2714, 2774, 2834,
    2896, 2960, 3025, 3091, 3158, 3228, 3298, 3371, 3444, 3520, 3597, 3676, 3756, 3838, 3922, 4008,
];
const G722_HIGH_LOG_FACTOR_STEP: [i16; 2] = [798, -214];
const G722_HIGH_INV_QUANT: [i16; 4] = [-926, -202, 926, 202];
const G722_LOW_LOG_FACTOR_STEP: [i16; 16] = [
    -60, 3042, 1198, 538, 334, 172, 58, -30, 3042, 1198, 538, 334, 172, 58, -30, -60,
];
const G722_LOW_INV_QUANT4: [i16; 16] = [
    0, -2557, -1612, -1121, -786, -530, -323, -150, 2557, 1612, 1121, 786, 530, 323, 150, 0,
];
const G722_LOW_INV_QUANT6: [i16; 64] = [
    -17, -17, -17, -17, -3101, -2738, -2376, -2088, -1873, -1689, -1535, -1399, -1279, -1170,
    -1072, -982, -899, -822, -750, -682, -618, -558, -501, -447, -396, -347, -300, -254, -211,
    -170, -130, -91, 3101, 2738, 2376, 2088, 1873, 1689, 1535, 1399, 1279, 1170, 1072, 982, 899,
    822, 750, 682, 618, 558, 501, 447, 396, 347, 300, 254, 211, 170, 130, 91, 54, 17, -54, -17,
];
const G722_PREV_SAMPLES_LEN: usize = 1024;

/// One G.722 band's predictor and quantizer-adaptation state (ffmpeg `G722Band`).
#[derive(Default, Clone)]
struct G722Band {
    s_predictor: i16,
    s_zero: i32,
    part_reconst_mem: [i8; 2],
    prev_qtzd_reconst: i16,
    pole_mem: [i16; 2],
    diff_mem: [i32; 6],
    zero_mem: [i16; 6],
    log_factor: i16,
    scale_factor: i16,
}

fn g722_clip_int16(v: i32) -> i16 {
    v.clamp(-32768, 32767) as i16
}

fn g722_clip_intp2(v: i32, p: u32) -> i32 {
    v.clamp(-(1 << p), (1 << p) - 1)
}

fn g722_s_zero(band: &mut G722Band, cur_diff: i32) {
    let mut s_zero = 0i32;
    let d = if cur_diff != 0 { 1 } else { 0 };
    for k in (0..6).rev() {
        let x = if k == 0 {
            cur_diff * 2
        } else {
            band.diff_mem[k - 1]
        };
        let delta = if (band.diff_mem[k] ^ cur_diff) < 0 {
            -128
        } else {
            128
        };
        let new_zero = (((band.zero_mem[k] as i32) * 255) >> 8) + d * delta;
        band.zero_mem[k] = new_zero as i16;
        band.diff_mem[k] = x;
        s_zero += (x * band.zero_mem[k] as i32) >> 15;
    }
    band.s_zero = s_zero;
}

fn g722_adaptive_prediction(band: &mut G722Band, cur_diff: i32) {
    let cur_part_reconst = ((band.s_zero + cur_diff) < 0) as i8;
    let sg0: i32 = if cur_part_reconst != band.part_reconst_mem[0] {
        1
    } else {
        -1
    };
    let sg1: i32 = if cur_part_reconst == band.part_reconst_mem[1] {
        1
    } else {
        -1
    };
    band.part_reconst_mem[1] = band.part_reconst_mem[0];
    band.part_reconst_mem[0] = cur_part_reconst;

    let pm0_clipped = (band.pole_mem[0] as i32).clamp(-8191, 8191);
    let pm1 = ((sg0 * pm0_clipped) >> 5) + (sg1 * 128) + (((band.pole_mem[1] as i32) * 127) >> 7);
    band.pole_mem[1] = pm1.clamp(-12288, 12288) as i16;

    let limit = 15360 - band.pole_mem[1] as i32;
    let pm0 = -192 * sg0 + (((band.pole_mem[0] as i32) * 255) >> 8);
    band.pole_mem[0] = pm0.clamp(-limit, limit) as i16;

    g722_s_zero(band, cur_diff);

    let cur_qtzd_reconst = g722_clip_int16((band.s_predictor as i32 + cur_diff) * 2) as i32;
    let s_predictor = band.s_zero
        + (((band.pole_mem[0] as i32) * cur_qtzd_reconst) >> 15)
        + (((band.pole_mem[1] as i32) * band.prev_qtzd_reconst as i32) >> 15);
    band.s_predictor = g722_clip_int16(s_predictor);
    band.prev_qtzd_reconst = cur_qtzd_reconst as i16;
}

fn g722_linear_scale_factor(log_factor: i32) -> i16 {
    let wd1 = G722_INV_LOG2[((log_factor >> 6) & 31) as usize] as i32;
    let shift = log_factor >> 11;
    let value = if shift < 0 {
        wd1 >> -shift
    } else {
        wd1 << shift
    };
    value as i16
}

fn g722_update_low_predictor(band: &mut G722Band, ilow: usize) {
    let cur_diff = ((band.scale_factor as i32) * G722_LOW_INV_QUANT4[ilow] as i32) >> 10;
    g722_adaptive_prediction(band, cur_diff);
    let log_factor =
        (((band.log_factor as i32) * 127) >> 7) + G722_LOW_LOG_FACTOR_STEP[ilow] as i32;
    band.log_factor = log_factor.clamp(0, 18432) as i16;
    band.scale_factor = g722_linear_scale_factor(band.log_factor as i32 - (8 << 11));
}

fn g722_update_high_predictor(band: &mut G722Band, dhigh: i32, ihigh: usize) {
    g722_adaptive_prediction(band, dhigh);
    let log_factor =
        (((band.log_factor as i32) * 127) >> 7) + G722_HIGH_LOG_FACTOR_STEP[ihigh & 1] as i32;
    band.log_factor = log_factor.clamp(0, 22528) as i16;
    band.scale_factor = g722_linear_scale_factor(band.log_factor as i32 - (10 << 11));
}

/// G.722 quadrature mirror filter (ITU-T G.722 Table 11) over 24 samples.
fn g722_qmf(s: &[i16]) -> [i32; 2] {
    const C1: [i32; 12] = [3, -11, 12, 32, -210, 951, 3876, -805, 362, -156, 53, -11];
    const C0: [i32; 12] = [-11, 53, -156, 362, -805, 3876, 951, -210, 32, 12, -11, 3];
    let mut xout = [0i32; 2];
    for i in 0..12 {
        xout[1] += s[2 * i] as i32 * C1[i];
        xout[0] += s[2 * i + 1] as i32 * C0[i];
    }
    xout
}

/// Decode AIFF-C `G722` into interleaved f32, following ffmpeg 6.1.1's `g722` decoder
/// (`g722dec.c`/`g722.c`/`g722dsp.c`) with its default 8-bit codewords: the decoder forces
/// a mono output regardless of the COMM channel count, each byte yields two samples, and the
/// two-band adaptive predictor and QMF state persist across the whole stream.
fn aiff_g722_to_f32(audio: &[u8]) -> Result<Vec<f32>, AudioError> {
    ensure_source_room(0, audio.len().saturating_mul(2), 1)?;
    let mut bands = [G722Band::default(), G722Band::default()];
    bands[0].scale_factor = 8;
    bands[1].scale_factor = 2;
    let mut prev_samples = [0i16; G722_PREV_SAMPLES_LEN];
    let mut pos = 22usize;
    let mut out = Vec::with_capacity(initial_sample_capacity(audio.len() * 2));
    for &byte in audio {
        let ihigh = (byte >> 6) as usize;
        let ilow = (byte & 0x3f) as usize;
        let rlow = g722_clip_intp2(
            (((bands[0].scale_factor as i32) * G722_LOW_INV_QUANT6[ilow] as i32) >> 10)
                + bands[0].s_predictor as i32,
            14,
        );
        g722_update_low_predictor(&mut bands[0], ilow >> 2);
        let dhigh = ((bands[1].scale_factor as i32) * G722_HIGH_INV_QUANT[ihigh] as i32) >> 10;
        let rhigh = g722_clip_intp2(dhigh + bands[1].s_predictor as i32, 14);
        g722_update_high_predictor(&mut bands[1], dhigh, ihigh);
        prev_samples[pos] = (rlow + rhigh) as i16;
        prev_samples[pos + 1] = (rlow - rhigh) as i16;
        pos += 2;
        let xout = g722_qmf(&prev_samples[pos - 24..pos]);
        out.push(g722_clip_int16(xout[0] >> 11) as f32 / 32768.0);
        out.push(g722_clip_int16(xout[1] >> 11) as f32 / 32768.0);
        if pos >= G722_PREV_SAMPLES_LEN {
            prev_samples.copy_within(pos - 22..pos, 0);
            pos = 22;
        }
    }
    Ok(out)
}

// G.726 40 kbit/s tables from ffmpeg 6.1.1 libavcodec/g726.c (`quant_tbl40`/`iquant_tbl40`/
// `W_tbl40`/`F_tbl40`); AIFF-C `G726` maps to the `g726le` 5-bit decoder in aiffdec.c.
const G726_IQUANT40: [i32; 32] = [
    -32768, -66, 28, 104, 169, 224, 274, 318, 358, 395, 429, 459, 488, 514, 539, 566, 566, 539,
    514, 488, 459, 429, 395, 358, 318, 274, 224, 169, 104, 28, -66, -32768,
];
const G726_W40: [i32; 32] = [
    14, 14, 24, 39, 40, 41, 58, 100, 141, 179, 219, 280, 358, 440, 529, 696, 696, 529, 440, 358,
    280, 219, 179, 141, 100, 58, 41, 40, 39, 24, 14, 14,
];
const G726_F40: [i32; 32] = [
    0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 3, 4, 5, 6, 6, 6, 6, 5, 4, 3, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0,
];

/// ffmpeg's 11-bit floating point value (`Float11`).
#[derive(Clone, Copy, Default)]
struct G726Float {
    sign: u8,
    exp: i32,
    mant: i32,
}

fn g726_i2f(i: i32) -> G726Float {
    let sign = (i < 0) as u8;
    let v = if sign != 0 { -i } else { i };
    let exp = if v == 0 {
        0
    } else {
        31 - (v as u32).leading_zeros() as i32 + 1
    };
    let mant = if v != 0 { (v << 6) >> exp } else { 1 << 5 };
    G726Float { sign, exp, mant }
}

fn g726_mult(f1: G726Float, f2: G726Float) -> i32 {
    let exp = f1.exp + f2.exp;
    let res = (f1.mant * f2.mant + 0x30) >> 4;
    let res = if exp > 19 {
        res << (exp - 19)
    } else {
        res >> (19 - exp)
    };
    let v = if f1.sign ^ f2.sign != 0 { -res } else { res };
    v as i16 as i32
}

fn g726_sgn(v: i32) -> i32 {
    if v < 0 {
        -1
    } else {
        1
    }
}

/// Persistent G.726 decoder state (ffmpeg `G726Context` after `g726_reset`).
struct G726Context {
    sr: [G726Float; 2],
    dq: [G726Float; 6],
    a: [i32; 2],
    b: [i32; 6],
    pk: [i32; 2],
    ap: i32,
    yu: i32,
    yl: i32,
    dms: i32,
    dml: i32,
    td: i32,
    se: i32,
    sez: i32,
    y: i32,
}

impl G726Context {
    fn new() -> Self {
        let mut c = G726Context {
            sr: [G726Float::default(); 2],
            dq: [G726Float::default(); 6],
            a: [0; 2],
            b: [0; 6],
            pk: [1; 2],
            ap: 0,
            yu: 544,
            yl: 34816,
            dms: 0,
            dml: 0,
            td: 0,
            se: 0,
            sez: 0,
            y: 544,
        };
        for f in &mut c.sr {
            f.mant = 1 << 5;
        }
        for f in &mut c.dq {
            f.mant = 1 << 5;
        }
        c
    }

    fn inverse_quant(&self, i: usize) -> i32 {
        let dql = G726_IQUANT40[i] + (self.y >> 2);
        let dex = (dql >> 7) & 0xf;
        let dqt = (1 << 7) + (dql & 0x7f);
        let v = if dql < 0 { 0 } else { (dqt << dex) >> 7 };
        v as i16 as i32
    }

    fn decode(&mut self, i: usize) -> i16 {
        let i_sig = i >> 4;
        let mut dq = self.inverse_quant(i);
        let ylint = self.yl >> 15;
        let ylfrac = (self.yl >> 10) & 0x1f;
        let thr2 = if ylint > 9 {
            0x1f << 10
        } else {
            (0x20 + ylfrac) << ylint
        };
        let tr = self.td == 1 && dq > ((3 * thr2) >> 2);
        if i_sig != 0 {
            dq = -dq;
        }
        let re_signal = (self.se + dq) as i16 as i32;
        let pk0 = if self.sez + dq != 0 {
            g726_sgn(self.sez + dq)
        } else {
            0
        };
        let dq0 = if dq != 0 { g726_sgn(dq) } else { 0 };
        if tr {
            self.a = [0; 2];
            self.b = [0; 6];
        } else {
            let fa1 = ((-self.a[0] * self.pk[0] * pk0) >> 5).clamp(-256, 255);
            self.a[1] += 128 * pk0 * self.pk[1] + fa1 - (self.a[1] >> 7);
            self.a[1] = self.a[1].clamp(-12288, 12288);
            self.a[0] += 192 * pk0 * self.pk[0] - (self.a[0] >> 8);
            let lim = 15360 - self.a[1];
            self.a[0] = self.a[0].clamp(-lim, lim);
            for k in 0..6 {
                let sg = if self.dq[k].sign == 0 { 1 } else { -1 };
                self.b[k] += 128 * dq0 * sg - (self.b[k] >> 8);
            }
        }
        self.pk[1] = self.pk[0];
        self.pk[0] = if pk0 != 0 { pk0 } else { 1 };
        self.sr[1] = self.sr[0];
        self.sr[0] = g726_i2f(re_signal);
        for k in (1..6).rev() {
            self.dq[k] = self.dq[k - 1];
        }
        let mut f = g726_i2f(dq);
        f.sign = i_sig as u8;
        self.dq[0] = f;
        self.td = (self.a[1] < -11776) as i32;

        let fval = G726_F40[i];
        self.dms += (fval << 4) + ((-self.dms) >> 5);
        self.dml += (fval << 4) + ((-self.dml) >> 7);
        if tr {
            self.ap = 256;
        } else {
            self.ap += (-self.ap) >> 4;
            if self.y <= 1535
                || self.td != 0
                || ((self.dms << 2) - self.dml).abs() >= (self.dml >> 3)
            {
                self.ap += 0x20;
            }
        }
        self.yu = (self.y + G726_W40[i] + ((-self.y) >> 5)).clamp(544, 5120);
        self.yl += self.yu + ((-self.yl) >> 6);
        let al = if self.ap >= 256 { 1 << 6 } else { self.ap >> 2 };
        self.y = (self.yl + (self.yu - (self.yl >> 6)) * al) >> 6;

        self.se = 0;
        for k in 0..6 {
            self.se += g726_mult(g726_i2f(self.b[k] >> 2), self.dq[k]);
        }
        self.sez = self.se >> 1;
        for k in 0..2 {
            self.se += g726_mult(g726_i2f(self.a[k] >> 2), self.sr[k]);
        }
        self.se >>= 1;

        (re_signal * 4).clamp(-0xffff, 0xffff) as i16
    }
}

/// Decode AIFF-C `G726` (ffmpeg maps the tag to `g726le` at a fixed 5-bit, 40 kbit/s code size,
/// little-endian bit packing) like ffmpeg 6.1.1: only mono is accepted; samples come in 4096-byte
/// packets whose leftover bits below one code are dropped, with predictor state persisting
/// across the file.
fn aiff_g726_to_f32(audio: &[u8], channels: usize) -> Result<Vec<f32>, AudioError> {
    if channels != 1 {
        return Err(AudioError::Decode(
            "not a readable AIFF file: G726 supports only mono".to_string(),
        ));
    }
    let mut ctx = G726Context::new();
    let mut out = Vec::with_capacity(initial_sample_capacity(audio.len() * 8 / 5));
    for packet in audio.chunks(4096) {
        let n = packet.len() * 8 / 5;
        ensure_source_room(out.len(), n, channels)?;
        for k in 0..n {
            let bit = k * 5;
            let byte = bit / 8;
            let shift = bit % 8;
            let lo = packet[byte] as u32;
            let hi = if byte + 1 < packet.len() {
                packet[byte + 1] as u32
            } else {
                0
            };
            let code = (((lo | (hi << 8)) >> shift) & 0x1f) as usize;
            out.push(ctx.decode(code) as f32 / 32768.0);
        }
    }
    Ok(out)
}

// GSM 06.10 tables and decoder from ffmpeg 6.1.1 libavcodec/gsmdec_template.c and
// gsmdec_data.c; AIFF-C `GSM ` maps to the 13 kbit/s decoder in aiff.c.
const GSM_LONG_TERM_GAIN: [u16; 4] = [3277, 11469, 21299, 32767];
const GSM_DEQUANT_TAB: [[i16; 8]; 64] = [
    [-28, -20, -12, -4, 4, 12, 20, 28],
    [-56, -40, -24, -8, 8, 24, 40, 56],
    [-84, -60, -36, -12, 12, 36, 60, 84],
    [-112, -80, -48, -16, 16, 48, 80, 112],
    [-140, -100, -60, -20, 20, 60, 100, 140],
    [-168, -120, -72, -24, 24, 72, 120, 168],
    [-196, -140, -84, -28, 28, 84, 140, 196],
    [-224, -160, -96, -32, 32, 96, 160, 224],
    [-252, -180, -108, -36, 36, 108, 180, 252],
    [-280, -200, -120, -40, 40, 120, 200, 280],
    [-308, -220, -132, -44, 44, 132, 220, 308],
    [-336, -240, -144, -48, 48, 144, 240, 336],
    [-364, -260, -156, -52, 52, 156, 260, 364],
    [-392, -280, -168, -56, 56, 168, 280, 392],
    [-420, -300, -180, -60, 60, 180, 300, 420],
    [-448, -320, -192, -64, 64, 192, 320, 448],
    [-504, -360, -216, -72, 72, 216, 360, 504],
    [-560, -400, -240, -80, 80, 240, 400, 560],
    [-616, -440, -264, -88, 88, 264, 440, 616],
    [-672, -480, -288, -96, 96, 288, 480, 672],
    [-728, -520, -312, -104, 104, 312, 520, 728],
    [-784, -560, -336, -112, 112, 336, 560, 784],
    [-840, -600, -360, -120, 120, 360, 600, 840],
    [-896, -640, -384, -128, 128, 384, 640, 896],
    [-1008, -720, -432, -144, 144, 432, 720, 1008],
    [-1120, -800, -480, -160, 160, 480, 800, 1120],
    [-1232, -880, -528, -176, 176, 528, 880, 1232],
    [-1344, -960, -576, -192, 192, 576, 960, 1344],
    [-1456, -1040, -624, -208, 208, 624, 1040, 1456],
    [-1568, -1120, -672, -224, 224, 672, 1120, 1568],
    [-1680, -1200, -720, -240, 240, 720, 1200, 1680],
    [-1792, -1280, -768, -256, 256, 768, 1280, 1792],
    [-2016, -1440, -864, -288, 288, 864, 1440, 2016],
    [-2240, -1600, -960, -320, 320, 960, 1600, 2240],
    [-2464, -1760, -1056, -352, 352, 1056, 1760, 2464],
    [-2688, -1920, -1152, -384, 384, 1152, 1920, 2688],
    [-2912, -2080, -1248, -416, 416, 1248, 2080, 2912],
    [-3136, -2240, -1344, -448, 448, 1344, 2240, 3136],
    [-3360, -2400, -1440, -480, 480, 1440, 2400, 3360],
    [-3584, -2560, -1536, -512, 512, 1536, 2560, 3584],
    [-4032, -2880, -1728, -576, 576, 1728, 2880, 4032],
    [-4480, -3200, -1920, -640, 640, 1920, 3200, 4480],
    [-4928, -3520, -2112, -704, 704, 2112, 3520, 4928],
    [-5376, -3840, -2304, -768, 768, 2304, 3840, 5376],
    [-5824, -4160, -2496, -832, 832, 2496, 4160, 5824],
    [-6272, -4480, -2688, -896, 896, 2688, 4480, 6272],
    [-6720, -4800, -2880, -960, 960, 2880, 4800, 6720],
    [-7168, -5120, -3072, -1024, 1024, 3072, 5120, 7168],
    [-8063, -5759, -3456, -1152, 1152, 3456, 5760, 8064],
    [-8959, -6399, -3840, -1280, 1280, 3840, 6400, 8960],
    [-9855, -7039, -4224, -1408, 1408, 4224, 7040, 9856],
    [-10751, -7679, -4608, -1536, 1536, 4608, 7680, 10752],
    [-11647, -8319, -4992, -1664, 1664, 4992, 8320, 11648],
    [-12543, -8959, -5376, -1792, 1792, 5376, 8960, 12544],
    [-13439, -9599, -5760, -1920, 1920, 5760, 9600, 13440],
    [-14335, -10239, -6144, -2048, 2048, 6144, 10240, 14336],
    [-16127, -11519, -6912, -2304, 2304, 6912, 11519, 16127],
    [-17919, -12799, -7680, -2560, 2560, 7680, 12799, 17919],
    [-19711, -14079, -8448, -2816, 2816, 8448, 14079, 19711],
    [-21503, -15359, -9216, -3072, 3072, 9216, 15359, 21503],
    [-23295, -16639, -9984, -3328, 3328, 9984, 16639, 23295],
    [-25087, -17919, -10752, -3584, 3584, 10752, 17919, 25087],
    [-26879, -19199, -11520, -3840, 3840, 11520, 19199, 26879],
    [-28671, -20479, -12288, -4096, 4096, 12288, 20479, 28671],
];

/// Persistent GSM decoder state (ffmpeg `GSMContext`).
struct GsmContext {
    ref_buf: [i16; 280],
    v: [i32; 9],
    lar: [[i32; 8]; 2],
    lar_idx: usize,
    msr: i32,
}

impl Default for GsmContext {
    fn default() -> Self {
        GsmContext {
            ref_buf: [0; 280],
            v: [0; 9],
            lar: [[0; 8]; 2],
            lar_idx: 0,
            msr: 0,
        }
    }
}

/// MSB-first bit reader matching ffmpeg's `get_bits` over a complete 33-byte GSM block.
struct GsmBits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl GsmBits<'_> {
    fn get(&mut self, n: usize) -> u32 {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = if self.pos / 8 < self.data.len() {
                self.data[self.pos / 8]
            } else {
                0
            };
            let bit = ((byte >> (7 - self.pos % 8)) & 1) as u32;
            v = (v << 1) | bit;
            self.pos += 1;
        }
        v
    }
}

/// ffmpeg `gsm_mult`: the product is taken unsigned (wrapping) and cast back before the
/// arithmetic shift, so negative inputs wrap exactly as the C decoder does.
fn gsm_mult(a: i32, b: i32) -> i32 {
    let v = (a as u32).wrapping_mul(b as u32).wrapping_add(1 << 14);
    (v as i32) >> 15
}

fn gsm_decode_log_area(coded: i32, factor: i32, offset: i32) -> i32 {
    gsm_mult((coded << 10) - offset, factor) * 2
}

fn gsm_get_rrp(filtered: i32) -> i32 {
    let abs = filtered.abs();
    let abs = if abs < 11059 {
        abs << 1
    } else if abs < 20070 {
        abs + 11059
    } else {
        (abs >> 2) + 26112
    };
    if filtered < 0 {
        -abs
    } else {
        abs
    }
}

fn gsm_filter_value(mut input: i32, rrp: &[i32; 8], v: &mut [i32; 9]) -> i32 {
    for i in (0..8).rev() {
        input -= gsm_mult(rrp[i], v[i]);
        v[i + 1] = v[i] + gsm_mult(rrp[i], input);
    }
    v[0] = input;
    input
}

fn gsm_short_term_synth(ctx: &mut GsmContext, dst: &mut [i16; 160], src: &[i16; 160]) {
    let idx = ctx.lar_idx;
    let lar = ctx.lar[idx];
    let lar_prev = ctx.lar[idx ^ 1];
    let mut rrp = [0i32; 8];
    for i in 0..8 {
        rrp[i] = gsm_get_rrp((lar_prev[i] >> 2) + (lar_prev[i] >> 1) + (lar[i] >> 2));
    }
    for i in 0..13 {
        dst[i] = gsm_filter_value(src[i] as i32, &rrp, &mut ctx.v) as i16;
    }
    for i in 0..8 {
        rrp[i] = gsm_get_rrp((lar_prev[i] >> 1) + (lar[i] >> 1));
    }
    for i in 13..27 {
        dst[i] = gsm_filter_value(src[i] as i32, &rrp, &mut ctx.v) as i16;
    }
    for i in 0..8 {
        rrp[i] = gsm_get_rrp((lar_prev[i] >> 2) + (lar[i] >> 1) + (lar[i] >> 2));
    }
    for i in 27..40 {
        dst[i] = gsm_filter_value(src[i] as i32, &rrp, &mut ctx.v) as i16;
    }
    for i in 0..8 {
        rrp[i] = gsm_get_rrp(lar[i]);
    }
    for i in 40..160 {
        dst[i] = gsm_filter_value(src[i] as i32, &rrp, &mut ctx.v) as i16;
    }
    ctx.lar_idx ^= 1;
}

fn gsm_clip_int16(a: i32) -> i32 {
    a.clamp(-32768, 32767)
}

fn gsm_postprocess(data: &mut [i16; 160], msr_in: i32) -> i32 {
    let mut msr = msr_in;
    for x in data.iter_mut() {
        msr = gsm_clip_int16(*x as i32 + gsm_mult(msr, 28180));
        *x = (gsm_clip_int16(msr * 2) & !7) as i16;
    }
    msr
}

fn gsm_decode_block(ctx: &mut GsmContext, block: &[u8], out: &mut [i16; 160]) {
    let mut bits = GsmBits {
        data: block,
        pos: 0,
    };
    // gsmdec.c reads (and only warns about) the 4-bit magic nibble before each block.
    let _magic = bits.get(4);
    let li = ctx.lar_idx;
    ctx.lar[li][0] = gsm_decode_log_area(bits.get(6) as i32, 13107, 1 << 15);
    ctx.lar[li][1] = gsm_decode_log_area(bits.get(6) as i32, 13107, 1 << 15);
    ctx.lar[li][2] = gsm_decode_log_area(bits.get(5) as i32, 13107, (1 << 14) + 2048 * 2);
    ctx.lar[li][3] = gsm_decode_log_area(bits.get(5) as i32, 13107, (1 << 14) - 2560 * 2);
    ctx.lar[li][4] = gsm_decode_log_area(bits.get(4) as i32, 19223, (1 << 13) + 94 * 2);
    ctx.lar[li][5] = gsm_decode_log_area(bits.get(4) as i32, 17476, (1 << 13) - 1792 * 2);
    ctx.lar[li][6] = gsm_decode_log_area(bits.get(3) as i32, 31454, (1 << 12) - 341 * 2);
    ctx.lar[li][7] = gsm_decode_log_area(bits.get(3) as i32, 29708, (1 << 12) - 1144 * 2);

    for i in 0..4 {
        let lag = (bits.get(7) as usize).clamp(40, 120);
        let gain_idx = bits.get(2) as usize;
        let offset = bits.get(2) as usize;
        let base = 120 + i * 40;
        let gain = GSM_LONG_TERM_GAIN[gain_idx] as i32;
        for k in 0..40 {
            let s = ctx.ref_buf[base - lag + k] as i32;
            ctx.ref_buf[base + k] = gsm_mult(gain, s) as i16;
        }
        // 13 kbit/s APCM: six-bit LAR index, then 13 three-bit codes whose requant mapping
        // (ff_gsm_requant_tab[3]) is the identity.
        let maxidx = bits.get(6) as usize;
        for j in 0..13 {
            let val = bits.get(3) as usize;
            let delta = GSM_DEQUANT_TAB[maxidx][val];
            let pos = base + offset + 3 * j;
            ctx.ref_buf[pos] = ctx.ref_buf[pos].wrapping_add(delta);
        }
    }
    ctx.ref_buf.copy_within(160..280, 0);
    let mut src = [0i16; 160];
    src.copy_from_slice(&ctx.ref_buf[120..280]);
    gsm_short_term_synth(ctx, out, &src);
    ctx.msr = gsm_postprocess(out, ctx.msr);
}

/// Decode AIFF-C `GSM ` (ffmpeg maps the tag to its 13 kbit/s `gsm` decoder in aiff.c):
/// 33-byte packets of 160 mono samples, MSB-first, persistent state across packets, and the
/// decoder forces mono regardless of the COMM channel count. A trailing partial packet is
/// dropped; non-empty data with no complete packet is unreadable like ffmpeg's "Packet is
/// too small".
fn aiff_gsm_to_f32(audio: &[u8]) -> Result<Vec<f32>, AudioError> {
    let blocks = audio.len() / 33;
    if blocks == 0 && !audio.is_empty() {
        return Err(AudioError::Decode(
            "not a readable AIFF file: the GSM packet is too small".to_string(),
        ));
    }
    let mut ctx = GsmContext::default();
    ensure_source_room(0, blocks * 160, 1)?;
    let mut out = Vec::with_capacity(initial_sample_capacity(blocks * 160));
    let mut frame = [0i16; 160];
    for block in audio.chunks_exact(33) {
        gsm_decode_block(&mut ctx, block, &mut frame);
        out.extend(frame.iter().map(|&s| s as f32 / 32768.0));
    }
    Ok(out)
}

/// Decode IMA ADPCM blocks to interleaved 16-bit PCM, the way ffmpeg's `adpcm_ima_wav`
/// decodes them (verified against ffmpeg on mono and stereo files). `data` holds whole
/// `block_align`-byte blocks plus an optional trailing partial block; `samples_per_block` is
/// the header's count per channel. A trailing partial block is decoded when it holds at least
/// the 4*channels header: ffmpeg emits the header sample and every complete 8-sample group of
/// 4*channels payload bytes, ignoring leftover bytes shorter than a group. A remainder shorter
/// than the header is dropped.
fn ima_adpcm_to_i16(
    data: &[u8],
    channels: usize,
    block_align: usize,
    samples_per_block: usize,
) -> Result<Option<Vec<i16>>, AudioError> {
    let header = 4 * channels;
    if channels == 0 || block_align < header {
        return Ok(None);
    }
    let nibbles_per_block = (block_align - header) * 2;
    let Some(needed) = samples_per_block
        .checked_sub(1)
        .and_then(|v| v.checked_mul(channels))
    else {
        return Ok(None);
    };
    if needed > nibbles_per_block {
        return Ok(None);
    }
    let full_blocks = data.len() / block_align;
    let remainder = &data[full_blocks * block_align..];
    let partial_samples = if remainder.len() >= header {
        let groups = (remainder.len() - header) / (4 * channels);
        Some((1 + 8 * groups).min(samples_per_block))
    } else {
        None
    };
    let mut frames = match full_blocks.checked_mul(samples_per_block) {
        Some(v) => v,
        None => return Ok(None),
    };
    if let Some(samples) = partial_samples {
        match frames.checked_add(samples) {
            Some(v) => frames = v,
            None => return Ok(None),
        }
    }
    if frames == 0 {
        return Ok(None);
    }
    let Some(total) = frames.checked_mul(channels) else {
        return Ok(None);
    };
    ensure_source_room(0, total, channels)?;
    let mut out = Vec::with_capacity(initial_sample_capacity(total));
    let mut pred = vec![0i32; channels];
    let mut idx = vec![0i32; channels];
    let mut decode_block = |block: &[u8], samples: usize| -> Result<(), ()> {
        for ch in 0..channels {
            let h = ch * 4;
            pred[ch] = i16::from_le_bytes(block[h..h + 2].try_into().map_err(|_| ())?) as i32;
            // ffmpeg's adpcm_ima_wav reads the step index as a 16-bit LE word (the u8 step
            // plus the pad byte) and rejects anything above 88.
            let i = u16::from_le_bytes([block[h + 2], block[h + 3]]) as i32;
            if i > 88 {
                return Err(());
            }
            idx[ch] = i;
        }
        let base = out.len();
        out.resize(base + samples * channels, 0);
        for ch in 0..channels {
            out[base + ch] = pred[ch] as i16;
        }
        let payload = &block[header..];
        let mut nib_at = 0usize;
        let mut s = 1usize;
        while s < samples {
            let take = (samples - s).min(8);
            for ch in 0..channels {
                for j in 0..take {
                    let byte = *payload.get(nib_at / 2).ok_or(())?;
                    let nibble = (if nib_at.is_multiple_of(2) {
                        byte & 0x0f
                    } else {
                        byte >> 4
                    }) as i32;
                    nib_at += 1;
                    let step = IMA_STEP_TABLE[idx[ch] as usize];
                    let diff = ((2 * (nibble & 7) + 1) * step) / 8;
                    pred[ch] += if nibble & 8 != 0 { -diff } else { diff };
                    pred[ch] = pred[ch].clamp(-32768, 32767);
                    idx[ch] = (idx[ch] + IMA_INDEX_TABLE[nibble as usize]).clamp(0, 88);
                    out[base + (s + j) * channels + ch] = pred[ch] as i16;
                }
            }
            s += take;
        }
        Ok(())
    };
    // ffmpeg stops at the first block with an invalid step index, keeps the samples of the
    // complete blocks before it and ignores later blocks.
    let mut stopped = false;
    for block in data[..full_blocks * block_align].chunks_exact(block_align) {
        if decode_block(block, samples_per_block).is_err() {
            stopped = true;
            break;
        }
    }
    if !stopped {
        if let Some(samples) = partial_samples {
            let _ = decode_block(remainder, samples);
        }
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

/// One channel's MS ADPCM state: selected coefficient pair, delta, and the previous two
/// clamped outputs. Mirrors ffmpeg's `adpcm_ms_expand_nibble` arithmetic (division by 64 with
/// the /4 coefficient table, truncating toward zero).
struct MsAdpcmState {
    predictor: usize,
    delta: i32,
    sample1: i32,
    sample2: i32,
}

impl MsAdpcmState {
    fn expand(&mut self, nibble: u8) -> i16 {
        // ffmpeg's tables (libsndfile's divided by 4): {c1, c2} pairs for predictors 0..=6.
        const COEFF1: [i32; 7] = [64, 128, 0, 48, 60, 115, 98];
        const COEFF2: [i32; 7] = [0, -64, 0, 16, 0, -52, -58];
        const ADAPT: [i32; 16] = [
            230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230,
        ];
        let base =
            (self.sample1 * COEFF1[self.predictor] + self.sample2 * COEFF2[self.predictor]) / 64;
        let signed = if nibble & 8 != 0 {
            i32::from(nibble) - 16
        } else {
            i32::from(nibble)
        };
        let predictor = base + signed * self.delta;
        self.sample2 = self.sample1;
        self.sample1 = predictor.clamp(-32768, 32767);
        let delta = (ADAPT[usize::from(nibble)] * self.delta) >> 8;
        self.delta = delta.clamp(16, i32::MAX / 768);
        self.sample1 as i16
    }
}

/// Decode MS ADPCM blocks (WAVE_FORMAT_ADPCM, tag 2) to interleaved 16-bit PCM the way
/// ffmpeg's `adpcm_ms` decoder does. Mono and stereo are the standard WAV layouts: each block
/// starts with a per-channel header (predictor index byte, then field-major delta/sample1/sample2
/// i16 arrays) whose sample2 and sample1 are emitted first; mono payload bytes carry two nibbles
/// high-then-low for the one channel, stereo bytes carry one high nibble per channel (ch0 high,
/// ch1 low). `data` holds whole `block_align`-byte blocks plus an optional trailing partial block:
/// a remainder at least `7*channels` bytes long is decoded as ffmpeg does (header samples plus
/// every available payload byte), while a remainder shorter than the header is dropped.
fn ms_adpcm_to_i16(
    data: &[u8],
    channels: usize,
    block_align: usize,
) -> Result<Option<Vec<i16>>, AudioError> {
    if !(1..=2).contains(&channels) {
        return Ok(None);
    }
    let header = 7 * channels;
    if block_align < header || block_align <= 6 * channels {
        return Ok(None);
    }
    // Frames per channel in a block, matching ffmpeg's `nb_samples = (block_align - 6*ch)*2/ch`.
    let frames_per_block = (block_align - 6 * channels) * 2 / channels;
    let full_blocks = data.len() / block_align;
    let remainder = &data[full_blocks * block_align..];
    let partial_frames = if remainder.len() >= header {
        let payload = remainder.len() - header;
        Some(if channels == 1 {
            2 + 2 * payload
        } else {
            2 + payload
        })
    } else {
        None
    };
    let mut frames = match full_blocks.checked_mul(frames_per_block) {
        Some(v) => v,
        None => return Ok(None),
    };
    if let Some(extra) = partial_frames {
        match frames.checked_add(extra) {
            Some(v) => frames = v,
            None => return Ok(None),
        }
    }
    if frames == 0 {
        return Ok(None);
    }
    let Some(total) = frames.checked_mul(channels) else {
        return Ok(None);
    };
    ensure_source_room(0, total, channels)?;
    let mut out = Vec::with_capacity(initial_sample_capacity(total));
    let mut decode_block = |block: &[u8]| -> Option<()> {
        let pred: [usize; 2] = if channels == 2 {
            [block[0] as usize, block[1] as usize]
        } else {
            [block[0] as usize, 0]
        };
        if pred.iter().take(channels).any(|&p| p > 6) {
            return None;
        }
        let delta_at = channels;
        let s1_at = delta_at + 2 * channels;
        let s2_at = s1_at + 2 * channels;
        let read_i16 = |at: usize| -> Option<i32> {
            Some(i16::from_le_bytes(block[at..at + 2].try_into().ok()?) as i32)
        };
        let mut state = [
            MsAdpcmState {
                predictor: pred[0],
                delta: read_i16(delta_at)?,
                sample1: read_i16(s1_at)?,
                sample2: read_i16(s2_at)?,
            },
            MsAdpcmState {
                predictor: pred[1],
                delta: if channels == 2 {
                    read_i16(delta_at + 2)?
                } else {
                    0
                },
                sample1: if channels == 2 {
                    read_i16(s1_at + 2)?
                } else {
                    0
                },
                sample2: if channels == 2 {
                    read_i16(s2_at + 2)?
                } else {
                    0
                },
            },
        ];
        for s in state.iter().take(channels) {
            out.push(s.sample2 as i16);
        }
        for s in state.iter().take(channels) {
            out.push(s.sample1 as i16);
        }
        let payload = &block[header..];
        if channels == 1 {
            for &byte in payload {
                out.push(state[0].expand(byte >> 4));
                out.push(state[0].expand(byte & 0x0f));
            }
        } else {
            for &byte in payload {
                out.push(state[0].expand(byte >> 4));
                out.push(state[1].expand(byte & 0x0f));
            }
        }
        Some(())
    };
    for block in data[..full_blocks * block_align].chunks_exact(block_align) {
        if decode_block(block).is_none() {
            return Ok(None);
        }
    }
    if partial_frames.is_some() && decode_block(remainder).is_none() {
        return Ok(None);
    }
    Ok(Some(out))
}

/// 80-bit IEEE 754 extended sample rate from an AIFF `COMM` chunk, converted with ffmpeg
/// 6.1.1's exact integer arithmetic (`aiffdec.c`): `exp = raw16 - 16383 - 63`, round half up on
/// the 64-bit mantissa with wrapping 64-bit add (so e.g. 1.5 rounds through an overflow to 0 and
/// is refused), then truncate to a positive signed 32-bit sample rate (2^31..=2^32 refused,
/// values above can wrap back positive). `None` for zero, negative or out-of-range rates.
fn extended80_to_u32(bytes: &[u8]) -> Option<u32> {
    let raw_exp = u16::from_be_bytes([bytes[0], bytes[1]]) as i32;
    let exp = raw_exp - 16383 - 63;
    let mant = u64::from_be_bytes(bytes[2..10].try_into().ok()?);
    if !(-63..=63).contains(&exp) {
        return None;
    }
    let value = if exp >= 0 {
        mant << exp as u32
    } else {
        let shift = (-exp) as u32;
        mant.wrapping_add(1u64 << (shift - 1)) >> shift
    };
    let rate = value as i32;
    if rate <= 0 {
        None
    } else {
        Some(rate as u32)
    }
}

/// Signed integer PCM bytes to f32, interleaved, scaled by 2^(bits-1). AIFF stores a sample in
/// ceil(bits/8) bytes, MSB-justified (the low bits of the last byte are padding), so a 12-bit
/// sample in two bytes decodes like the signed 16-bit value the bytes hold (ffmpeg, libsndfile).
fn aiff_pcm_to_f32(
    bytes: &[u8],
    count: usize,
    channels: usize,
    bits: u16,
    big_endian: bool,
) -> Result<Vec<f32>, AudioError> {
    // ffmpeg maps a declared width <= 8 bits (including 0) to PCM_S8, an 8-bit container.
    let bits = bits.max(8);
    if bits > 32 {
        return Err(AudioError::Unsupported(format!(
            "unsupported AIFF sample width: {bits} bits"
        )));
    }
    let width = (bits as usize).div_ceil(8);
    let bits = (width * 8) as u32;
    let scale = 2f32.powi(bits as i32 - 1);
    ensure_source_room(0, count, channels)?;
    let mut out = Vec::with_capacity(initial_sample_capacity(count));
    for chunk in bytes.chunks_exact(width).take(count) {
        let raw = if big_endian {
            chunk.iter().fold(0u32, |acc, &b| (acc << 8) | u32::from(b))
        } else {
            chunk
                .iter()
                .rev()
                .fold(0u32, |acc, &b| (acc << 8) | u32::from(b))
        };
        let signed = ((raw << (32 - bits)) as i32) >> (32 - bits);
        out.push(signed as f32 / scale);
    }
    Ok(out)
}

/// Decode an AIFF or AIFC file (big-endian IFF chunks): `COMM` (channels, bits, 80-bit
/// sample rate, and for AIFC the compression type) plus `SSND` (offset, block size, samples).
/// Follows ffmpeg 6.1.1's `aiff_read_header`: the FORM size bounds the chunk walk (at least 4),
/// fixed header reads past the physical end are zero-filled (a QDM2/QDMC `wave` extradata
/// chunk that runs past EOF is refused, as ff_get_extradata fails on a short read), a COMM
/// declaring fewer than 18 bytes is invalid,
/// an AIFC COMM with no 4CC (or a non-AIFF-C FVER version) is bits-based PCM, an FVER consumes
/// only its four version bytes, a zero tag after COMM and SSND ends the walk, a `wave` chunk over
/// 1 GiB and a CHAN under 12 bytes are invalid, the SSND length and offset decide the frame count
/// (COMM's frame field is ignored), and a file with a valid COMM but no usable SSND data decodes
/// as zero frames. Integer PCM widths 0..=32 bits use the
/// ceil(bits/8)-byte MSB-justified container, except the fixed-width AIFC tags `sowt` (16-bit LE),
/// `in24` (24-bit BE), `in32` (32-bit BE), `raw ` (8-bit unsigned), `fl32`/`fl64` and G.711
/// μ-law/A-law. Other compression types are `Unsupported`.
pub fn decode_aiff(bytes: &[u8]) -> Result<Audio, AudioError> {
    let not_aiff = || {
        AudioError::Decode(
            "not a readable AIFF file: its content is not AIFF audio, or it is truncated or damaged"
                .to_string(),
        )
    };
    // ffmpeg and symphonia's probe skip a leading ID3v2 tag (some taggers prepend one).
    let bytes = &bytes[skip_id3v2(bytes)..];
    if bytes.len() < 12 || &bytes[0..4] != b"FORM" {
        return Err(not_aiff());
    }
    let aifc = match &bytes[8..12] {
        b"AIFF" => false,
        b"AIFC" => true,
        _ => return Err(not_aiff()),
    };
    let be_u32 = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let form_size = be_u32(4);
    // ffmpeg's probe refuses a FORM size below 4 (the container type alone).
    if form_size < 4 {
        return Err(not_aiff());
    }
    const AIFF_C_VERSION1: u32 = 0xA2805140;
    let mut remaining = form_size as i64 - 4;
    // ffmpeg keeps AIFF_C_VERSION1 for AIFC files unless an FVER chunk says otherwise; a
    // non-AIFF-C version makes get_aiff_header ignore the compression tag (bits-based PCM).
    let mut version = if aifc { AIFF_C_VERSION1 } else { 0 };
    let (mut comm_ok, mut channels, mut bits, mut rate) = (false, 0u16, 0u16, 0u32);
    let mut compression = *b"none";
    let mut ssnd: Option<(i64, i64)> = None;
    // QCELP block align from the last `wave` chunk seen after COMM (a wave chunk before
    // COMM is ignored by ffmpeg because the codec is not QCELP yet); default full rate.
    let mut qcelp_block_align = 35usize;
    // QDMC/QDM2: the last `wave` chunk is the decoder extradata; the first time it is
    // seen after COMM and the codec's block_align is still 0, bytes 44..48 set block_align.
    let mut qdmc_extradata: Option<Vec<u8>> = None;
    let mut qdmc_block_align = 0usize;
    let mut ssnd_pad_end_past_eof = false;
    let mut at = 12usize;
    while remaining > 0 {
        if at + 8 > bytes.len() {
            // ffmpeg's avio_skip past EOF leaves eof_reached set; the generic odd-size pad
            // skip does not clear it either, so the next get_tag returns EIO instead of the
            // zero-tag got_sound path.
            if ssnd_pad_end_past_eof {
                return Err(not_aiff());
            }
            // ffmpeg's get_tag hits EOF here; it keeps the sound it has only when SSND was
            // already seen and COMM supplied a block align, otherwise the file is unreadable.
            if ssnd.is_some() && comm_ok {
                break;
            }
            return Err(not_aiff());
        }
        let id = &bytes[at..at + 4];
        let size = be_u32(at + 4);
        let body = at + 8;
        remaining -= 8 + size as i64;
        if size & 1 != 0 {
            remaining -= 1;
        }
        // Chunks are padded to an even length. Stop on a size that cannot advance.
        let mut next = body
            .saturating_add(size as usize)
            .saturating_add((size as usize) & 1);
        match id {
            b"COMM" => {
                // ffmpeg rounds an odd COMM size up before its minimum-size check.
                let size_eff = size as u64 + (size as u64 & 1);
                if size_eff < 18 {
                    return Err(not_aiff());
                }
                // avio_rb* zero-fills past the physical end of the file.
                let mut buf = [0u8; 22];
                let avail = bytes.len().saturating_sub(body).min(buf.len());
                buf[..avail].copy_from_slice(&bytes[body..body + avail]);
                channels = u16::from_be_bytes([buf[0], buf[1]]);
                bits = u16::from_be_bytes([buf[6], buf[7]]);
                rate = extended80_to_u32(&buf[8..18]).ok_or_else(|| {
                    AudioError::Decode(
                        "not a readable AIFF file: the sample rate is invalid".to_string(),
                    )
                })?;
                // Only an AIFF-C v1 COMM of at least 22 bytes carries a compression tag; a
                // shorter one falls back to bits-based PCM like plain AIFF. ffmpeg's codec-tag
                // lookup is ASCII case-insensitive, so fold the tag to lower case.
                compression = if size_eff >= 22 && version == AIFF_C_VERSION1 {
                    let mut tag: [u8; 4] = buf[18..22].try_into().unwrap();
                    tag.make_ascii_lowercase();
                    tag
                } else {
                    *b"none"
                };
                comm_ok = true;
                if ssnd.is_some() {
                    break;
                }
                // ffmpeg 6.1.1's get_aiff_header rounds an odd COMM size up and skips the
                // rounded remainder itself, then the chunk loop skips the odd-size pad byte
                // again: the walk lands one byte past the next chunk, so an SSND after an odd
                // COMM is never found (0 frames, not an error; fixed in later ffmpeg).
                if size & 1 != 0 {
                    next = next.saturating_add(1);
                }
            }
            b"FVER" => {
                let mut buf = [0u8; 4];
                let avail = bytes.len().saturating_sub(body).min(4);
                buf[..avail].copy_from_slice(&bytes[body..body + avail]);
                version = u32::from_be_bytes(buf);
                // ffmpeg reads the version dword and leaves the rest of the declared chunk
                // unread (only the generic odd-size pad byte is skipped).
                next = body.saturating_add(4).saturating_add((size as usize) & 1);
            }
            b"wave" => {
                // ffmpeg rejects a wave chunk larger than 1 GiB before reading it.
                if size as u64 > (1u64 << 30) {
                    return Err(not_aiff());
                }
                if comm_ok && &compression == b"qclp" {
                    let half = size >= 25 && bytes.get(body + 24).copied().unwrap_or(0) == b'H';
                    qcelp_block_align = if half { 17 } else { 35 };
                }
                if comm_ok && matches!(&compression, b"qdmc" | b"qdm2") {
                    // ff_get_extradata reads the whole declared chunk; a file that ends
                    // inside it is refused ("Failed to read extradata of size N").
                    if size as usize > bytes.len().saturating_sub(body) {
                        return Err(not_aiff());
                    }
                    let extra = bytes[body..body + size as usize].to_vec();
                    if size >= 48 && qdmc_block_align == 0 {
                        qdmc_block_align =
                            u32::from_be_bytes(extra[44..48].try_into().unwrap()) as usize;
                    }
                    qdmc_extradata = Some(extra);
                }
            }
            b"CHAN" => {
                // ffmpeg validates the 12-byte channel-layout header; smaller chunks are
                // invalid. A description list that does not fit is left unread (the walk
                // resumes right after the header) and a descriptor running past EOF errors.
                if size < 12 {
                    return Err(not_aiff());
                }
                let mut buf = [0u8; 12];
                let avail = bytes.len().saturating_sub(body).min(12);
                buf[..avail].copy_from_slice(&bytes[body..body + avail]);
                let num_descr = u32::from_be_bytes(buf[8..12].try_into().unwrap());
                if (size as u64) < 12 + num_descr as u64 * 20 {
                    next = body.saturating_add(12).saturating_add((size as usize) & 1);
                } else {
                    let mut eof = false;
                    for i in 0..num_descr as u64 {
                        if eof {
                            return Err(not_aiff());
                        }
                        if (body as u64 + 12 + (i + 1) * 20) > bytes.len() as u64 {
                            eof = true;
                        }
                    }
                }
            }
            b"SSND" => {
                // ffmpeg rejects an SSND chunk smaller than its 8-byte offset/blocksize header.
                if size < 8 {
                    return Err(not_aiff());
                }
                let mut buf = [0u8; 8];
                let avail = bytes.len().saturating_sub(body).min(8);
                buf[..avail].copy_from_slice(&bytes[body..body + avail]);
                let offset = u32::from_be_bytes(buf[0..4].try_into().unwrap()) as i64;
                let end = body as i64 + size as i64;
                let start = body as i64 + 8 + offset;
                ssnd = Some((start, end));
                ssnd_pad_end_past_eof = end + (size & 1) as i64 > bytes.len() as i64;
            }
            // ffmpeg stops its chunk walk at a zero tag once SSND and COMM have both supplied
            // a sound offset and a block align; otherwise the default skip applies.
            b"\x00\x00\x00\x00" if ssnd.is_some() && comm_ok && channels != 0 => break,
            _ => {}
        }
        if next <= at {
            break;
        }
        at = next;
    }
    // ffmpeg's aiffdec takes no channels from COMM for QDMC/QDM2 (the wave extradata
    // supplies them); a COMM channels=0 with valid extradata still decodes.
    let qdm_channels_from_extradata = matches!(&compression, b"qdmc" | b"qdm2");
    if rate == 0 || (channels == 0 && !qdm_channels_from_extradata) {
        return Err(AudioError::Decode(
            "not a readable AIFF file: the header declares 0 Hz or 0 channels".to_string(),
        ));
    }
    check_sample_rate(rate)?;
    if !comm_ok {
        return Err(AudioError::Decode(
            "not a readable AIFF file: the SSND audio chunk is missing".to_string(),
        ));
    }
    let (start, end) = ssnd.unwrap_or((0, 0));
    let audio: &[u8] = if start >= end || start >= bytes.len() as i64 {
        &[]
    } else {
        let s = start as usize;
        let e = end.min(bytes.len() as i64) as usize;
        &bytes[s..e.max(s)]
    };
    let channels_usize = channels as usize;
    if &compression == b"ima4" {
        let samples = aiff_ima4_to_f32(audio, channels_usize)?;
        return Ok(Audio {
            samples,
            channels,
            sample_rate: rate,
        });
    }
    if &compression == b"adp4" {
        let samples = aiff_adp4_to_f32(audio, channels_usize)?;
        return Ok(Audio {
            samples,
            channels,
            sample_rate: rate,
        });
    }
    if matches!(&compression, b"cbd2" | b"sdx2") {
        let samples = aiff_dpcm_to_f32(audio, channels_usize, &compression)?;
        return Ok(Audio {
            samples,
            channels,
            sample_rate: rate,
        });
    }
    if matches!(&compression, b"mac3" | b"mac6") {
        let samples = aiff_mace_to_f32(audio, channels_usize, &compression == b"mac3")?;
        return Ok(Audio {
            samples,
            channels,
            sample_rate: rate,
        });
    }
    if &compression == b"g722" {
        return Ok(Audio {
            samples: aiff_g722_to_f32(audio)?,
            channels: 1,
            sample_rate: rate,
        });
    }
    if &compression == b"g726" {
        let samples = aiff_g726_to_f32(audio, channels_usize)?;
        return Ok(Audio {
            samples,
            channels,
            sample_rate: rate,
        });
    }
    if &compression == b"gsm " {
        return Ok(Audio {
            samples: aiff_gsm_to_f32(audio)?,
            channels: 1,
            sample_rate: rate,
        });
    }
    if &compression == b"qclp" {
        // aiffdec: a `wave` chunk's 25th byte selects half rate (17-byte frames) when 'H';
        // otherwise full rate (35 bytes). The decoder always emits 160 mono samples per packet.
        return Ok(Audio {
            samples: qcelp::decode_qcelp(audio, qcelp_block_align)?,
            channels: 1,
            sample_rate: rate,
        });
    }
    if &compression == b"qdmc" {
        let extra = qdmc_extradata.ok_or_else(|| {
            AudioError::Decode(
                "not a readable AIFF file: QDMC needs a wave chunk with block_align".to_string(),
            )
        })?;
        if qdmc_block_align == 0 {
            return Err(AudioError::Decode(
                "not a readable AIFF file: QDMC has no valid block_align".to_string(),
            ));
        }
        let decoded = qdmc::decode_qdmc(audio, &extra, qdmc_block_align)?;
        let samples = decoded
            .samples
            .iter()
            .map(|&s| s as f32 / 32768.0)
            .collect();
        return Ok(Audio {
            samples,
            channels: decoded.channels,
            sample_rate: decoded.sample_rate,
        });
    }
    if &compression == b"qdm2" {
        let extra = qdmc_extradata.ok_or_else(|| {
            AudioError::Decode(
                "not a readable AIFF file: QDM2 needs a wave chunk with block_align".to_string(),
            )
        })?;
        if qdmc_block_align == 0 {
            return Err(AudioError::Decode(
                "not a readable AIFF file: QDM2 has no valid block_align".to_string(),
            ));
        }
        let decoded = qdm2::decode_qdm2(audio, &extra, qdmc_block_align)?;
        let samples = decoded
            .samples
            .iter()
            .map(|&s| s as f32 / 32768.0)
            .collect();
        return Ok(Audio {
            samples,
            channels: decoded.channels,
            sample_rate: decoded.sample_rate,
        });
    }
    let is_float = matches!(&compression, b"fl32" | b"fl64");
    let is_companded = matches!(&compression, b"ulaw" | b"alaw");
    let is_unsigned8 = matches!(&compression, b"raw ");
    let is_bits_based = matches!(&compression, b"none" | b"twos");
    if !(is_float
        || is_companded
        || is_unsigned8
        || is_bits_based
        || matches!(&compression, b"sowt" | b"in24" | b"in32"))
    {
        return Err(AudioError::Unsupported(format!(
            "unsupported AIFF compression '{}'",
            String::from_utf8_lossy(&compression)
        )));
    }
    let width = if is_float {
        match &compression {
            b"fl32" => 4,
            _ => 8,
        }
    } else if is_companded || is_unsigned8 {
        1
    } else if matches!(&compression, b"sowt") {
        2
    } else if matches!(&compression, b"in24") {
        3
    } else if matches!(&compression, b"in32") {
        4
    } else {
        let coded = bits.max(8);
        if coded > 32 {
            return Err(AudioError::Unsupported(format!(
                "unsupported AIFF sample width: {bits} bits"
            )));
        }
        (coded as usize).div_ceil(8)
    };
    let frame_bytes = channels_usize.saturating_mul(width);
    if frame_bytes == 0 {
        return Err(not_aiff());
    }
    // The SSND chunk length decides the frame count, not COMM's frame field (a stale smaller
    // COMM count does not truncate: ffmpeg and libsndfile both decode the whole SSND data).
    let frames = audio.len() / frame_bytes;
    // ffmpeg's PCM decoder errors when its first packet is shorter than one frame (a single
    // stray byte with a stereo 8-bit or mono 16-bit frame); leftover after complete frames is
    // dropped like other containers.
    if frames == 0 && !audio.is_empty() {
        return Err(AudioError::Decode(
            "not a readable AIFF file: the audio data is shorter than one frame".to_string(),
        ));
    }
    let count = frames.saturating_mul(channels_usize);
    ensure_source_room(0, count, channels_usize)?;
    let samples = if is_float {
        let mut out = Vec::with_capacity(initial_sample_capacity(count));
        if width == 4 {
            for chunk in audio.chunks_exact(4).take(count) {
                out.push(f32::from_be_bytes(chunk.try_into().unwrap()));
            }
        } else {
            for chunk in audio.chunks_exact(8).take(count) {
                out.push(f64::from_be_bytes(chunk.try_into().unwrap()) as f32);
            }
        }
        out
    } else if is_companded {
        let expand = if &compression == b"ulaw" {
            mulaw_to_i16
        } else {
            alaw_to_i16
        };
        audio
            .iter()
            .take(count)
            .map(|&b| expand(b) as f32 / 32768.0)
            .collect()
    } else if is_unsigned8 {
        // AIFC `raw ` stores 8-bit unsigned PCM (ffmpeg's pcm_u8), as WAV 8-bit does.
        audio
            .iter()
            .take(count)
            .map(|&b| (b as f32 - 128.0) / 128.0)
            .collect()
    } else if matches!(&compression, b"sowt") {
        aiff_pcm_to_f32(audio, count, channels_usize, 16, false)?
    } else if matches!(&compression, b"in24") {
        aiff_pcm_to_f32(audio, count, channels_usize, 24, true)?
    } else if matches!(&compression, b"in32") {
        aiff_pcm_to_f32(audio, count, channels_usize, 32, true)?
    } else {
        aiff_pcm_to_f32(audio, count, channels_usize, bits, true)?
    };
    Ok(Audio {
        samples,
        channels,
        sample_rate: rate,
    })
}

/// Decode an AIFF/AIFC file from disk.
pub fn read_aiff(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let bytes = std::fs::read(path)?;
    decode_aiff(&bytes)
}

/// Wave64 (`.w64`) GUIDs: the first four bytes are an ASCII tag, the rest is shared.
const W64_RIFF: [u8; 16] = [
    b'r', b'i', b'f', b'f', 0x2e, 0x91, 0xcf, 0x11, 0xa5, 0xd6, 0x28, 0xdb, 0x04, 0xc1, 0x00, 0x00,
];
const W64_WAVE: [u8; 16] = [
    b'w', b'a', b'v', b'e', 0xf3, 0xac, 0xd3, 0x11, 0x8c, 0xd1, 0x00, 0xc0, 0x4f, 0x8e, 0xdb, 0x8a,
];
const W64_FMT: [u8; 16] = [
    b'f', b'm', b't', b' ', 0xf3, 0xac, 0xd3, 0x11, 0x8c, 0xd1, 0x00, 0xc0, 0x4f, 0x8e, 0xdb, 0x8a,
];
const W64_FACT: [u8; 16] = [
    b'f', b'a', b'c', b't', 0xf3, 0xac, 0xd3, 0x11, 0x8c, 0xd1, 0x00, 0xc0, 0x4f, 0x8e, 0xdb, 0x8a,
];
const W64_DATA: [u8; 16] = [
    b'd', b'a', b't', b'a', 0xf3, 0xac, 0xd3, 0x11, 0x8c, 0xd1, 0x00, 0xc0, 0x4f, 0x8e, 0xdb, 0x8a,
];

/// Convert a Wave64 file (16-byte GUID chunk ids, u64 sizes that include the 24-byte chunk header,
/// 8-byte chunk alignment) into the RIFF/WAVE bytes `rebuild_wav` already normalizes, so every
/// layout the WAV path reads (WAVEFORMATEX, floats, G.711, ADPCM, cut `data`) works the same here.
/// Follows ffmpeg 6.1.1's `w64_read_header`/`wav_read_packet`: the chunk walk uses ffmpeg's exact
/// advances (a `data` chunk skips its body without aligning, a `fmt ` chunk reads 16 bytes for a
/// 15/17-byte body, so odd sizes misalign the walk), keeps the last `data` chunk seen in the
/// header, and after its end scans for a later `data` GUID the way `find_guid` does (a chunk of
/// size <= 24 leaves the stream after its header, which ffmpeg's reader retries once after the
/// probe pass when the first pass ended within ffmpeg's 5 s / 5 MB probe limits).
/// `None` when the bytes are not Wave64, a chunk size cannot fit, or there is no `fmt `/`data`;
/// `Err` when [`rebuild_wav`] refuses an expansion past `MAX_SOURCE_SAMPLES`.
fn rebuild_w64(bytes: &[u8]) -> Result<Option<Vec<u8>>, AudioError> {
    let mut limit_error: Option<AudioError> = None;
    let built = (|| -> Option<Vec<u8>> {
        if bytes.len() < 40 || bytes[0..16] != W64_RIFF || bytes[24..40] != W64_WAVE {
            return None;
        }
        // ffmpeg 6.1.1 rejects a Wave64 whose top-level riff size is below the 72-byte
        // header-plus-first-chunk-header minimum; larger values (even past EOF) are ignored.
        if u64::from_le_bytes(bytes[16..24].try_into().ok()?) < 16 + 8 + 16 + 8 + 16 + 8 {
            return None;
        }
        let len = bytes.len() as i64;
        let mut fmt: Option<Vec<u8>> = None;
        let mut data_ofs: Option<usize> = None;
        let mut data_end: i64 = 0;
        let mut pos: i64 = 40;
        while pos < len {
            // ffmpeg: avio_read(pb, guid, 16) != 16 breaks the walk.
            if pos + 16 > len {
                break;
            }
            let h = pos as usize;
            let guid = &bytes[h..h + 16];
            let mut sbuf = [0u8; 8];
            let take = (bytes.len().saturating_sub(h + 16)).min(8);
            sbuf[..take].copy_from_slice(&bytes[h + 16..h + 16 + take]);
            let size = u64::from_le_bytes(sbuf);
            // ffmpeg: size <= 24 || INT64_MAX - size < tell; keeps earlier data once seen.
            if size <= 24
                || size > i64::MAX as u64 - 8
                || (i64::MAX as i128 - size as i128) < pos as i128 + 24
            {
                if data_ofs.is_some() {
                    break;
                }
                return None;
            }
            let body_start = pos + 24;
            let bs = body_start as usize;
            if guid == W64_FMT {
                // ffmpeg passes `size - 24` to ff_get_wav_header's `int size`, so the declared
                // body size is truncated to 32 bits: a file with high bits set (or a body beyond
                // 2 GiB) reads the low word, and a negative/under-14 value rejects the file.
                let body_size = (size - 24) as u32 as i32;
                // ff_get_wav_header: sizes below 14 reject the file; 14 reads 14 bytes (bits
                // default to 8); 15..=17 read a 16-bit bits field (crossing the pad byte for 15,
                // ignoring the extra body byte for 17); larger bodies are consumed in full.
                if body_size < 14 {
                    return None;
                }
                let body_size = body_size as u64;
                let consumed: u64 = match body_size {
                    14 => 14,
                    15..=17 => 16,
                    _ => body_size,
                };
                // ffmpeg's w64_read_header calls ff_get_wav_header for every `fmt ` chunk,
                // overwriting the stream header, so the last fmt chunk wins.
                // For a 15-byte body ffmpeg's avio_rl16 reads the pad byte as the high byte
                // of wBitsPerSample; hand rebuild_wav the same 16 bytes.
                let want = if body_size == 15 {
                    16
                } else {
                    usize::try_from(body_size).ok()?
                };
                let avail = bytes.len().saturating_sub(bs).min(want);
                // ffmpeg zero-fills the fixed header reads past EOF, but a body that declares
                // extradata past the file's end fails with "Failed to read extradata" instead of
                // allocating the declared size (a corrupted chunk could ask for GiB).
                if want > 16 && avail < want {
                    return None;
                }
                let mut f = Vec::with_capacity(avail);
                if avail > 0 {
                    f.extend_from_slice(&bytes[bs..bs + avail]);
                }
                f.resize(want, 0);
                fmt = Some(f);
                let aligned = (size + 7) & !7;
                pos = body_start + consumed as i64 + (aligned - size) as i64;
            } else if guid == W64_FACT {
                pos += ((size + 7) & !7) as i64;
            } else if guid == W64_DATA {
                data_end = body_start + (size - 24) as i64;
                data_ofs = Some(bs);
                // ffmpeg skips `size - 24` bytes for data without aligning to 8.
                pos = body_start + (size - 24) as i64;
            } else {
                // summarylist and unknown chunks skip to the next 8-byte boundary.
                pos += ((size + 7) & !7) as i64;
            }
        }
        let start = data_ofs?;
        if start > bytes.len() {
            return None;
        }

        // Parse the fmt fields the packet reader needs (block_align, rate) the way
        // w64_read_header adjusts block_align.
        let fmt_ref = fmt.as_deref()?;
        let (rate, mut block_align, bits) = if fmt_ref.len() >= 16 {
            (
                u32::from_le_bytes(fmt_ref[4..8].try_into().ok()?),
                u16::from_le_bytes(fmt_ref[12..14].try_into().ok()?) as usize,
                u16::from_le_bytes(fmt_ref[14..16].try_into().ok()?) as usize,
            )
        } else if fmt_ref.len() == 14 {
            (
                u32::from_le_bytes(fmt_ref[4..8].try_into().ok()?),
                u16::from_le_bytes(fmt_ref[12..14].try_into().ok()?) as usize,
                8,
            )
        } else {
            (0, 0, 0)
        };
        let channels = if fmt_ref.len() >= 4 {
            u16::from_le_bytes(fmt_ref[2..4].try_into().ok()?) as usize
        } else {
            0
        };
        if block_align != 0 {
            let min_align = bits.div_ceil(8).saturating_mul(channels);
            block_align = block_align.max(min_align);
        }
        let mut step = 4096usize;
        if block_align > 1 {
            if step < block_align {
                step = block_align;
            }
            step = (step / block_align) * block_align;
        }
        if step == 0 {
            step = 4096;
        }

        // Emulate wav_read_packet's read loop and its find_guid resumption after `data` ends.
        let mut pos = start as i64;
        let mut dend = data_end;
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let next_packet = |pos: &mut i64, dend: &mut i64| -> Option<(usize, usize)> {
            loop {
                let left = *dend - *pos;
                if left <= 0 {
                    loop {
                        if *pos >= len {
                            return None;
                        }
                        let g0 = *pos as usize;
                        let gavail = (bytes.len().saturating_sub(g0)).min(16);
                        let mut guid = [0u8; 16];
                        guid[..gavail].copy_from_slice(&bytes[g0..g0 + gavail]);
                        *pos += gavail as i64;
                        let s0 = (*pos).clamp(0, len) as usize;
                        let savail = bytes.len().saturating_sub(s0).min(8);
                        let mut sbuf = [0u8; 8];
                        sbuf[..savail].copy_from_slice(&bytes[s0..s0 + savail]);
                        *pos += savail as i64;
                        let size = u64::from_le_bytes(sbuf);
                        if size <= 24 || size > i64::MAX as u64 - 8 {
                            return None;
                        }
                        if gavail == 16 && guid == W64_DATA {
                            let l = (size - 24) as i64;
                            if (i64::MAX as i128 - l as i128) < *pos as i128 {
                                return None;
                            }
                            *dend = *pos + l;
                            break;
                        }
                        let skip = (((size + 7) & !7) - 24) as i64;
                        let np = *pos as i128 + skip as i128;
                        if np >= len as i128 {
                            *pos = len;
                            return None;
                        }
                        *pos = np as i64;
                    }
                    continue;
                }
                if *pos >= len {
                    return None;
                }
                let want = (step as i64).min(left).max(1) as usize;
                let avail = bytes.len().saturating_sub(*pos as usize).min(want);
                if avail == 0 {
                    return None;
                }
                let s = *pos as usize;
                *pos += avail as i64;
                return Some((s, s + avail));
            }
        };
        // First pass: ffmpeg's find_stream_info reads until EOF unless its 5 s / 5 MB probe
        // limits stop it first. When it reaches EOF, the decode pass replays buffered packets
        // and calls read_packet once more from the position the failed find_guid left.
        while let Some(r) = next_packet(&mut pos, &mut dend) {
            ranges.push(r);
        }
        let pass1_bytes: usize = ranges.iter().map(|&(a, b)| b - a).sum();
        let probe_exhausted = if rate != 0 && block_align != 0 {
            let frames = (pass1_bytes / block_align) as u128;
            frames * 1_000_000 >= 5_000_000u128 * rate as u128
        } else {
            false
        } || pass1_bytes >= 5_000_000;
        if !probe_exhausted {
            while let Some(r) = next_packet(&mut pos, &mut dend) {
                ranges.push(r);
            }
        }

        // ffmpeg's packet reader hands each packet to the PCM decoder separately; a partial
        // trailing frame in a packet is dropped rather than joined with the next packet.
        let raw_tag = fmt_ref
            .get(0..2)
            .and_then(|b| <[u8; 2]>::try_from(b).ok())
            .map(u16::from_le_bytes);
        let mut canon_fmt = fmt_ref.to_vec();
        let mut codec_tag = raw_tag;
        let mut codec_bits = bits;
        if raw_tag == Some(0xFFFE) && canon_fmt.len() >= 40 {
            codec_tag = Some(u16::from_le_bytes([canon_fmt[24], canon_fmt[25]]));
            let valid = u16::from_le_bytes([canon_fmt[18], canon_fmt[19]]) as usize;
            if valid != 0 {
                codec_bits = valid;
            }
        }
        // ffmpeg's wav_read_header maps 24-bit PCM with block_align == 4*channels to
        // PCM_F24LE ("Adobe Audition 24.0 float"); w64_read_header never does. Keep
        // rebuild_wav from applying that WAV-only reinterpretation to a Wave64 stream.
        if codec_tag == Some(1)
            && codec_bits == 24
            && channels > 0
            && block_align == 4 * channels
            && canon_fmt.len() >= 14
        {
            canon_fmt[12..14].copy_from_slice(&((3 * channels) as u16).to_le_bytes());
        }
        let container_bytes = match codec_bits {
            1..=8 => 1usize,
            9..=16 => 2,
            17..=24 => 3,
            25..=32 => 4,
            64 => 8,
            _ => 0,
        };
        let trim_to = match codec_tag {
            Some(1 | 3) if container_bytes > 0 && channels > 0 => container_bytes * channels,
            Some(6 | 7) if channels > 0 => channels,
            _ => 1,
        };
        let mut data: Vec<u8> = Vec::new();
        for (a, b) in ranges {
            let n = (b - a) / trim_to * trim_to;
            data.extend_from_slice(&bytes[a..a + n]);
        }
        if fmt_ref.is_empty() || fmt_ref.len() > u32::MAX as usize || data.len() > u32::MAX as usize
        {
            return None;
        }
        let fmt = canon_fmt;
        let mut wav = Vec::with_capacity(44 + fmt.len() + data.len());
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&0u32.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        wav.extend_from_slice(&fmt);
        if !fmt.len().is_multiple_of(2) {
            wav.push(0);
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let riff_len = u32::try_from(wav.len().checked_sub(8)?).ok()?;
        wav[4..8].copy_from_slice(&riff_len.to_le_bytes());
        match rebuild_wav(&wav) {
            Ok(v) => v,
            Err(e) => {
                limit_error = Some(e);
                None
            }
        }
    })();
    if let Some(e) = limit_error {
        Err(e)
    } else {
        Ok(built)
    }
}

/// Decode a Wave64 (`.w64`) file into f32 samples.
pub fn decode_w64(bytes: &[u8]) -> Result<Audio, AudioError> {
    // Some taggers prepend an ID3v2 tag to a Wave64; ffmpeg skips it.
    let bytes = &bytes[skip_id3v2(bytes)..];
    let fixed = match rebuild_w64(bytes)? {
        Some(fixed) => fixed,
        None => {
            return Err(AudioError::Decode(
                "not a readable Wave64 (.w64) file: its content is not Wave64 audio, or it is truncated or damaged"
                    .to_string(),
            ));
        }
    };
    decode_wav(std::io::Cursor::new(fixed))
}

/// Decode a Wave64 file from disk.
pub fn read_w64(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let bytes = std::fs::read(path)?;
    decode_w64(&bytes)
}

/// Rebuild a WAV as `RIFF` + a canonical 16-byte `fmt ` + `data`, walking the chunk list by the
/// RIFF spec (an odd-sized chunk is followed by one pad byte), so hound reads layouts it rejects:
/// an RF64 header (64-bit sizes in its `ds64` chunk, as ffmpeg writes for large files), 32-bit PCM
/// in an 18/40-byte WAVEFORMATEX, 64-bit float samples (converted to f32, as soundfile
/// and ffmpeg do), G.711 A-law/μ-law samples (expanded to 16-bit PCM, the tag ffmpeg
/// decodes regardless of the declared sample width), IMA and MS ADPCM blocks (expanded
/// to 16-bit PCM, including a final partial block of
/// at least the codec's header as ffmpeg decodes it), and a cut `data` chunk (whole frames
/// present only). `None` when the bytes are
/// not RIFF/WAVE, no whole frame is left, or the codec/width is not one of these accepted layouts;
/// `Err` when the decoded sample count would pass `MAX_SOURCE_SAMPLES` (checked before ADPCM/G.711
/// expansion allocates its PCM buffer).
fn rebuild_wav(bytes: &[u8]) -> Result<Option<Vec<u8>>, AudioError> {
    let mut limit_error: Option<AudioError> = None;
    let built = (|| -> Option<Vec<u8>> {
        if bytes.len() < 12 || &bytes[8..12] != b"WAVE" {
            return None;
        }
        let rf64 = &bytes[0..4] == b"RF64";
        let bw64 = &bytes[0..4] == b"BW64";
        if !rf64 && !bw64 && &bytes[0..4] != b"RIFF" {
            return None;
        }
        // RF64/BW64 require a `ds64` chunk immediately after WAVE; its 64-bit data size is
        // used for every `data` chunk regardless of that chunk's 32-bit size field.
        let mut ds64_data_size: u64 = 0;
        let mut at = 12usize;
        if rf64 || bw64 {
            if bytes.len() < 20 || &bytes[12..16] != b"ds64" {
                return None;
            }
            let ds64_size = u32::from_le_bytes(bytes[16..20].try_into().ok()?) as usize;
            if ds64_size < 24 {
                return None;
            }
            let rd = |off: usize| -> u64 {
                let mut b = [0u8; 8];
                if off < bytes.len() {
                    let n = (bytes.len() - off).min(8);
                    b[..n].copy_from_slice(&bytes[off..off + n]);
                }
                u64::from_le_bytes(b)
            };
            let _riff_size = rd(20);
            ds64_data_size = rd(28);
            let sample_count = rd(36);
            if (ds64_data_size as i64) < 0 || (sample_count as i64) < 0 {
                return None;
            }
            at = 20usize.checked_add(ds64_size)?;
        }
        let mut fmt: Option<(&[u8], usize)> = None;
        let (mut data_ofs, mut data_end): (Option<usize>, u64) = (None, 0);
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let raw = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?);
            let body = at + 8;
            let mut next_tag_ofs: u64 = (body as u64).saturating_add(u64::from(raw));
            let mut stop = false;
            match id {
                b"fmt " if fmt.is_none() => {
                    let size = usize::try_from(u64::from(raw))
                        .unwrap_or(usize::MAX)
                        .min(bytes.len() - body);
                    // ffmpeg reads header fields straight from the stream, so an odd-sized fmt
                    // chunk's last field can extend into the RIFF pad byte after the body.
                    let take = if size % 2 == 1 && size < bytes.len() - body {
                        size + 1
                    } else {
                        size
                    };
                    fmt = Some((&bytes[body..body + take], size));
                }
                b"data" => {
                    if rf64 || bw64 {
                        // Always the ds64 64-bit data size, even when the chunk's raw size is
                        // non-zero (ffmpeg wavdec.c: `next_tag_ofs = data_end = tell + data_size`).
                        next_tag_ofs = (body as u64).saturating_add(ds64_data_size);
                        data_end = next_tag_ofs;
                        data_ofs = Some(body);
                        if !(rf64 && !bw64) && raw == 0 {
                            stop = true;
                        }
                    } else if raw != u32::MAX {
                        data_end = if raw == 0 {
                            u64::MAX
                        } else {
                            (body as u64).saturating_add(u64::from(raw))
                        };
                        next_tag_ofs = if raw == 0 { u64::MAX } else { data_end };
                        data_ofs = Some(body);
                        // ffmpeg treats a zero-size data chunk as the rest of the file and stops
                        // scanning (it overrides an earlier data chunk).
                        if raw == 0 {
                            stop = true;
                        }
                    } else {
                        // Maximum WAV data size: rest of the file, scanning stops at EOF.
                        data_end = u64::MAX;
                        next_tag_ofs = (body as u64).saturating_add(u64::from(raw));
                        data_ofs = Some(body);
                    }
                }
                _ => {}
            }
            if stop {
                break;
            }
            // ffmpeg breaks when the next chunk offset reaches or passes EOF, and aligns RIFF
            // chunks to even offsets.
            if next_tag_ofs >= bytes.len() as u64 {
                break;
            }
            let aligned = next_tag_ofs + (next_tag_ofs & 1);
            match usize::try_from(aligned) {
                Ok(v) if v > at => at = v,
                _ => break,
            }
        }
        let ((fmt, fmt_size), start) = (fmt?, data_ofs?);
        let end = if data_end >= bytes.len() as u64 {
            bytes.len()
        } else {
            data_end as usize
        };
        let data: &[u8] = if start <= end {
            &bytes[start..end]
        } else {
            &[]
        };
        // ffmpeg's WAV header parser rejects only a fmt size below 14; an odd size is accepted
        // and fields are read straight from the stream, into the following RIFF pad byte when the
        // field starts at the body's end (a 14-byte WAVEFORMAT omits bits, which default to 8).
        if fmt_size < 14 {
            return None;
        }
        let mut tag = u16::from_le_bytes(fmt[0..2].try_into().ok()?);
        let channels = u16::from_le_bytes(fmt[2..4].try_into().ok()?) as usize;
        let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
        let mut block_align = u16::from_le_bytes(fmt[12..14].try_into().ok()?) as usize;
        let bits = if fmt_size == 14 {
            8 // plain WAVEFORMAT: ffmpeg defaults the missing bits to 8
        } else {
            let lo = *fmt.get(14).unwrap_or(&0);
            let hi = *fmt.get(15).unwrap_or(&0);
            u16::from_le_bytes([lo, hi]) as usize
        };
        // ffmpeg 6.1.1 selects a WAVE_FORMATEXTENSIBLE codec from wValidBitsPerSample when it
        // is non-zero (ignoring wBitsPerSample); plain formats use wBitsPerSample.
        let mut effective_bits = bits;
        if tag == 0xFFFE {
            // WAVEFORMATEXTENSIBLE: cbSize must cover the 22 Pcm/extensible bytes and the real
            // format tag is the first two bytes of SubFormat at 24.
            if fmt_size < 40 || u16::from_le_bytes(fmt[16..18].try_into().ok()?) < 22 {
                return None;
            }
            tag = u16::from_le_bytes(fmt[24..26].try_into().ok()?);
            let valid = u16::from_le_bytes(fmt[18..20].try_into().ok()?) as usize;
            if valid != 0 {
                effective_bits = valid;
            }
        }
        if channels == 0 || rate == 0 {
            return None;
        }
        // An empty `data` chunk is a valid zero-frame stream in ffmpeg; a non-empty chunk
        // shorter than one whole frame still yields no frames and is refused below.
        let raw_data_empty = data.is_empty();
        let (out_tag, out_bits, data): (u16, usize, Vec<u8>) = if tag == 0x0002 {
            // MS ADPCM (WAVE_FORMAT_ADPCM): 4-bit samples in fixed-size blocks, 7 header bytes per
            // channel (predictor, delta, sample1, sample2), then nibbles. Expanded to 16-bit PCM as
            // ffmpeg decodes it, including a trailing partial block of at least the header. ffmpeg
            // selects the codec from the tag alone and ignores wBitsPerSample; a zero block align
            // makes the whole data chunk one block.
            if block_align == 0 {
                block_align = data.len();
            }
            if block_align == 0 {
                return None;
            }
            let pcm = match ms_adpcm_to_i16(data, channels, block_align) {
                Ok(Some(pcm)) => pcm,
                Ok(None) => return None,
                Err(e) => {
                    limit_error = Some(e);
                    return None;
                }
            };
            let mut out = Vec::with_capacity(pcm.len() * 2);
            for s in pcm {
                out.extend_from_slice(&s.to_le_bytes());
            }
            (1u16, 16, out)
        } else if tag == 0x0011 {
            // IMA ADPCM (WAVE_FORMAT_DVI_ADPCM): 4-bit samples in fixed-size blocks, 4-byte
            // per-channel header (i16 predictor, u8 step index, pad), then nibbles low-first in
            // 8-nibble runs alternating channels. Expanded to 16-bit PCM, as ffmpeg decodes it,
            // including a trailing partial block of at least the header. ffmpeg computes the
            // samples per block from block align and channel count (ignoring the fmt extension's
            // samples-per-block field); a zero block align makes the data chunk one block.
            // ffmpeg selects the codec/layout from the effective bits (WAVE_FORMAT_EXTENSIBLE's
            // non-zero wValidBitsPerSample overrides wBitsPerSample). gk handles the common 4-bit
            // layout (and 0, which ffmpeg also decodes as 4-bit). ffmpeg's adpcm_ima_wav
            // additionally decodes 2/3/5-bit layouts and routes 8 bits to ADPCM_ZORK; gk refuses
            // those.
            if !matches!(effective_bits, 0 | 4) {
                return None;
            }
            if block_align == 0 {
                block_align = data.len();
            }
            if block_align < 4 * channels {
                return None;
            }
            let spb = 2 * (block_align - 4 * channels) / channels + 1;
            let pcm = match ima_adpcm_to_i16(data, channels, block_align, spb) {
                Ok(Some(pcm)) => pcm,
                Ok(None) => return None,
                Err(e) => {
                    limit_error = Some(e);
                    return None;
                }
            };
            let mut out = Vec::with_capacity(pcm.len() * 2);
            for s in pcm {
                out.extend_from_slice(&s.to_le_bytes());
            }
            (1u16, 16, out)
        } else if tag == 1 {
            // ffmpeg maps PCM bits to a whole-byte container (1..=8 unsigned 8-bit, 9..=16 s16,
            // 17..=24 s24, 25..=32 s32, 64 s64), ignoring wBlockAlign for the sample layout.
            if effective_bits == 24 && block_align == 4 * channels {
                // Adobe Audition "24.0 float" (ffmpeg's pcm_f24le): 32-bit floats scaled by 2^23.
                let frame = 4usize.checked_mul(channels)?;
                let data = &data[..data.len() - data.len() % frame];
                if data.is_empty() && !raw_data_empty {
                    return None;
                }
                if let Err(e) = ensure_source_room(0, data.len() / 4, channels) {
                    limit_error = Some(e);
                    return None;
                }
                let mut out = Vec::with_capacity(data.len());
                for sample in data.chunks_exact(4) {
                    let v = f32::from_le_bytes(sample.try_into().ok()?);
                    out.extend_from_slice(&(v * (1.0 / 8_388_608.0)).to_le_bytes());
                }
                (3u16, 32, out)
            } else {
                let container = match effective_bits {
                    1..=8 => 8usize,
                    9..=16 => 16,
                    17..=24 => 24,
                    25..=32 => 32,
                    64 => 64,
                    _ => return None,
                };
                if container == 64 {
                    let frame = 8usize.checked_mul(channels)?;
                    let data = &data[..data.len() - data.len() % frame];
                    if data.is_empty() && !raw_data_empty {
                        return None;
                    }
                    if let Err(e) = ensure_source_room(0, data.len() / 8, channels) {
                        limit_error = Some(e);
                        return None;
                    }
                    let scale = 1.0 / 9_223_372_036_854_775_808.0;
                    let mut out = Vec::with_capacity(data.len() / 2);
                    for sample in data.chunks_exact(8) {
                        let v = i64::from_le_bytes(sample.try_into().ok()?);
                        out.extend_from_slice(&((v as f32) * scale).to_le_bytes());
                    }
                    (3u16, 32, out)
                } else {
                    let block = channels.checked_mul(container / 8)?;
                    // A cut data chunk decodes the whole frames present, as Python's readers do.
                    let data = &data[..data.len() - data.len() % block];
                    if data.is_empty() && !raw_data_empty {
                        return None;
                    }
                    if let Err(e) = ensure_source_room(0, data.len() / (container / 8), channels) {
                        limit_error = Some(e);
                        return None;
                    }
                    (1u16, container, data.to_vec())
                }
            }
        } else if tag == 3 {
            let out_bits = match effective_bits {
                32 => 32usize,
                64 => 32,
                _ => return None,
            };
            let block = channels.checked_mul(effective_bits / 8)?;
            let data = &data[..data.len() - data.len() % block];
            if data.is_empty() && !raw_data_empty {
                return None;
            }
            if let Err(e) = ensure_source_room(0, data.len() / (effective_bits / 8), channels) {
                limit_error = Some(e);
                return None;
            }
            let data: Vec<u8> = if effective_bits == 32 {
                data.to_vec()
            } else {
                // Valid WAV, supported by soundfile and ffmpeg; f32 is the port's working precision.
                let mut out = Vec::with_capacity(data.len() / 2);
                for sample in data.chunks_exact(8) {
                    let v = f64::from_le_bytes(sample.try_into().ok()?);
                    out.extend_from_slice(&(v as f32).to_le_bytes());
                }
                out
            };
            (3u16, out_bits, data)
        } else {
            // G.711 A-law (tag 6) / μ-law (tag 7), expanded to 16-bit PCM. ffmpeg selects the
            // codec from the tag alone and decodes one byte per sample regardless of the declared
            // wBitsPerSample or wBlockAlign.
            let codec = match tag {
                6 => 2u8,
                7 => 3,
                _ => return None,
            };
            let block = channels;
            let data = &data[..data.len() - data.len() % block];
            if data.is_empty() && !raw_data_empty {
                return None;
            }
            if let Err(e) = ensure_source_room(0, data.len(), channels) {
                limit_error = Some(e);
                return None;
            }
            let mut out = Vec::with_capacity(data.len() * 2);
            for &b in data {
                let s = if codec == 2 {
                    alaw_to_i16(b)
                } else {
                    mulaw_to_i16(b)
                };
                out.extend_from_slice(&s.to_le_bytes());
            }
            (1u16, 16, out)
        };
        let out_block = channels.checked_mul(out_bits / 8)?;
        let byte_rate = rate.checked_mul(u32::try_from(out_block).ok()?)?;
        let fmt16: Vec<u8> = [
            out_tag.to_le_bytes().as_slice(),
            (channels as u16).to_le_bytes().as_slice(),
            rate.to_le_bytes().as_slice(),
            byte_rate.to_le_bytes().as_slice(),
            (out_block as u16).to_le_bytes().as_slice(),
            (out_bits as u16).to_le_bytes().as_slice(),
        ]
        .concat();
        let riff_len = 4 + 8 + fmt16.len() + 8 + data.len();
        let mut out = Vec::with_capacity(riff_len + 8);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&u32::try_from(riff_len).ok()?.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&(fmt16.len() as u32).to_le_bytes());
        out.extend_from_slice(&fmt16);
        out.extend_from_slice(b"data");
        out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_le_bytes());
        out.extend_from_slice(&data);
        Some(out)
    })();
    if let Some(e) = limit_error {
        Err(e)
    } else {
        Ok(built)
    }
}

/// Codec registry: symphonia's enabled codecs plus the pure-Rust Opus decoder (webm/ogg opus).
fn codec_registry() -> CodecRegistry {
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
    codecs
}

/// Post-decode trim applied during symphonia accumulation, for streams whose caller trims
/// samples from the returned audio: trimmed-out samples must not count against the cap, and
/// a caller whose trim happens after decode (WebM DiscardPadding) can add bounded room for it.
#[derive(Clone, Copy)]
struct SymphoniaTrim {
    /// Frames dropped from the start while accumulating (Ogg Opus pre-skip).
    drop_frames: usize,
    /// Frames kept after the drop, `None` for all remaining (Ogg Opus last granule).
    keep_frames: Option<usize>,
    /// Internal sample limit: [`MAX_SOURCE_SAMPLES`] plus any bounded post-decode trim room.
    sample_limit: usize,
}

impl Default for SymphoniaTrim {
    fn default() -> Self {
        SymphoniaTrim {
            drop_frames: 0,
            keep_frames: None,
            sample_limit: MAX_SOURCE_SAMPLES,
        }
    }
}

/// Decode a compressed stream with symphonia, a pure-Rust decoder.
/// `extension` is a format hint such as "mp3". Output is interleaved f32 in [-1, 1]
/// for the first decodable audio track; decode errors are returned.
pub fn decode_symphonia(
    source: Box<dyn MediaSource>,
    extension: Option<&str>,
) -> Result<Audio, AudioError> {
    decode_symphonia_with_edits(source, extension, None, None)
}

/// Like [`decode_symphonia`], but applies an M4A edit list `edits` (media timescale units) as
/// ffmpeg's MP4 demuxer does: the first edit keeps the packets whose timestamp is below its end
/// and drops `media_time` samples at the front; every later edit keeps whole packets whose
/// start is at or after its `media_time` and below its end, in order, concatenated. An empty
/// edit (`media_time` -1) after a non-empty one is a later edit like ffmpeg reads it, keeping
/// the packets from the start of the track up to its duration (ffmpeg's mov_build_index treats
/// only leading -1 entries as empty). `None` means no edit list (decode everything); `Some(&[])`
/// means the edit list leaves nothing to present (ffmpeg outputs no packets).
fn decode_symphonia_with_edits(
    source: Box<dyn MediaSource>,
    extension: Option<&str>,
    edits: Option<&[Mp4Edit]>,
    preferred_track_id: Option<u32>,
) -> Result<Audio, AudioError> {
    decode_symphonia_core(
        source,
        extension,
        edits,
        preferred_track_id,
        SymphoniaTrim::default(),
    )
}

fn decode_symphonia_core(
    source: Box<dyn MediaSource>,
    extension: Option<&str>,
    edits: Option<&[Mp4Edit]>,
    preferred_track_id: Option<u32>,
    trim: SymphoniaTrim,
) -> Result<Audio, AudioError> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = extension {
        hint.with_extension(ext);
    }
    let label = match extension {
        Some(ext) => format!(".{ext}"),
        None => "audio".to_string(),
    };
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| {
            AudioError::Decode(format!(
                "not a readable {label} file: the file is damaged or its content is not {label} (gk chooses the decoder from the file extension; probe said: {e})"
            ))
        })?;
    let track = preferred_track_id
        .and_then(|id| format.tracks().iter().find(|t| t.id == id))
        .or_else(|| format.default_track(TrackType::Audio))
        .ok_or_else(|| AudioError::Unsupported("no decodable track".into()))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| AudioError::Unsupported("no audio codec parameters".into()))?
        .clone();
    // Opus decodes at 48 kHz (ffmpeg and pydub do). A WebM whose header declares 24 kHz would otherwise make
    // the decoder output 24 kHz, half the frames.
    let mut params = params;
    if params.codec == CODEC_ID_OPUS {
        params.with_sample_rate(48_000);
    }
    let mut decoder = codec_registry()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| AudioError::Decode(e.to_string()))?;

    let has_edit_list = edits.is_some();
    let edits = edits.unwrap_or(&[]);
    // An edit list whose every entry is a leading empty edit presents no packets at all
    // (ffmpeg builds an empty index and outputs 0 frames); skip decoding entirely.
    if has_edit_list && edits.is_empty() {
        let channels = params
            .channels
            .as_ref()
            .map(|c| c.count() as u16)
            .unwrap_or(0);
        let sample_rate = params.sample_rate.unwrap_or(0);
        if channels == 0 || sample_rate == 0 {
            return Err(AudioError::Decode(
                "the stream declares 0 Hz or 0 channels".to_string(),
            ));
        }
        return Ok(Audio {
            samples: Vec::new(),
            channels,
            sample_rate,
        });
    }

    let mut samples: Vec<f32> = Vec::new();
    let mut segments: Vec<Vec<f32>> = vec![Vec::new(); edits.len()];
    let mut layout: Option<(u16, u32)> = None;
    let mut tmp: Vec<f32> = Vec::new();
    let max_end = if edits.is_empty() || edits.iter().any(|e| e.end_media_sample.is_none()) {
        None
    } else {
        edits.iter().filter_map(|e| e.end_media_sample).max()
    };
    let mut drop_remaining = trim.drop_frames;
    let mut kept_frames = 0usize;
    let mut skip_remaining: Option<usize> = None;
    let mut kept_total = 0usize;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(AudioError::Decode(e.to_string())),
        };
        if packet.track_id != track_id {
            continue;
        }
        let pts = i128::from(packet.pts.get());
        if max_end.is_some_and(|end| pts >= i128::from(end)) {
            break;
        }
        let decoded = decoder
            .decode(&packet)
            .map_err(|e| AudioError::Decode(e.to_string()))?;
        layout.get_or_insert((
            decoded.spec().channels().count() as u16,
            decoded.spec().rate(),
        ));
        decoded.copy_to_vec_interleaved(&mut tmp);
        let channels_now = layout.map(|l| l.0 as usize).unwrap_or(0);
        if channels_now == 0 {
            continue;
        }
        if !has_edit_list {
            let mut tmp_frames = tmp.len() / channels_now;
            let mut start = 0usize;
            if drop_remaining > 0 && tmp_frames > 0 {
                let dropped = drop_remaining.min(tmp_frames);
                drop_remaining -= dropped;
                start = dropped * channels_now;
                tmp_frames -= dropped;
            }
            let mut take_frames = tmp_frames;
            let mut reached_keep = false;
            if let Some(limit_frames) = trim.keep_frames {
                let room = limit_frames.saturating_sub(kept_frames);
                if take_frames > room {
                    take_frames = room;
                    reached_keep = true;
                }
            }
            if take_frames > 0 {
                let slice = &tmp[start..start + take_frames * channels_now];
                ensure_source_samples_under(
                    samples.len(),
                    slice.len(),
                    channels_now,
                    trim.sample_limit,
                )?;
                samples.extend_from_slice(slice);
                kept_frames += take_frames;
            }
            if reached_keep {
                break;
            }
            continue;
        }
        if skip_remaining.is_none() {
            skip_remaining = Some(
                edits
                    .first()
                    .map(|e| {
                        usize::try_from(e.media_time)
                            .unwrap_or(0)
                            .saturating_mul(channels_now)
                    })
                    .unwrap_or(0),
            );
        }
        for (i, edit) in edits.iter().enumerate() {
            let wanted = match edit.end_media_sample {
                Some(end) => {
                    let end = i128::from(end);
                    if i == 0 {
                        pts < end
                    } else {
                        pts >= i128::from(edit.media_time) && pts < end
                    }
                }
                None => i == 0 || pts >= i128::from(edit.media_time),
            };
            if wanted {
                let mut start = 0usize;
                if i == 0 {
                    let skip = skip_remaining.unwrap_or(0);
                    let dropped = skip.min(tmp.len());
                    skip_remaining = Some(skip - dropped);
                    start = dropped;
                }
                let add = tmp.len() - start;
                ensure_source_samples_under(kept_total, add, channels_now, trim.sample_limit)?;
                segments[i].extend_from_slice(&tmp[start..]);
                kept_total += add;
            }
        }
    }
    let (channels, sample_rate) = layout.unwrap_or_else(|| {
        (
            params
                .channels
                .as_ref()
                .map(|c| c.count() as u16)
                .unwrap_or(0),
            params.sample_rate.unwrap_or(0),
        )
    });
    if channels == 0 || sample_rate == 0 {
        return Err(AudioError::Decode(
            "the stream declares 0 Hz or 0 channels".to_string(),
        ));
    }
    if has_edit_list {
        let mut joined = Vec::with_capacity(kept_total.min(trim.sample_limit));
        for segment in &mut segments {
            joined.extend_from_slice(segment);
        }
        samples = joined;
    }
    Ok(Audio {
        samples,
        channels,
        sample_rate,
    })
}

/// Decode a source file by its extension, as the Python program accepts them (pydub via ffmpeg): wav,
/// w64, aiff/aif/aifc, mp3, ogg (`.ogg`, `.oga`, `.opus` — Ogg Vorbis or Ogg Opus), flac, m4a, aac (ADTS
/// native AAC) and webm. Other extensions are `Unsupported`, not guessed from content.
pub fn read_source(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let path = path.as_ref();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        // A literal file name may end in whitespace after its extension (`"song.wav "`); the
        // visible extension still chooses the decoder (`source::resolve` keeps the exact path).
        .map(|e| e.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match std::fs::metadata(path) {
        Ok(meta) => {
            if !meta.is_file() {
                // A pipe, device or socket has no seekable length and a decoder that opens the
                // path again (read_wav for its second, repair pass) blocks forever on a FIFO.
                return Err(AudioError::Decode(
                    "it is not a regular file (a pipe, device, socket or folder); gk reads audio from regular files"
                        .to_string(),
                ));
            }
            if meta.len() == 0 {
                return Err(AudioError::Decode(
                    "the file is empty (0 bytes), so there is no audio in it".to_string(),
                ));
            }
            if meta.len() > MAX_SOURCE_BYTES {
                return Err(source_file_limit(meta.len()));
            }
        }
        // A missing source is a missing file whatever its extension, not "unsupported audio".
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(AudioError::Io(e)),
        Err(_) => {}
    }
    let audio = match ext.as_str() {
        "wav" => read_wav(path),
        "w64" => read_w64(path),
        "aiff" | "aif" | "aifc" => read_aiff(path),
        "mp3" => read_mp3(path),
        "ogg" | "oga" | "opus" => read_ogg(path),
        "flac" => read_flac(path),
        "m4a" => read_m4a(path),
        "aac" => read_aac(path),
        "webm" => read_webm(path),
        other => Err(unsupported_extension(other)),
    }?;
    check_sample_rate(audio.sample_rate)?;
    Ok(audio)
}

/// The error for a source extension gk does not decode, naming the accepted extensions (and, for a
/// file with no extension, telling the user to add one: the decoder is chosen by extension, not sniffed).
fn unsupported_extension(extension: &str) -> AudioError {
    const ACCEPTED: &str =
        ".wav, .w64, .aiff/.aif/.aifc, .mp3, .ogg/.oga/.opus, .flac, .m4a, .aac or .webm";
    if extension.is_empty() {
        AudioError::Unsupported(format!(
            "the file has no extension; gk chooses the decoder from the extension, so rename it to end in {ACCEPTED}"
        ))
    } else {
        AudioError::Unsupported(format!(
            "source extension '{extension}' is not supported; accepted extensions are {ACCEPTED} (rename the file if its content is one of these)"
        ))
    }
}

/// Decode a source held in memory, the bytes of a file with the same extension rule as
/// [`read_source`]: wav, mp3, ogg/oga/opus, flac, m4a, aac or webm (the M4A edit list priming
/// and duration, and WebM trims, included).
/// A browser (gk-web) has bytes, not paths, and this keeps one decode rule for both.
pub fn read_audio_bytes(data: Vec<u8>, extension: &str) -> Result<Audio, AudioError> {
    if data.is_empty() {
        return Err(AudioError::Decode(
            "the file is empty (0 bytes), so there is no audio in it".to_string(),
        ));
    }
    let ext = extension.trim().to_ascii_lowercase();
    let audio = match ext.as_str() {
        "wav" => {
            let data = &data[skip_id3v2(&data)..];
            decode_wav_body(data)
        }
        "w64" => decode_w64(&data),
        "aiff" | "aif" | "aifc" => decode_aiff(&data),
        "flac" => decode_flac_data(data),
        "mp3" => decode_mp3_bytes(data),
        "aac" => decode_aac_data(data),
        "ogg" | "oga" | "opus" => decode_ogg_data(&data),
        "m4a" => {
            let mut data = data;
            mp4_trim_truncated_moov(&mut data);
            mp4_normalize_nested_sizes(&mut data);
            mp4_normalize_elst_counts(&mut data);
            let track_id = mp4_default_audio_track_id(&data);
            let edits = mp4_edits_for_track(&data, track_id);
            decode_symphonia_with_edits(
                Box::new(std::io::Cursor::new(data)),
                Some("m4a"),
                edits.as_deref(),
                track_id,
            )
        }
        "webm" => decode_webm_data(data),
        other => Err(unsupported_extension(other)),
    }?;
    check_sample_rate(audio.sample_rate)?;
    Ok(audio)
}

/// Decode an mp3 file from disk.
pub fn read_mp3(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    decode_mp3_bytes(std::fs::read(path)?)
}

/// Length in bytes of the MPEG audio frame whose header starts at `buf[0..4]`, when it is a
/// Layer III frame with a known bitrate and sample rate (symphonia's MP3 demuxer only accepts
/// Layer III). `None` for junk or unsupported headers.
fn mp3_frame_len(buf: &[u8]) -> Option<usize> {
    mp3_header(buf).map(|h| h.len)
}

/// The parsed fields of an MPEG Layer III frame header that the MP3 demuxers inspect.
#[derive(Clone, Copy)]
struct Mp3Header {
    len: usize,
    raw: u32,
    lsf: bool,
    mono: bool,
}

fn mp3_header(buf: &[u8]) -> Option<Mp3Header> {
    if buf.len() < 4 || buf[0] != 0xff || buf[1] & 0xe0 != 0xe0 {
        return None;
    }
    let version = (buf[1] >> 3) & 0x03; // 3 MPEG1, 2 MPEG2, 0 MPEG2.5, 1 reserved
    let layer = (buf[1] >> 1) & 0x03; // 1 Layer III, others Layer I/II
    if version == 1 || layer != 1 {
        return None;
    }
    let bitrate_idx = (buf[2] >> 4) & 0x0f;
    let rate_idx = (buf[2] >> 2) & 0x03;
    let padding = ((buf[2] >> 1) & 0x01) as usize;
    if bitrate_idx == 0 || bitrate_idx == 15 || rate_idx == 3 {
        return None;
    }
    const MPEG1_L3_KBPS: [u32; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    const MPEG2_L3_KBPS: [u32; 16] = [
        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
    ];
    let rate_base = [44100usize, 48000, 32000][rate_idx as usize];
    let sample_rate = match version {
        3 => rate_base,
        2 => rate_base / 2,
        _ => rate_base / 4,
    };
    let bitrate_kbps = if version == 3 {
        MPEG1_L3_KBPS[bitrate_idx as usize]
    } else {
        MPEG2_L3_KBPS[bitrate_idx as usize]
    };
    let bitrate_bps = bitrate_kbps * 1000;
    let mut frame_len = if version == 3 {
        144 * bitrate_bps as usize / sample_rate
    } else {
        72 * bitrate_bps as usize / sample_rate
    };
    frame_len += padding;
    if frame_len < 4 {
        return None;
    }
    Some(Mp3Header {
        len: frame_len,
        raw: u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]),
        lsf: version != 3,
        mono: (buf[3] >> 6) & 0x03 == 3,
    })
}

/// The mask ffmpeg's MP3 demuxer compares adjacent frame headers with: version, layer,
/// bitrate and sample rate must agree, while padding and the rest may differ.
const MP3_HEADER_MASK: u32 = 0xFFFE_0CCF;

fn read_u32_be(data: &[u8], pos: usize) -> Option<u32> {
    data.get(pos..pos + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// True when the first frame carries a Xing/Info or VBRI tag that ffmpeg's
/// `mp3_parse_vbr_tags` treats as a VBR tag frame and skips before its header scan.
fn mp3_has_vbr_tag(data: &[u8], start: usize, first: Mp3Header) -> bool {
    let xing_skip = match (first.lsf, first.mono) {
        (false, false) => 32,
        (false, true) => 17,
        (true, false) => 17,
        (true, true) => 9,
    };
    let mut frames = 0u32;
    let mut size = 0u32;
    let xing = start + 4 + xing_skip;
    if matches!(data.get(xing..xing + 4), Some(b"Xing" | b"Info")) {
        let flags = read_u32_be(data, xing + 4).unwrap_or(0);
        let mut pos = xing + 8;
        if flags & 0x01 != 0 {
            frames = read_u32_be(data, pos).unwrap_or(0);
            pos += 4;
        }
        if flags & 0x02 != 0 {
            size = read_u32_be(data, pos).unwrap_or(0);
        }
    }
    let vbri = start + 4 + 32;
    if data.get(vbri..vbri + 4) == Some(b"VBRI".as_slice()) {
        let version = data
            .get(vbri + 4..vbri + 6)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
            .unwrap_or(0);
        if version == 1 {
            size = read_u32_be(data, vbri + 10).unwrap_or(0);
            frames = read_u32_be(data, vbri + 14).unwrap_or(0);
        }
    }
    frames != 0 || size != 0
}

/// Mirrors ffmpeg 6.1.1's `mp3_read_header` header check: skip an ID3v2 tag and a VBR tag
/// frame, then require a valid frame header whose following frame also has a readable header
/// of the same stream within the first 64 KiB. With no such pair, ffmpeg's probe fails on
/// files cut to one or two frames after a Xing/Info frame (F1.mp3 cut to 500..882 bytes),
/// where symphonia would otherwise decode nothing and return an empty stream.
fn mp3_header_readable_like_ffmpeg(data: &[u8]) -> bool {
    let start = skip_id3v2(data);
    let mut off = start;
    if let Some(first) = data.get(start..start + 4).and_then(mp3_header) {
        if mp3_has_vbr_tag(data, start, first) {
            off = start + first.len;
        }
    }
    let mut i = 0usize;
    while i < 64 * 1024 {
        let pos = off + i;
        let Some(header_bytes) = data.get(pos..pos + 4) else {
            return false;
        };
        let Some(first) = mp3_header(header_bytes) else {
            i += 1;
            continue;
        };
        let next = pos + first.len;
        let Some(next_bytes) = data.get(next..next + 4) else {
            return false;
        };
        let Some(second) = mp3_header(next_bytes) else {
            i += 1;
            continue;
        };
        if first.raw & MP3_HEADER_MASK == second.raw & MP3_HEADER_MASK {
            return true;
        }
        i += 1;
    }
    true
}

fn mp3_readable(data: &[u8]) -> Result<(), AudioError> {
    if mp3_header_readable_like_ffmpeg(data) {
        Ok(())
    } else {
        Err(AudioError::Decode(
            "not a readable .mp3 file: the file is damaged or its content is not .mp3 (gk chooses the decoder from the file extension; no pair of matching MPEG frame headers was found)".to_string(),
        ))
    }
}

/// ffmpeg decodes a trailing MPEG frame whose body is cut short by padding the missing bytes
/// with zeros (symphonia's demuxer drops the incomplete frame, one 576/1152-sample frame less
/// than ffmpeg on any truncated MP3). Pad that one partial frame so the decoders agree.
fn mp3_pad_truncated_frame(data: &mut Vec<u8>) {
    let mut pos = skip_id3v2(data);
    let mut saw_frame = false;
    let mut last_header: Option<(u8, u8, u8)> = None;
    while pos + 4 <= data.len() {
        let Some(len) = mp3_frame_len(&data[pos..]) else {
            return;
        };
        let version = (data[pos + 1] >> 3) & 0x03;
        let layer = (data[pos + 1] >> 1) & 0x03;
        let rate_idx = (data[pos + 2] >> 2) & 0x03;
        let header = (version, layer, rate_idx);
        if let Some(prev) = last_header {
            // A bogus sync in trailing junk can look like a frame of another stream.
            if prev != header {
                return;
            }
        }
        if pos + len > data.len() {
            if saw_frame {
                data.resize(pos + len, 0);
            }
            return;
        }
        saw_frame = true;
        last_header = Some(header);
        pos += len;
    }
}

/// Decode MP3 bytes: skip leading ID3v2 tags, check the header pair ffmpeg's probe requires,
/// pad a cut trailing frame, and decode with symphonia.
fn decode_mp3_bytes(mut data: Vec<u8>) -> Result<Audio, AudioError> {
    let start = skip_id3v2(&data);
    data.drain(..start);
    mp3_readable(&data)?;
    mp3_pad_truncated_frame(&mut data);
    mp3_clear_lame_trim_after_junk_prefix(&mut data);
    decode_symphonia(Box::new(std::io::Cursor::new(data)), Some("mp3"))
}

/// ffmpeg applies an MP3 Xing/LAME gapless trim (encoder delay and padding) only when the
/// first MPEG frame sits exactly where the ID3v2 skip ended. Junk in front of the first frame
/// makes ffmpeg resync and decode every frame untrimmed; symphonia still reads the LAME tag
/// of the first frame it finds. When `data` does not start with an MPEG frame header, clear
/// the first byte of the LAME encoder string in that frame so symphonia's LAME branch reads
/// delay 0 and padding 0 (the Xing/Info frame is still skipped, as ffmpeg does).
fn mp3_clear_lame_trim_after_junk_prefix(data: &mut [u8]) {
    if mp3_header(data).is_some() {
        return;
    }
    let mut pos = 0usize;
    while pos + 4 <= data.len() {
        let Some(h) = mp3_header(&data[pos..]) else {
            pos += 1;
            continue;
        };
        let side = match (h.lsf, h.mono) {
            (false, true) => 17,
            (false, false) => 32,
            (true, true) => 9,
            (true, false) => 17,
        };
        let tag = pos + 4 + side;
        if !matches!(data.get(tag..tag + 4), Some(b"Xing" | b"Info")) {
            return;
        }
        let Some(flags) = read_u32_be(data, tag + 4) else {
            return;
        };
        let mut lame = tag + 8;
        if flags & 0x01 != 0 {
            lame += 4;
        }
        if flags & 0x02 != 0 {
            lame += 4;
        }
        if flags & 0x04 != 0 {
            lame += 100;
        }
        if flags & 0x08 != 0 {
            lame += 4;
        }
        if matches!(data.get(lame..lame + 4), Some(b"LAME" | b"Lavf" | b"Lavc")) {
            data[lame] = b'X';
        }
        return;
    }
}

/// Decode an ogg (Vorbis or Opus) file from disk.
pub fn read_ogg(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let data = std::fs::read(path)?;
    decode_ogg_data(&data)
}

/// Byte ranges of the physical streams in an Ogg file. A chained file is several complete
/// logical streams (each starting with a BOS page, usually with its own serial) concatenated in
/// one file; ffmpeg/pydub play every link, while symphonia replaces its track list at each link
/// and drops the later packets, so each link is decoded on its own and concatenated here.
fn ogg_chain_links(data: &[u8]) -> Vec<std::ops::Range<usize>> {
    let mut links = Vec::new();
    let start = skip_id3v2(data);
    if start + 27 > data.len() || &data[start..start + 4] != b"OggS" {
        links.push(0..data.len());
        return links;
    }
    let mut pos = start;
    let mut link_start = 0usize;
    let mut seen_data = false;
    while pos + 27 <= data.len() {
        // A concatenated tagged Ogg file can put an ID3v2 tag before any link; the tag belongs
        // to the link that follows it (symphonia and the Opus trim helpers skip a leading tag).
        let tag_start = pos;
        let after_tags = pos + skip_id3v2(&data[pos..]);
        if after_tags != pos {
            pos = after_tags;
            if pos + 27 > data.len() || &data[pos..pos + 4] != b"OggS" {
                break;
            }
        }
        if &data[pos..pos + 4] != b"OggS" {
            break;
        }
        let flags = data[pos + 5];
        let segments = data[pos + 26] as usize;
        let table_end = pos + 27 + segments;
        if table_end > data.len() {
            break;
        }
        let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
        if table_end + body > data.len() {
            break;
        }
        let bos = flags & 0x02 != 0;
        // Multiplexed logical streams open with consecutive BOS pages before any data page;
        // a BOS page after data has started opens the next link of a chained file when it
        // carries a Vorbis/Opus identification header. ffmpeg ignores a stray BOS flag on a
        // continuing page, so a comment/setup page marked BOS stays in the current link.
        let first_len = (data
            .get(pos + 27..table_end)
            .and_then(|s| s.first())
            .copied()
            .unwrap_or(0) as usize)
            .min(body);
        let payload = &data[table_end..table_end + first_len.min(8)];
        let ident = payload.starts_with(b"\x01vorbis") || payload.starts_with(b"OpusHead");
        if bos && seen_data && ident {
            links.push(link_start..tag_start);
            link_start = tag_start;
            seen_data = false;
        }
        if !bos {
            seen_data = true;
        }
        pos = table_end + body;
    }
    links.push(link_start..data.len());
    links
}

/// Decode Ogg Vorbis/Opus bytes, handling a chained file link by link (each link gets its own
/// Opus pre-skip and last-granule trim, as ffmpeg decodes it).
fn decode_ogg_data(data: &[u8]) -> Result<Audio, AudioError> {
    let start = skip_id3v2(data);
    if data.len() < start + 4 || &data[start..start + 4] != b"OggS" {
        return Err(AudioError::Decode(
            "not an Ogg file (no OggS page start after any ID3v2 tag)".to_string(),
        ));
    }
    let links = ogg_chain_links(data);
    if links.len() <= 1 {
        return decode_ogg_link(data);
    }
    let mut joined: Option<Audio> = None;
    for range in links {
        let link = &data[range];
        let audio = match decode_ogg_link(link) {
            Ok(audio) => audio,
            Err(_) if joined.is_some() => {
                // A download cut inside a later link (or a damaged link) leaves the complete
                // earlier links readable: ffmpeg 6.1.1 decodes those and drops the rest, so
                // stop here instead of failing the whole file.
                break;
            }
            Err(err) => return Err(err),
        };
        match &mut joined {
            None => joined = Some(audio),
            Some(first) => {
                if first.channels != audio.channels || first.sample_rate != audio.sample_rate {
                    return Err(AudioError::Decode(format!(
                        "chained Ogg streams differ in format ({} Hz {} ch then {} Hz {} ch)",
                        first.sample_rate, first.channels, audio.sample_rate, audio.channels
                    )));
                }
                ensure_source_room(
                    first.samples.len(),
                    audio.samples.len(),
                    first.channels as usize,
                )?;
                first.samples.extend_from_slice(&audio.samples);
            }
        }
    }
    joined.ok_or_else(|| AudioError::Unsupported("no decoded audio".into()))
}

/// ffmpeg's default audio stream among the multiplexed audio streams of one Ogg link: highest
/// score of `channels + 100_000_000*(has packets)` (Ogg streams carry no disposition bit; ties
/// go to the first stream). Filter the link's pages down to that logical stream so symphonia
/// decodes it instead of the first stream. A single audio stream is returned unchanged.
fn ogg_select_audio_stream(data: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    let start = skip_id3v2(data);
    let mut pages: Vec<(usize, usize, u32, bool, u64)> = Vec::new();
    let mut pos = start;
    while pos + 27 <= data.len() && &data[pos..pos + 4] == b"OggS" {
        let header_type = data[pos + 5];
        let granule = u64::from_le_bytes(data[pos + 6..pos + 14].try_into().unwrap());
        let serial = u32::from_le_bytes(data[pos + 14..pos + 18].try_into().unwrap());
        let segments = data[pos + 26] as usize;
        let table_end = pos + 27 + segments;
        if table_end > data.len() {
            break;
        }
        let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
        let end = table_end + body;
        if end > data.len() {
            break;
        }
        pages.push((pos, end, serial, header_type & 0x02 != 0, granule));
        pos = end;
    }
    struct Stream {
        serial: u32,
        channels: u16,
        has_packets: bool,
    }
    let mut streams: Vec<Stream> = Vec::new();
    for &(pstart, pend, serial, bos, _) in &pages {
        if !bos || streams.iter().any(|s| s.serial == serial) {
            continue;
        }
        let segments = data[pstart + 26] as usize;
        let payload = &data[pstart + 27 + segments..pend];
        let channels = if payload.starts_with(b"\x01vorbis") {
            payload.get(11).map(|&c| u16::from(c))
        } else if payload.starts_with(b"OpusHead") {
            payload.get(9).map(|&c| u16::from(c))
        } else {
            None
        };
        if let Some(channels) = channels {
            let has_packets = pages
                .iter()
                .any(|&(_, _, s, bos, granule)| s == serial && !bos && granule > 0);
            streams.push(Stream {
                serial,
                channels,
                has_packets,
            });
        }
    }
    if streams.len() <= 1 {
        return std::borrow::Cow::Borrowed(data);
    }
    let mut best: Option<(u64, u32)> = None;
    for stream in &streams {
        let mut score = u64::from(stream.channels);
        if stream.has_packets {
            score += 100_000_000;
        }
        if score > 0 && best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, stream.serial));
        }
    }
    let Some((_, selected)) = best else {
        return std::borrow::Cow::Borrowed(data);
    };
    let mut out = Vec::with_capacity(data.len());
    for &(pstart, pend, serial, _, _) in &pages {
        if serial == selected {
            out.extend_from_slice(&data[pstart..pend]);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Decode one physical Ogg stream. A cut download often ends inside the last page (or right
/// after the last complete page without its EOS flag); ffmpeg decodes the complete pages before
/// the cut, while symphonia refuses the whole stream with "unexpected end of file". When the
/// direct decode fails, trim to the last complete page, set its EOS flag and fix its CRC
/// (ffmpeg's Ogg demuxer does the same effectively) and try again.
fn decode_ogg_link(link: &[u8]) -> Result<Audio, AudioError> {
    let selected = ogg_select_audio_stream(link);
    let link = selected.as_ref();
    if let Some(err) = ogg_vorbis_header_error(link) {
        return Err(AudioError::Decode(err));
    }
    let normalized = ogg_normalize_bos(link);
    let link = normalized.as_deref().unwrap_or(link);
    let tags = ogg_normalize_opus_tags(link);
    let link = tags.as_deref().unwrap_or(link);
    let trim_for = |data: &[u8]| -> SymphoniaTrim {
        match (ogg_opus_head(data), ogg_last_granule(data)) {
            (Some(head), Some(granule)) => {
                let pre_skip = head
                    .get(10..12)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
                    .unwrap_or(0)
                    .min(24000);
                let end = usize::try_from(granule).unwrap_or(usize::MAX);
                SymphoniaTrim {
                    drop_frames: pre_skip,
                    keep_frames: Some(end.saturating_sub(pre_skip)),
                    sample_limit: MAX_SOURCE_SAMPLES,
                }
            }
            _ => SymphoniaTrim::default(),
        }
    };
    match decode_symphonia_core(
        Box::new(std::io::Cursor::new(link.to_vec())),
        Some("ogg"),
        None,
        None,
        trim_for(link),
    ) {
        Ok(audio) => Ok(audio),
        Err(err) => {
            if let Some(patched) = ogg_with_eos_if_truncated(link) {
                if let Ok(audio) = decode_symphonia_core(
                    Box::new(std::io::Cursor::new(patched.clone())),
                    Some("ogg"),
                    None,
                    None,
                    trim_for(&patched),
                ) {
                    return Ok(audio);
                }
            }
            Err(err)
        }
    }
}

/// (start, end) of every complete Ogg page in `data`, after any leading ID3v2 tag.
fn ogg_page_spans(data: &[u8]) -> Vec<(usize, usize)> {
    let mut pages = Vec::new();
    let mut pos = skip_id3v2(data);
    while pos + 27 <= data.len() && &data[pos..pos + 4] == b"OggS" {
        let segments = data[pos + 26] as usize;
        let table_end = pos + 27 + segments;
        if table_end > data.len() {
            break;
        }
        let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
        let end = table_end + body;
        if end > data.len() {
            break;
        }
        pages.push((pos, end));
        pos = end;
    }
    pages
}

fn ogg_set_crc(page: &mut [u8]) {
    page[22..26].copy_from_slice(&[0u8; 4]);
    let crc = ogg_crc32(page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
}

/// ffmpeg's Ogg/Vorbis parser requires the identification packet to be followed by a comment
/// packet (`\x03vorbis`) and a setup packet (`\x05vorbis`); it accepts almost any body after
/// those prefixes (even an empty/short comment) but refuses a missing or wrong type prefix or
/// a second identification packet. symphonia ignores those prefixes and decodes audio anyway.
fn ogg_vorbis_header_error(data: &[u8]) -> Option<String> {
    struct Headers {
        serial: u32,
        packets: Vec<[u8; 7]>,
        current: [u8; 7],
        have: usize,
    }
    let mut streams: Vec<Headers> = Vec::new();
    'pages: for (start, _) in ogg_page_spans(data) {
        let serial = u32::from_le_bytes(data[start + 14..start + 18].try_into().unwrap());
        let segments = data[start + 26] as usize;
        let table = &data[start + 27..start + 27 + segments];
        let mut body = start + 27 + segments;
        let idx = match streams.iter().position(|h| h.serial == serial) {
            Some(i) => i,
            None => {
                streams.push(Headers {
                    serial,
                    packets: Vec::new(),
                    current: [0u8; 7],
                    have: 0,
                });
                streams.len() - 1
            }
        };
        let h = &mut streams[idx];
        if h.packets.len() >= 3 {
            continue;
        }
        for &seg in table {
            let seg = seg as usize;
            let take = seg.min(7 - h.have);
            h.current[h.have..h.have + take].copy_from_slice(&data[body..body + take]);
            h.have += take;
            body += seg;
            if seg < 255 {
                h.packets.push(h.current);
                h.current = [0u8; 7];
                h.have = 0;
                if h.packets.len() == 3 {
                    if streams.iter().all(|s| s.packets.len() >= 3) {
                        break 'pages;
                    }
                    break;
                }
            }
        }
    }
    for h in &streams {
        if h.packets.first().is_none_or(|p| &p[..] != b"\x01vorbis") {
            continue;
        }
        if h.packets.get(1).is_none_or(|p| &p[..7] != b"\x03vorbis") {
            return Some(
                "malformed Vorbis stream: missing comment header (\x03vorbis)".to_string(),
            );
        }
        if h.packets.get(2).is_none_or(|p| &p[..7] != b"\x05vorbis") {
            return Some("malformed Vorbis stream: missing setup header (\x05vorbis)".to_string());
        }
    }
    None
}

/// ffmpeg accepts an Opus comment header as long as the second packet starts with
/// `OpusTags`; it ignores the Vorbis-comment payload after it (truncated vendor length,
/// absurd comment counts, junk). symphonia parses that payload and rejects the whole stream
/// when it is malformed. Rewrite the OpusTags packet to a minimal valid comment header
/// (`OpusTags`, zero vendor length, zero comments) when it starts with the signature, growing
/// a packet shorter than 16 bytes to 16 and fixing the page CRC. A packet without the
/// signature is left alone so symphonia rejects it, matching ffmpeg.
///
/// ffmpeg's Opus decoder also rejects a repeated `OpusTags` packet after the comment header
/// as an invalid audio packet and keeps decoding the rest; symphonia stops the stream on that
/// decoder error. Drop such packets (and the pages that become empty), renumbering later
/// pages of the stream and fixing their CRCs.
fn ogg_normalize_opus_tags(data: &[u8]) -> Option<Vec<u8>> {
    struct Page {
        start: usize,
        end: usize,
        serial: u32,
        segs: Vec<u8>,
        body_start: usize,
    }
    struct Packet {
        segs: Vec<(usize, usize)>,
        len: usize,
        sig: [u8; 8],
        sig_len: usize,
    }
    let mut pages: Vec<Page> = Vec::new();
    let mut pos = skip_id3v2(data);
    let mut tail = data.len();
    while pos + 27 <= data.len() && &data[pos..pos + 4] == b"OggS" {
        let segments = data[pos + 26] as usize;
        let table_end = pos + 27 + segments;
        if table_end > data.len() {
            break;
        }
        let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
        let end = table_end + body;
        if end > data.len() {
            break;
        }
        pages.push(Page {
            start: pos,
            end,
            serial: u32::from_le_bytes(data[pos + 14..pos + 18].try_into().unwrap()),
            segs: data[pos + 27..table_end].to_vec(),
            body_start: table_end,
        });
        pos = end;
        tail = pos;
    }
    let first = pages.first()?;
    if first.body_start + 8 > first.end
        || &data[first.body_start..first.body_start + 8] != b"OpusHead"
    {
        return None;
    }
    let serial = first.serial;
    let first_page_start = first.start;
    let seg_offsets: Vec<Vec<usize>> = pages
        .iter()
        .map(|page| {
            let mut off = 0usize;
            page.segs
                .iter()
                .map(|&seg| {
                    let at = off;
                    off += seg as usize;
                    at
                })
                .collect()
        })
        .collect();
    let mut seg_pkts: Vec<Vec<usize>> = pages
        .iter()
        .map(|page| vec![usize::MAX; page.segs.len()])
        .collect();
    let mut packets: Vec<Packet> = Vec::new();
    let mut cur_segs: Vec<(usize, usize)> = Vec::new();
    let mut cur_len = 0usize;
    let mut cur_sig = [0u8; 8];
    let mut cur_sig_len = 0usize;
    for (pi, page) in pages.iter().enumerate() {
        if page.serial != serial {
            continue;
        }
        for (si, &seg_byte) in page.segs.iter().enumerate() {
            if cur_segs.is_empty() {
                cur_len = 0;
                cur_sig = [0u8; 8];
                cur_sig_len = 0;
            }
            let seg = seg_byte as usize;
            if cur_sig_len < 8 {
                let take = (8 - cur_sig_len).min(seg);
                let abs = page.body_start + seg_offsets[pi][si];
                cur_sig[cur_sig_len..cur_sig_len + take].copy_from_slice(&data[abs..abs + take]);
                cur_sig_len += take;
            }
            cur_segs.push((pi, si));
            cur_len += seg;
            if seg < 255 {
                let idx = packets.len();
                for &(p, s) in &cur_segs {
                    seg_pkts[p][s] = idx;
                }
                packets.push(Packet {
                    segs: std::mem::take(&mut cur_segs),
                    len: cur_len,
                    sig: cur_sig,
                    sig_len: cur_sig_len,
                });
            }
        }
    }
    let tags = packets.get(1)?;
    if tags.sig_len < 8 || tags.sig != *b"OpusTags" {
        return None;
    }
    let packet_bytes = |pkt: &Packet| -> Vec<u8> {
        let mut bytes = Vec::with_capacity(pkt.len);
        for &(pi, si) in &pkt.segs {
            let len = pages[pi].segs[si] as usize;
            let abs = pages[pi].body_start + seg_offsets[pi][si];
            bytes.extend_from_slice(&data[abs..abs + len]);
        }
        bytes
    };
    let tags_rep = if tags.len >= 16 {
        let mut bytes = packet_bytes(tags);
        bytes[8..16].fill(0);
        bytes
    } else {
        // A packet shorter than 16 bytes must be one segment on one page to grow it.
        if tags.segs.len() != 1 {
            return None;
        }
        b"OpusTags\0\0\0\0\0\0\0\0".to_vec()
    };
    let tags_rep_len = tags_rep.len();
    let mut dropped = vec![false; packets.len()];
    for (i, pkt) in packets.iter().enumerate().skip(2) {
        if pkt.sig_len >= 8 && pkt.sig == *b"OpusTags" {
            dropped[i] = true;
        }
    }
    let last_serial_page = pages.iter().rposition(|page| page.serial == serial);
    let first_seq = u32::from_le_bytes(
        data[first_page_start + 18..first_page_start + 22]
            .try_into()
            .unwrap(),
    );
    let mut next_seq = first_seq;
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..first_page_start]);
    let mut tags_offset = 0usize;
    let mut prev_serial_out: Option<(usize, usize)> = None;
    for (pi, page) in pages.iter().enumerate() {
        if page.serial != serial {
            out.extend_from_slice(&data[page.start..page.end]);
            continue;
        }
        let orig_flags = data[page.start + 5];
        let orig_seq =
            u32::from_le_bytes(data[page.start + 18..page.start + 22].try_into().unwrap());
        let kept = page.segs.is_empty()
            || (0..page.segs.len()).any(|si| {
                let pkt = seg_pkts[pi][si];
                pkt == usize::MAX || !dropped[pkt]
            });
        if !kept {
            if orig_flags & 0x04 != 0 && Some(pi) == last_serial_page {
                if let Some((s, e)) = prev_serial_out {
                    out[s + 5] |= 0x04;
                    ogg_set_crc(&mut out[s..e]);
                }
            }
            continue;
        }
        let new_seq = next_seq;
        next_seq = next_seq.wrapping_add(1);
        let touched = (0..page.segs.len()).any(|si| {
            let pkt = seg_pkts[pi][si];
            pkt == 1 || (pkt != usize::MAX && dropped[pkt])
        });
        if !touched && new_seq == orig_seq {
            let start_out = out.len();
            out.extend_from_slice(&data[page.start..page.end]);
            prev_serial_out = Some((start_out, out.len()));
            continue;
        }
        let mut new_segs: Vec<u8> = Vec::with_capacity(page.segs.len());
        let mut body: Vec<u8> = Vec::with_capacity(page.end - page.body_start);
        for (si, &seg_byte) in page.segs.iter().enumerate() {
            let pkt = seg_pkts[pi][si];
            if pkt != usize::MAX && dropped[pkt] {
                continue;
            }
            let seg = seg_byte as usize;
            if pkt == 1 {
                if tags_rep_len == tags.len {
                    let end = tags_offset + seg;
                    body.extend_from_slice(&tags_rep[tags_offset..end]);
                    tags_offset = end;
                    new_segs.push(seg_byte);
                } else {
                    body.extend_from_slice(&tags_rep);
                    tags_offset = tags_rep_len;
                    new_segs.push(tags_rep_len as u8);
                }
            } else {
                let abs = page.body_start + seg_offsets[pi][si];
                body.extend_from_slice(&data[abs..abs + seg]);
                new_segs.push(seg_byte);
            }
        }
        let mut flags = orig_flags & !0x01;
        if let Some(first_si) = (0..page.segs.len()).find(|&si| {
            let pkt = seg_pkts[pi][si];
            pkt == usize::MAX || !dropped[pkt]
        }) {
            let pkt = seg_pkts[pi][first_si];
            if pkt == usize::MAX {
                flags |= orig_flags & 0x01;
            } else if packets[pkt].segs.first() != Some(&(pi, first_si)) {
                flags |= 0x01;
            }
        }
        let mut raw = Vec::with_capacity(27 + new_segs.len() + body.len());
        raw.extend_from_slice(&data[page.start..page.start + 27]);
        raw[5] = flags;
        raw[18..22].copy_from_slice(&new_seq.to_le_bytes());
        raw[26] = new_segs.len() as u8;
        raw.extend_from_slice(&new_segs);
        raw.extend_from_slice(&body);
        raw[22..26].fill(0);
        let crc = ogg_crc32(&raw);
        raw[22..26].copy_from_slice(&crc.to_le_bytes());
        let start_out = out.len();
        out.extend_from_slice(&raw);
        prev_serial_out = Some((start_out, out.len()));
    }
    out.extend_from_slice(&data[tail..]);
    Some(out)
}

/// symphonia's Ogg reader requires the first page to carry the BOS flag and rejects a BOS flag
/// on later pages, while ffmpeg ignores those flags (it decodes a first page without BOS and a
/// later page with BOS). Set BOS on the first page and clear it on every later page, fixing the
/// CRC of each changed page.
fn ogg_normalize_bos(data: &[u8]) -> Option<Vec<u8>> {
    let pages = ogg_page_spans(data);
    let changed = pages
        .iter()
        .enumerate()
        .any(|(i, &(start, _))| (data[start + 5] & 0x02 != 0) != (i == 0));
    if !changed {
        return None;
    }
    let mut out = data.to_vec();
    for (i, &(start, end)) in pages.iter().enumerate() {
        let flag = 0x02;
        let old = out[start + 5];
        let new = if i == 0 { old | flag } else { old & !flag };
        if new != old {
            out[start + 5] = new;
            ogg_set_crc(&mut out[start..end]);
        }
    }
    Some(out)
}

/// The Ogg CRC-32 (poly 0x04c11db7, init 0, no reflection, no final xor).
fn ogg_crc32(data: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &byte in data {
        crc ^= (byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04c1_1db7
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Start and end of the last complete Ogg page in `data` (after any leading ID3v2 tag).
fn ogg_last_complete_page(data: &[u8]) -> Option<(usize, usize)> {
    let mut pos = skip_id3v2(data);
    let mut last = None;
    while pos + 27 <= data.len() && &data[pos..pos + 4] == b"OggS" {
        let segments = data[pos + 26] as usize;
        let table_end = pos + 27 + segments;
        if table_end > data.len() {
            break;
        }
        let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
        let end = table_end + body;
        if end > data.len() {
            break;
        }
        last = Some((pos, end));
        pos = end;
    }
    last
}

/// For a stream with a partial trailing page or a last complete page missing its EOS flag,
/// return the complete pages with the last page marked EOS and its CRC recomputed. None when
/// the file already ends on a complete EOS page.
fn ogg_with_eos_if_truncated(data: &[u8]) -> Option<Vec<u8>> {
    let (start, end) = ogg_last_complete_page(data)?;
    if end == data.len() && data[start + 5] & 0x04 != 0 {
        return None;
    }
    let mut out = data[..end].to_vec();
    out[start + 5] |= 0x04;
    out[start + 22..start + 26].copy_from_slice(&[0u8; 4]);
    let crc = ogg_crc32(&out[start..end]);
    out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
    Some(out)
}

/// Decode a flac file from disk.
pub fn read_flac(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    decode_flac_data(std::fs::read(path)?)
}

/// Decode FLAC bytes, ignoring tag data some taggers append after the last frame (ID3v1, APEv2,
/// ID3v2) and trailing junk. ffmpeg stops at the stream's last frame; symphonia extends the last
/// frame's fragment into trailing bytes, fails its CRC, and reports an unexpected end of file.
fn decode_flac_data(data: Vec<u8>) -> Result<Audio, AudioError> {
    let tagged = flac_strip_trailing_tags(&data);
    if let Some(err) = flac_metadata_error(&data[..tagged]) {
        return Err(err);
    }
    if let Some(metadata_end) = flac_metadata_end(&data[..tagged]) {
        // ffmpeg refuses a frame whose explicit sample size differs from STREAMINFO's
        // ("switching bps mid-stream is not supported") instead of decoding it.
        if metadata_end < tagged {
            if let (Some(si_bits), Some(frame)) = (
                flac_streaminfo_bits(&data[..tagged]),
                flac_frame_info(&data[..tagged], metadata_end),
            ) {
                if let Some(frame_bits) = frame.bits {
                    if frame_bits != si_bits {
                        return Err(AudioError::Decode(format!(
                            "not a readable .flac file: STREAMINFO sample size {si_bits} disagrees with the frame header's {frame_bits} bits; ffmpeg rejects switching bps mid-stream"
                        )));
                    }
                }
            }
        }
        if let Some(max_blocksize) = flac_streaminfo_max_blocksize(&data[..tagged]) {
            if metadata_end < tagged {
                if let Some(filtered) =
                    flac_drop_over_max_blocksize(&data[..tagged], metadata_end, max_blocksize)
                {
                    if flac_frame_spans(&filtered, metadata_end).is_empty() {
                        return Err(AudioError::Decode(format!(
                            "not a readable .flac file: every FLAC frame exceeds STREAMINFO max_blocksize {max_blocksize}; ffmpeg decodes no audio"
                        )));
                    }
                    return decode_flac_data(filtered);
                }
            }
        }
        if metadata_end == tagged {
            // Metadata with no bytes after it: ffmpeg decodes zero samples whatever
            // STREAMINFO's total samples field claims.
            if let Some((sample_rate, channels, _)) = flac_streaminfo(&data[..tagged]) {
                return Ok(Audio {
                    samples: Vec::new(),
                    channels,
                    sample_rate,
                });
            }
        } else if flac_frames_last_end(&data[..tagged], metadata_end).is_none() {
            // No complete frame. ffmpeg's parser needs at least 10 bytes after the metadata
            // and a parseable frame header to start a frame (a cut first frame); trailing
            // junk or fewer than 10 bytes decode as an empty stream.
            if tagged - metadata_end >= 10
                && flac_frame_header_len(&data[..tagged], metadata_end).is_some()
            {
                return Err(flac_no_complete_frame());
            }
            if let Some((sample_rate, channels, _)) = flac_streaminfo(&data[..tagged]) {
                return Ok(Audio {
                    samples: Vec::new(),
                    channels,
                    sample_rate,
                });
            }
        }
    }
    if flac_metadata_end(&data[..tagged]).is_none()
        && flac_marker_at_start(&data[..tagged])
        && flac_has_complete_frame(&data[..tagged])
    {
        // A stream that starts with `fLaC` and a valid STREAMINFO but whose metadata chain
        // never terminates before EOF (missing last flag, padding size past EOF): ffmpeg's
        // demuxer yields no packets and does not scan for raw frames. Only files with complete
        // frames behind the broken metadata would otherwise be salvaged, so return empty audio
        // with STREAMINFO's layout like ffmpeg. Raw frames whose bytes happen to contain
        // `fLaC` later start without the marker and still take the raw-frame fallback.
        if let Some((sample_rate, channels, _)) = flac_streaminfo(&data[..tagged]) {
            return Ok(Audio {
                samples: Vec::new(),
                channels,
                sample_rate,
            });
        }
    }
    match decode_flac_standard(&data) {
        Ok(audio) => Ok(audio),
        Err(err) => decode_flac_raw_frames(&data).map_err(|_| err),
    }
}

/// True when the FLAC marker sits at the start of the stream after any leading ID3v2 tag.
fn flac_marker_at_start(data: &[u8]) -> bool {
    let base = skip_id3v2(data);
    data[base..].starts_with(b"fLaC")
}

/// True when any valid complete FLAC frame exists in `data` (the raw-frame fallback's scan).
fn flac_has_complete_frame(data: &[u8]) -> bool {
    let mut pos = 0usize;
    while pos + 6 <= data.len() {
        if data[pos] == 0xFF && (data[pos + 1] & 0xFE) == 0xF8 {
            if let Some(info) = flac_frame_info(data, pos) {
                if let (Some(sample_rate), Some(bits), 1..=8) =
                    (info.sample_rate, info.bits, info.channels)
                {
                    if sample_rate > 0 && bits > 0 && flac_frames_last_end(data, pos).is_some() {
                        return true;
                    }
                }
            }
        }
        pos += 1;
    }
    false
}

fn flac_no_complete_frame() -> AudioError {
    AudioError::Decode(
        "not a readable .flac file: it has no complete FLAC frame (cut inside or before its first frame); the file is truncated or damaged"
            .to_string(),
    )
}

/// Sample rate, channels and total sample count from the first STREAMINFO block.
fn flac_streaminfo(data: &[u8]) -> Option<(u32, u16, u64)> {
    let base = skip_id3v2(data);
    let marker = base + data[base..].windows(4).position(|w| w == b"fLaC")?;
    let p = marker + 4;
    if p + 4 + 34 > data.len() || data[p] & 0x7f != 0 {
        return None;
    }
    let body = &data[p + 4..p + 4 + 34];
    let packed = u64::from_be_bytes(body[10..18].try_into().ok()?);
    let sample_rate = ((packed >> 44) & 0xF_FFFF) as u32;
    let channels = (((packed >> 41) & 0x7) + 1) as u16;
    let total_samples = packed & 0xF_FFFF_FFFF;
    (sample_rate > 0 && channels > 0).then_some((sample_rate, channels, total_samples))
}

/// Metadata shapes ffmpeg 6.1.1 refuses at open: a second STREAMINFO block (the FLAC format
/// allows only one, as the first block) and a STREAMINFO whose max_blocksize is zero. The raw
/// frame fallback must not decode frames from such a file: ffmpeg opens none of them.
fn flac_metadata_error(data: &[u8]) -> Option<AudioError> {
    let base = skip_id3v2(data);
    let marker = base + data[base..].windows(4).position(|w| w == b"fLaC")?;
    let mut p = marker + 4;
    let mut saw_streaminfo = false;
    loop {
        if p + 4 > data.len() {
            return None;
        }
        let last = data[p] & 0x80 != 0;
        let len =
            ((data[p + 1] as usize) << 16) | ((data[p + 2] as usize) << 8) | data[p + 3] as usize;
        let body = p + 4;
        if data[p] & 0x7f == 0 {
            if saw_streaminfo {
                return Some(AudioError::Decode(
                    "not a readable .flac file: it has a second STREAMINFO metadata block (FLAC allows only one); ffmpeg refuses it"
                        .to_string(),
                ));
            }
            saw_streaminfo = true;
            if len >= 34 && body + 4 <= data.len() {
                let max_blocksize = u16::from_be_bytes([data[body + 2], data[body + 3]]);
                if max_blocksize == 0 {
                    return Some(AudioError::Decode(
                        "not a readable .flac file: STREAMINFO declares max_blocksize 0; ffmpeg refuses it"
                            .to_string(),
                    ));
                }
                if max_blocksize < 16 {
                    return Some(AudioError::Decode(format!(
                        "not a readable .flac file: STREAMINFO declares max_blocksize {max_blocksize} (< 16); ffmpeg refuses it"
                    )));
                }
            }
        }
        p = body.checked_add(len)?;
        if p > data.len() || last {
            return None;
        }
    }
}

/// STREAMINFO max_blocksize field of the first metadata block.
fn flac_streaminfo_max_blocksize(data: &[u8]) -> Option<u16> {
    let base = skip_id3v2(data);
    let marker = base + data[base..].windows(4).position(|w| w == b"fLaC")?;
    let p = marker + 4;
    if p + 4 + 34 > data.len() || data[p] & 0x7f != 0 {
        return None;
    }
    let body = &data[p + 4..p + 4 + 34];
    Some(u16::from_be_bytes([body[2], body[3]]))
}

/// Drop complete frames whose block size exceeds STREAMINFO's max_blocksize, as ffmpeg 6.1.1
/// does ("blocksize N > M", decode_frame() failed): the remaining frames still decode. Returns
/// `None` when no frame needs dropping. Trailing incomplete bytes are dropped when filtering,
/// since only complete frame spans are rebuilt.
fn flac_drop_over_max_blocksize(
    data: &[u8],
    metadata_end: usize,
    max_blocksize: u16,
) -> Option<Vec<u8>> {
    let spans = flac_frame_spans(data, metadata_end);
    let mut over = false;
    for &(start, _) in &spans {
        if flac_frame_info(data, start).is_some_and(|info| info.block_size > max_blocksize) {
            over = true;
            break;
        }
    }
    if !over {
        return None;
    }
    let mut out = data[..metadata_end].to_vec();
    for (start, end) in spans {
        if let Some(info) = flac_frame_info(data, start) {
            if info.block_size <= max_blocksize {
                out.extend_from_slice(&data[start..end]);
            }
        }
    }
    flac_clear_total_samples(&mut out);
    Some(out)
}

/// Sample size in bits declared by the first STREAMINFO block.
fn flac_streaminfo_bits(data: &[u8]) -> Option<u8> {
    let base = skip_id3v2(data);
    let marker = base + data[base..].windows(4).position(|w| w == b"fLaC")?;
    let p = marker + 4;
    if p + 4 + 34 > data.len() || data[p] & 0x7f != 0 {
        return None;
    }
    let body = &data[p + 4..p + 4 + 34];
    let packed = u64::from_be_bytes(body[10..18].try_into().ok()?);
    Some(((packed >> 36) & 0x1F) as u8 + 1)
}

fn decode_flac_standard(data: &[u8]) -> Result<Audio, AudioError> {
    use std::sync::Arc;
    let tagged = flac_strip_trailing_tags(data);
    if tagged == data.len() {
        let shared: Arc<[u8]> = Arc::from(data);
        let err =
            match decode_symphonia(Box::new(std::io::Cursor::new(shared.clone())), Some("flac")) {
                Ok(audio) => return Ok(audio),
                Err(err) => err,
            };
        if let Some(end) = flac_last_frame_end(&shared) {
            if end < shared.len() {
                if let Ok(audio) = decode_flac_prefix(&shared[..end]) {
                    return Ok(audio);
                }
            }
        }
        return Err(err);
    }
    let first = data[..tagged].to_vec();
    match decode_symphonia(Box::new(std::io::Cursor::new(first)), Some("flac")) {
        Ok(audio) => Ok(audio),
        Err(err) => {
            if let Some(end) = flac_last_frame_end(data) {
                if end < tagged {
                    if let Ok(audio) = decode_flac_prefix(&data[..end]) {
                        return Ok(audio);
                    }
                }
            }
            Err(err)
        }
    }
}

/// ffmpeg decodes raw FLAC frames even when the `fLaC` magic (or its metadata) is missing: the
/// frame header carries rate, channels and sample size. Wrap the bytes from the first valid frame
/// header in a synthetic STREAMINFO (length unknown, MD5 absent) so symphonia's decoder can play
/// them; later bytes are the raw frames unchanged.
fn decode_flac_raw_frames(data: &[u8]) -> Result<Audio, AudioError> {
    // Trim trailing tags before scanning, and stop at the last complete frame: symphonia extends
    // the last frame into trailing junk or a cut frame, fails its CRC, and drops that frame where
    // ffmpeg keeps it (oracle review of d4aeb2c).
    let trimmed = flac_strip_trailing_tags(data);
    let data = &data[..trimmed];
    let mut pos = 0usize;
    while pos + 6 <= data.len() {
        if data[pos] == 0xFF && (data[pos + 1] & 0xFE) == 0xF8 {
            if let Some(info) = flac_frame_info(data, pos) {
                if let (Some(sample_rate), Some(bits), 1..=8) =
                    (info.sample_rate, info.bits, info.channels)
                {
                    if sample_rate > 0 && bits > 0 {
                        let Some(end) = flac_frames_last_end(data, pos) else {
                            pos += 1;
                            continue;
                        };
                        let mut wrapped = flac_synthetic_header(
                            info.block_size,
                            sample_rate,
                            info.channels,
                            bits,
                        );
                        wrapped.extend_from_slice(&data[pos..end]);
                        if let Ok(audio) =
                            decode_symphonia(Box::new(std::io::Cursor::new(wrapped)), Some("flac"))
                        {
                            return Ok(audio);
                        }
                    }
                }
            }
        }
        pos += 1;
    }
    Err(AudioError::Decode("no FLAC frame header found".to_string()))
}

/// Minimal FLAC header: `fLaC`, a last STREAMINFO block with unknown frame sizes, total samples
/// and MD5, carrying the rate/channels/bits read from the first raw frame header.
fn flac_synthetic_header(block_size: u16, sample_rate: u32, channels: u8, bits: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(42);
    out.extend_from_slice(b"fLaC");
    out.extend_from_slice(&[0x80, 0x00, 0x00, 0x22]);
    let bs = block_size.clamp(16, 65535).to_be_bytes();
    out.extend_from_slice(&bs);
    out.extend_from_slice(&bs);
    out.extend_from_slice(&[0u8; 6]);
    let packed: u64 = ((sample_rate as u64 & 0xF_FFFF) << 44)
        | (((channels as u64 - 1) & 7) << 41)
        | (((bits as u64 - 1) & 0x1F) << 36);
    out.extend_from_slice(&packed.to_be_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out
}

/// Decode a FLAC stream cut at a complete-frame boundary. Symphonia's FLAC demuxer refuses a
/// stream that ends before STREAMINFO's total sample count (a truncated file); ffmpeg decodes the
/// frames present. Mark the length unknown (STREAMINFO total_samples = 0, a legal FLAC value
/// meaning unknown) so symphonia returns the complete frames instead of an EOF error.
fn decode_flac_prefix(prefix: &[u8]) -> Result<Audio, AudioError> {
    let mut patched = prefix.to_vec();
    flac_clear_total_samples(&mut patched);
    decode_symphonia(Box::new(std::io::Cursor::new(patched)), Some("flac"))
}

/// Zero the 36-bit STREAMINFO total_samples field when the block is present.
fn flac_clear_total_samples(data: &mut [u8]) {
    let base = skip_id3v2(data);
    let Some(rel) = data[base..].windows(4).position(|w| w == b"fLaC") else {
        return;
    };
    // Metadata block header (4 bytes) then the 34-byte STREAMINFO body; total_samples is the
    // low 36 bits of the 8-byte group at body offset 10.
    let body = base + rel + 8;
    if body + 18 <= data.len() && data[body - 4] & 0x7f == 0 {
        data[body + 13] &= 0xF0;
        data[body + 14..body + 18].fill(0);
    }
}

/// End of a FLAC stream before trailing tag data (ID3v1, APEv2, ID3v2.4 footer) at the very end.
fn flac_strip_trailing_tags(data: &[u8]) -> usize {
    let mut len = data.len();
    loop {
        if len >= 128 && &data[len - 128..len - 125] == b"TAG" {
            len -= 128;
            continue;
        }
        if len >= 32 && &data[len - 32..len - 24] == b"APETAGEX" {
            let size = u32::from_le_bytes(data[len - 20..len - 16].try_into().unwrap()) as usize;
            let flags = u32::from_le_bytes(data[len - 12..len - 8].try_into().unwrap());
            let header = if flags & 0x8000_0000 != 0 { 32 } else { 0 };
            if size >= 32 && size.saturating_add(header) <= len {
                len -= size + header;
                continue;
            }
        }
        if len >= 10 && &data[len - 10..len - 7] == b"3DI" {
            let s = &data[len - 6..len - 2];
            if s.iter().all(|b| b & 0x80 == 0) {
                let size = ((s[0] as usize) << 21)
                    | ((s[1] as usize) << 14)
                    | ((s[2] as usize) << 7)
                    | s[3] as usize;
                if size + 20 <= len {
                    len -= size + 20;
                    continue;
                }
            }
        }
        break;
    }
    len
}

struct FlacFrameInfo {
    len: usize,
    block_size: u16,
    sample_rate: Option<u32>,
    channels: u8,
    bits: Option<u8>,
}

/// Header length of a FLAC frame starting at `p` when `p` holds a valid frame header (sync,
/// reserved bits, block/sample-rate/channel/sample-size codes, UTF-8 number and CRC-8).
fn flac_frame_header_len(data: &[u8], p: usize) -> Option<usize> {
    flac_frame_info(data, p).map(|info| info.len)
}

/// Parse a FLAC frame header's fields (rate/sample size are `None` when the header defers to
/// STREAMINFO, code 0).
fn flac_frame_info(data: &[u8], p: usize) -> Option<FlacFrameInfo> {
    if p + 6 > data.len() || data[p] != 0xFF || (data[p + 1] & 0xFE) != 0xF8 {
        return None;
    }
    let b2 = data[p + 2];
    let b3 = data[p + 3];
    let (bs, sr) = (b2 >> 4, b2 & 0x0F);
    let (ch, ss) = (b3 >> 4, (b3 >> 1) & 0x07);
    if b3 & 0x01 != 0 || ch > 10 || sr == 15 || ss == 3 || ss == 7 {
        return None;
    }
    let mut i = p + 4;
    let first = *data.get(i)?;
    let n = if first < 0x80 {
        1
    } else {
        first.leading_zeros() as usize
    };
    if !(1..=7).contains(&n) || i + n > data.len() {
        return None;
    }
    if data[i + 1..i + n].iter().any(|&b| b & 0xC0 != 0x80) {
        return None;
    }
    i += n;
    let bs_pos = i;
    i += match bs {
        6 => 1,
        7 => 2,
        _ => 0,
    };
    let sr_pos = i;
    i += match sr {
        12 => 1,
        13 | 14 => 2,
        _ => 0,
    };
    if i >= data.len() {
        return None;
    }
    let mut crc = 0u8;
    for &b in &data[p..=i] {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    if crc != 0 {
        return None;
    }
    let block_size = match bs {
        1 => 192,
        2 => 576,
        3 => 1152,
        4 => 2304,
        5 => 4608,
        6 => data[bs_pos] as u16 + 1,
        7 => u16::from_be_bytes([data[bs_pos], data[bs_pos + 1]]) + 1,
        8..=15 => 256u16 << (bs - 8),
        _ => 4096,
    };
    let sample_rate = match sr {
        0 => None,
        1 => Some(88200),
        2 => Some(176400),
        3 => Some(192000),
        4 => Some(8000),
        5 => Some(16000),
        6 => Some(22050),
        7 => Some(24000),
        8 => Some(32000),
        9 => Some(44100),
        10 => Some(48000),
        11 => Some(96000),
        12 => Some(data[sr_pos] as u32 * 1000),
        13 => Some(u16::from_be_bytes([data[sr_pos], data[sr_pos + 1]]) as u32),
        14 => Some(u16::from_be_bytes([data[sr_pos], data[sr_pos + 1]]) as u32 * 10),
        _ => None,
    };
    let channels = if ch <= 7 { ch + 1 } else { 2 };
    let bits = match ss {
        1 => Some(8),
        2 => Some(12),
        4 => Some(16),
        5 => Some(20),
        6 => Some(24),
        _ => None,
    };
    Some(FlacFrameInfo {
        len: i + 1 - p,
        block_size,
        sample_rate,
        channels,
        bits,
    })
}

fn flac_crc16(mut crc: u16, byte: u8) -> u16 {
    crc ^= (byte as u16) << 8;
    for _ in 0..8 {
        crc = if crc & 0x8000 != 0 {
            (crc << 1) ^ 0x8005
        } else {
            crc << 1
        };
    }
    crc
}

/// End of the last complete FLAC frame: find the STREAMINFO/metadata block chain after the
/// `fLaC` marker, then walk frames from the first one using each frame's CRC-16 footer (CRC over
/// the whole frame including the footer is zero) to find where it ends. Stops at the first
/// incomplete frame or trailing junk, so a file cut short yields the end of its last complete
/// frame (ffmpeg decodes those frames) and trailing tags are dropped. A scan over every byte for
/// frame sync misreads payload bytes as headers; walking contiguously from the metadata end does
/// not.
fn flac_last_frame_end(data: &[u8]) -> Option<usize> {
    let p = flac_metadata_end(data)?;
    flac_frames_last_end(data, p)
}

/// End of the `fLaC` metadata block chain (the byte after the last metadata block).
fn flac_metadata_end(data: &[u8]) -> Option<usize> {
    let base = skip_id3v2(data);
    let marker = base + data[base..].windows(4).position(|w| w == b"fLaC")?;
    let mut p = marker + 4;
    loop {
        if p + 4 > data.len() {
            return None;
        }
        let last = data[p] & 0x80 != 0;
        let len =
            ((data[p + 1] as usize) << 16) | ((data[p + 2] as usize) << 8) | data[p + 3] as usize;
        p = p.checked_add(4 + len)?;
        if p > data.len() {
            return None;
        }
        if last {
            return Some(p);
        }
    }
}

/// End of the last complete FLAC frame starting contiguously at `p`, using each frame's CRC-16
/// footer (CRC over the whole frame including the footer is zero). Stops at the first incomplete
/// frame or trailing junk. Used by both the magic path (after metadata) and the raw-frame
/// fallback (from the first valid frame header).
fn flac_frames_last_end(data: &[u8], p: usize) -> Option<usize> {
    flac_frame_spans(data, p).last().map(|&(_, end)| end)
}

/// Complete frame byte spans starting contiguously at `p` (see [`flac_frames_last_end`]).
fn flac_frame_spans(data: &[u8], mut p: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    while p < data.len() {
        if flac_frame_header_len(data, p).is_none() {
            break;
        }
        let mut crc = 0u16;
        let mut end = None;
        let mut last_zero = None;
        for (j, &b) in data[p..].iter().enumerate() {
            crc = flac_crc16(crc, b);
            if crc == 0 && j >= 6 {
                let e = p + j + 1;
                // A CRC-16 hits zero about once per 64 KiB of payload; only a boundary
                // followed by another valid frame header or the end of the stream is the
                // frame end. Otherwise keep scanning and remember the last candidate for a
                // final frame followed by trailing junk.
                if e == data.len() || flac_frame_header_len(data, e).is_some() {
                    end = Some(e);
                    break;
                }
                last_zero = Some(e);
            }
        }
        match end.or(last_zero) {
            Some(e) => {
                spans.push((p, e));
                p = e;
            }
            None => break,
        }
    }
    spans
}

/// Decode an ADTS AAC (`.aac`) file from disk.
pub fn read_aac(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    decode_aac_data(std::fs::read(path)?)
}

/// Decode an ADTS AAC stream, keeping the complete frames of a cut file as ffmpeg does: its
/// demuxer drops a trailing partial frame instead of failing on it. Symphonia returns EOF on a
/// partial frame, so on error retry the prefix ending at the last complete ADTS frame.
fn decode_aac_data(data: Vec<u8>) -> Result<Audio, AudioError> {
    use std::sync::Arc;
    let shared: Arc<[u8]> = data.into();
    match decode_symphonia(Box::new(std::io::Cursor::new(shared.clone())), Some("aac")) {
        Ok(audio) => Ok(audio),
        Err(err) => {
            if let Some(end) = adts_last_frame_end(&shared) {
                if end < shared.len() {
                    if let Ok(audio) = decode_symphonia(
                        Box::new(std::io::Cursor::new(shared[..end].to_vec())),
                        Some("aac"),
                    ) {
                        return Ok(audio);
                    }
                }
                // Symphonia's ADTS probe needs a second frame header to accept the stream, so a
                // file holding exactly one complete frame plus a cut or missing next frame fails
                // to probe. Decode the frame twice and keep the first half, matching ffmpeg which
                // keeps the complete frame.
                if let Some((start, frame_end)) = adts_first_frame(&shared) {
                    if frame_end == end {
                        let frame = &shared[start..frame_end];
                        let mut doubled = Vec::with_capacity(frame.len() * 2);
                        doubled.extend_from_slice(frame);
                        doubled.extend_from_slice(frame);
                        if let Ok(audio) =
                            decode_symphonia(Box::new(std::io::Cursor::new(doubled)), Some("aac"))
                        {
                            let frames = audio.frames();
                            if frames > 0 && frames % 2 == 0 {
                                let keep = frames / 2 * audio.channels as usize;
                                return Ok(Audio {
                                    samples: audio.samples[..keep].to_vec(),
                                    channels: audio.channels,
                                    sample_rate: audio.sample_rate,
                                });
                            }
                        }
                    }
                }
            }
            Err(err)
        }
    }
}

/// End of the last complete ADTS frame in `data` (after any leading ID3v2 tag). Resyncs to the
/// first 12-bit syncword like ffmpeg, then walks contiguous frames; returns `None` when no
/// complete frame is present.
fn adts_last_frame_end(data: &[u8]) -> Option<usize> {
    let mut p = skip_id3v2(data);
    let mut end = None;
    while p + 7 <= data.len() {
        let sync = data[p] == 0xFF && (data[p + 1] & 0xF6) == 0xF0;
        if !sync {
            if end.is_some() {
                break;
            }
            p += 1;
            continue;
        }
        let header = if data[p + 1] & 1 == 1 { 7 } else { 9 };
        if p + header > data.len() {
            break;
        }
        let len = (((data[p + 3] & 0x03) as usize) << 11)
            | ((data[p + 4] as usize) << 3)
            | ((data[p + 5] as usize) >> 5);
        if len < header || p + len > data.len() {
            break;
        }
        p += len;
        end = Some(p);
    }
    end
}

/// Start and end of the first complete ADTS frame in `data` (after any leading ID3v2 tag), as
/// ffmpeg's demuxer finds it: resync to the first 12-bit syncword, then use that frame's length.
fn adts_first_frame(data: &[u8]) -> Option<(usize, usize)> {
    let mut p = skip_id3v2(data);
    while p + 7 <= data.len() {
        let sync = data[p] == 0xFF && (data[p + 1] & 0xF6) == 0xF0;
        if !sync {
            p += 1;
            continue;
        }
        let header = if data[p + 1] & 1 == 1 { 7 } else { 9 };
        if p + header > data.len() {
            return None;
        }
        let len = (((data[p + 3] & 0x03) as usize) << 11)
            | ((data[p + 4] as usize) << 3)
            | ((data[p + 5] as usize) >> 5);
        if len < header || p + len > data.len() {
            return None;
        }
        return Some((p, p + len));
    }
    None
}

/// Decode an AAC-in-MP4 (`.m4a`) file from disk. symphonia ignores the MP4 edit list, so the
/// `elst` entries are applied here as ffmpeg does: the first trims its `media_time` priming
/// samples from the front and stops before packets past its duration, and later edits append
/// whole packets starting at or after their `media_time` and below their end (packet
/// granularity; an empty edit after a non-empty one is a later edit at media time -1, as
/// ffmpeg's mov_build_index reads it).
pub fn read_m4a(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    let data = std::fs::read(path)?;
    let mut data = data;
    mp4_trim_truncated_moov(&mut data);
    mp4_normalize_nested_sizes(&mut data);
    mp4_normalize_elst_counts(&mut data);
    let track_id = mp4_default_audio_track_id(&data);
    let edits = mp4_edits_for_track(&data, track_id);
    decode_symphonia_with_edits(
        Box::new(std::io::Cursor::new(data)),
        Some("m4a"),
        edits.as_deref(),
        track_id,
    )
}

/// ffmpeg decodes an MP4 whose final `moov` is cut off as long as the boxes it needs are
/// complete; symphonia's probe rejects the file when `moov`'s declared size runs past EOF.
/// Trim the trailing incomplete child box(es) of a truncated `moov` and rewrite its size to the
/// last complete child, leaving the audio metadata intact. An incomplete container child
/// (`trak`, `mdia`, ...) is trimmed the same way instead of dropped, so a cut inside its
/// trailing box keeps the track (ffmpeg parses the complete children it needs).
fn mp4_trim_truncated_moov(buf: &mut Vec<u8>) {
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let size32 = u32::from_be_bytes(buf[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (header, size) = match size32 {
            1 if pos + 16 <= buf.len() => {
                let n = u64::from_be_bytes(buf[pos + 8..pos + 16].try_into().unwrap());
                (16usize, n)
            }
            0 => {
                // ISO BMFF: size 0 means the box runs to the end of the file (ffmpeg accepts
                // a final `moov` written this way; symphonia rejects the size as EOF).
                let remaining = buf.len() - pos;
                if remaining <= u32::MAX as usize {
                    buf[pos..pos + 4].copy_from_slice(&(remaining as u32).to_be_bytes());
                }
                (8usize, remaining as u64)
            }
            n => (8usize, n as u64),
        };
        if size < header as u64 {
            break;
        }
        let end = pos.saturating_add(usize::try_from(size).unwrap_or(usize::MAX));
        if &kind == b"moov" && end > buf.len() {
            mp4_trim_incomplete_box(buf, pos);
            return;
        }
        if end > buf.len() {
            break;
        }
        pos = end;
    }
}

/// Box kinds whose body is a sequence of child boxes and which may themselves be cut short
/// by a truncated download; trimming them to their last complete child keeps a `moov`/`trak`
/// ffmpeg can still parse.
fn mp4_is_container(kind: &[u8; 4]) -> bool {
    matches!(
        kind,
        b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"edts" | b"dinf"
    )
}

/// Trim the incomplete container box starting at `start` (its declared end runs past EOF) to
/// the end of its last complete child, recursing when that trailing child is itself an
/// incomplete container. Rewrites the box's size field (32- or 64-bit) and truncates `buf`
/// to the new end. Returns the new end, or `None` when the box has no complete child and is
/// dropped instead.
fn mp4_trim_incomplete_box(buf: &mut Vec<u8>, start: usize) -> Option<usize> {
    if start + 8 > buf.len() {
        return None;
    }
    let size32 = u32::from_be_bytes(buf[start..start + 4].try_into().unwrap());
    let kind = [
        buf[start + 4],
        buf[start + 5],
        buf[start + 6],
        buf[start + 7],
    ];
    if !mp4_is_container(&kind) {
        return None;
    }
    let (header, wide) = match size32 {
        1 if start + 16 <= buf.len() => (16usize, true),
        0 => return None,
        _ => (8usize, false),
    };
    let mut p = start + header;
    let mut last = p;
    while p + 8 <= buf.len() {
        let csz32 = u32::from_be_bytes(buf[p..p + 4].try_into().unwrap()) as u64;
        let (chdr, csz) = match csz32 {
            1 if p + 16 <= buf.len() => {
                let n = u64::from_be_bytes(buf[p + 8..p + 16].try_into().unwrap());
                (16usize, n)
            }
            0 => (8usize, (buf.len() - p) as u64),
            n => (8usize, n),
        };
        if csz < chdr as u64 {
            break;
        }
        let cend = match usize::try_from(csz).ok().and_then(|n| p.checked_add(n)) {
            Some(end) => end,
            None => break,
        };
        if cend > buf.len() {
            if let Some(new_end) = mp4_trim_incomplete_box(buf, p) {
                last = new_end;
            }
            break;
        }
        last = cend;
        p = cend;
    }
    if last <= start + header {
        return None;
    }
    buf.truncate(last);
    let new_size = (last - start) as u64;
    if wide {
        buf[start + 8..start + 16].copy_from_slice(&new_size.to_be_bytes());
    } else if new_size <= u32::MAX as u64 {
        buf[start..start + 4].copy_from_slice(&(new_size as u32).to_be_bytes());
    }
    Some(last)
}

/// ffmpeg's ISO-BMFF reader treats a child box whose size runs past its parent (a size-0 box
/// inside a container, or a declared size larger than the parent's remaining bytes) as ending
/// at the parent's end, and still reads the boxes it swallows at their original nesting level;
/// symphonia refuses both shapes. Rewrite such child sizes in place to the bytes left in their
/// parent and shrink `edts` to its leading `elst`, so swallowed boxes (`mdia`, ...) stay
/// siblings where symphonia needs them.
fn mp4_normalize_nested_sizes(buf: &mut [u8]) {
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let size32 = u32::from_be_bytes(buf[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (header, size) = match size32 {
            1 if pos + 16 <= buf.len() => {
                let n = u64::from_be_bytes(buf[pos + 8..pos + 16].try_into().unwrap());
                (16usize, usize::try_from(n).unwrap_or(usize::MAX))
            }
            0 => (8usize, buf.len() - pos),
            n => (8usize, n),
        };
        if size < header || size > buf.len() - pos {
            break;
        }
        if &kind == b"moov" {
            mp4_normalize_child_sizes(buf, pos + header, pos + size, false);
        }
        pos += size;
    }
}

/// Recursive worker for [`mp4_normalize_nested_sizes`]: normalize the boxes in `buf[start..end]`.
fn mp4_normalize_child_sizes(buf: &mut [u8], start: usize, end: usize, in_edts: bool) {
    let mut p = start;
    while p + 8 <= end {
        let size32 = u32::from_be_bytes(buf[p..p + 4].try_into().unwrap());
        let kind = [buf[p + 4], buf[p + 5], buf[p + 6], buf[p + 7]];
        // ffmpeg tolerates a malformed `elst` box whose size is 4 or 8 (no usable body) by
        // dropping the edit list and reading the rest of `edts`; symphonia rejects the box.
        // Replace it with a `free` box spanning the rest of `edts` (its only child normally).
        if in_edts && &kind == b"elst" && (size32 == 4 || size32 == 8) {
            let remaining = end - p;
            if remaining <= u32::MAX as usize {
                buf[p..p + 4].copy_from_slice(&(remaining as u32).to_be_bytes());
                buf[p + 4..p + 8].copy_from_slice(b"free");
                p = end;
                continue;
            }
            break;
        }
        let (header, size) = match size32 {
            1 if p + 16 <= end => {
                let n = u64::from_be_bytes(buf[p + 8..p + 16].try_into().unwrap());
                (16usize, usize::try_from(n).unwrap_or(usize::MAX))
            }
            0 => (8usize, end - p),
            n => (8usize, n as usize),
        };
        if size < header {
            break;
        }
        let mut declared_end = p.saturating_add(size);
        // An empty `edts` header (size 8) followed by its `elst` as a sibling: ffmpeg's flat
        // atom reader still applies that edit list; fold the elst back into `edts`.
        if &kind == b"edts" && size32 == 8 {
            let mut q = p + 8;
            while q + 8 <= end && &buf[q + 4..q + 8] == b"elst" {
                let esz = u32::from_be_bytes(buf[q..q + 4].try_into().unwrap()) as usize;
                if esz < 8 || q + esz > end {
                    break;
                }
                q += esz;
            }
            if q > p + 8 && q - p <= u32::MAX as usize {
                buf[p..p + 4].copy_from_slice(&((q - p) as u32).to_be_bytes());
                declared_end = q;
            }
        }
        // An empty `mdia` header (size 8) whose children follow as `trak` siblings: ffmpeg's
        // flat reader still parses mdhd/hdlr/minf; restore them inside `mdia`.
        if &kind == b"mdia" && size32 == 8 && end - p > 8 {
            let new_size = end - p;
            if new_size <= u32::MAX as usize {
                buf[p..p + 4].copy_from_slice(&(new_size as u32).to_be_bytes());
                declared_end = end;
            }
        }
        let cend = declared_end.min(end);
        let rewrite = size32 == 0 || declared_end > end;
        if rewrite {
            if header == 16 {
                buf[p + 8..p + 16].copy_from_slice(&((cend - p) as u64).to_be_bytes());
            } else if cend - p <= u32::MAX as usize {
                buf[p..p + 4].copy_from_slice(&((cend - p) as u32).to_be_bytes());
            } else {
                break;
            }
        }
        if mp4_is_container(&kind) {
            mp4_normalize_child_sizes(buf, p + header, cend, &kind == b"edts");
        }
        // ffmpeg reads the boxes a malformed `edts` swallows while still treating them as
        // children of the track; symphonia looks for them directly under `trak`. Shrink `edts`
        // to its leading `elst` box(es) so the swallowed boxes become those direct siblings
        // again.
        if &kind == b"edts" && p + header + 8 <= cend {
            let mut q = p + header;
            while q + 8 <= cend && &buf[q + 4..q + 8] == b"elst" {
                let esz = u32::from_be_bytes(buf[q..q + 4].try_into().unwrap()) as usize;
                if esz < 8 || q + esz > cend {
                    break;
                }
                q += esz;
            }
            if q > p + header && q < cend {
                if header == 16 {
                    buf[p + 8..p + 16].copy_from_slice(&((q - p) as u64).to_be_bytes());
                } else if q - p <= u32::MAX as usize {
                    buf[p..p + 4].copy_from_slice(&((q - p) as u32).to_be_bytes());
                }
                p = q;
                continue;
            }
        }
        p = cend;
    }
}

/// ffmpeg's MP4 demuxer derives an `elst`'s entries from the box length, ignoring the declared
/// entry count (a muxer can write a count smaller or larger than the entries it padded; trailing
/// bytes that do not form a whole entry are dropped). symphonia trusts the count and fails on a
/// short atom, so rewrite every `elst` count in place to the number of complete entries before
/// decoding. Entry bytes are untouched.
fn mp4_normalize_elst_counts(buf: &mut [u8]) {
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let size32 = u32::from_be_bytes(buf[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (header, size) = match size32 {
            1 if pos + 16 <= buf.len() => {
                let n = u64::from_be_bytes(buf[pos + 8..pos + 16].try_into().unwrap());
                (16usize, usize::try_from(n).unwrap_or(usize::MAX))
            }
            0 => (8usize, buf.len() - pos),
            n => (8usize, n),
        };
        if size < header || size > buf.len() - pos {
            break;
        }
        let body = &mut buf[pos + header..pos + size];
        match &kind {
            b"moov" | b"trak" | b"edts" => mp4_normalize_elst_counts(body),
            b"elst" if body.len() >= 8 => {
                // ffmpeg reads any version other than 1 with 32-bit entries; symphonia
                // rejects unknown versions, so normalize them to 0.
                if body[0] > 1 {
                    body[0] = 0;
                }
                let entry_size = if body[0] == 1 { 20 } else { 12 };
                let actual = ((body.len() - 8) / entry_size).min(u32::MAX as usize) as u32;
                let declared = u32::from_be_bytes(body[4..8].try_into().unwrap());
                if declared != actual {
                    body[4..8].copy_from_slice(&actual.to_be_bytes());
                }
            }
            _ => {}
        }
        pos += size;
    }
}

/// Iterate the boxes of an ISO-BMFF buffer as (fourcc, body). Handles 64-bit and to-end sizes.
fn mp4_boxes(mut buf: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    while buf.len() >= 8 {
        let size32 = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        let kind = [buf[4], buf[5], buf[6], buf[7]];
        let (header, size) = match size32 {
            1 if buf.len() >= 16 => {
                let mut b = [0u8; 8];
                b.copy_from_slice(&buf[8..16]);
                (16, u64::from_be_bytes(b) as usize)
            }
            0 => (8, buf.len()),
            n => (8, n),
        };
        if size < header || size > buf.len() {
            break;
        }
        out.push((kind, &buf[header..size]));
        buf = &buf[size..];
    }
    out
}

/// One `elst` entry of the audio (`soun`) track, as ffmpeg's MP4 demuxer reads it.
#[derive(Debug, PartialEq, Eq)]
struct Mp4Edit {
    /// Start offset in track media timescale units (samples at the sample rate for audio).
    /// Negative only for an empty edit (`-1`); ffmpeg keeps that value and applies the entry
    /// with it when it comes after a non-empty edit.
    media_time: i64,
    /// End of the edit in media timescale units, when both `mvhd` and `mdhd` timescales are
    /// present. The decoder keeps every packet whose start is below this (packet granularity,
    /// as ffmpeg does), then trims `media_time` samples from the front (first edit; later edits
    /// keep whole packets starting at or after `media_time`).
    end_media_sample: Option<i64>,
}

/// First child box named `name` in `buf`.
fn mp4_child<'a>(buf: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    mp4_boxes(buf)
        .into_iter()
        .find(|(kind, _)| kind == name)
        .map(|(_, body)| body)
}

/// The `tkhd` track_ID of a `trak` body (version 0 or 1).
fn mp4_tkhd_track_id(trak: &[u8]) -> Option<u32> {
    let tkhd = mp4_child(trak, b"tkhd")?;
    let at = match *tkhd.first()? {
        0 => 12,
        1 => 20,
        _ => return None,
    };
    Some(u32::from_be_bytes(tkhd.get(at..at + 4)?.try_into().ok()?))
}

/// Whether the `tkhd` box of a `trak` has the enabled flag set (flags bit 0). ffmpeg's mov
/// demuxer maps that flag to `AV_DISPOSITION_DEFAULT`.
fn mp4_tkhd_enabled(trak: &[u8]) -> bool {
    mp4_child(trak, b"tkhd")
        .and_then(|tkhd| tkhd.get(1..4))
        .is_some_and(|flags| flags[2] & 1 != 0)
}

/// Channel count of the first sample entry in a `trak`'s `stsd` (the audio sample entry's
/// `channelcount` field, which ffmpeg uses for its default track choice).
fn mp4_audio_channels(trak: &[u8]) -> Option<u16> {
    let mdia = mp4_child(trak, b"mdia")?;
    let minf = mp4_child(mdia, b"minf")?;
    let stbl = mp4_child(minf, b"stbl")?;
    let stsd = mp4_child(stbl, b"stsd")?;
    let (_, entry) = mp4_boxes(stsd.get(8..)?).into_iter().next()?;
    Some(u16::from_be_bytes(entry.get(16..18)?.try_into().ok()?))
}

/// Whether a `trak` has at least one sample in its sample size table (`stsz` / `stz2`), the
/// condition behind ffmpeg's `AVSTREAM_EVENT_FLAG_NEW_PACKETS` score bonus.
fn mp4_audio_has_samples(trak: &[u8]) -> bool {
    let Some(mdia) = mp4_child(trak, b"mdia") else {
        return false;
    };
    let Some(minf) = mp4_child(mdia, b"minf") else {
        return false;
    };
    let Some(stbl) = mp4_child(minf, b"stbl") else {
        return false;
    };
    [b"stsz", b"stz2"].into_iter().any(|name| {
        mp4_child(stbl, name)
            .and_then(|st| st.get(8..12))
            .and_then(|b| b.try_into().ok())
            .is_some_and(|b| u32::from_be_bytes(b) > 0)
    })
}

/// The audio (`soun`) track ffmpeg's CLI auto-selects: highest score of
/// `channels + 100_000_000*(has packets) + 5_000_000*(tkhd enabled/default)`; a tie goes to
/// the first track in the file. Returns its `tkhd` track_ID.
fn mp4_default_audio_track_id(data: &[u8]) -> Option<u32> {
    let moov = mp4_child(data, b"moov")?;
    let mut best: Option<(u64, u32)> = None;
    for (kind, trak) in mp4_boxes(moov) {
        if &kind != b"trak" {
            continue;
        }
        let mdia = match mp4_child(trak, b"mdia") {
            Some(m) => m,
            None => continue,
        };
        if mp4_child(mdia, b"hdlr").and_then(|h| h.get(8..12)) != Some(b"soun".as_slice()) {
            continue;
        }
        let id = match mp4_tkhd_track_id(trak) {
            Some(id) => id,
            None => continue,
        };
        let mut score = u64::from(mp4_audio_channels(trak).unwrap_or(0));
        if mp4_audio_has_samples(trak) {
            score += 100_000_000;
        }
        if mp4_tkhd_enabled(trak) {
            score += 5_000_000;
        }
        // ffmpeg starts best_score at 0 and only takes a strictly higher score.
        if score > 0 && best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, id));
        }
    }
    best.map(|(_, id)| id)
}

/// Every `elst` entry of the first audio (`soun`) track (test helper; production selects the
/// track with [`mp4_default_audio_track_id`]).
#[cfg(test)]
fn mp4_edits(data: &[u8]) -> Option<Vec<Mp4Edit>> {
    mp4_edits_for_track(data, None)
}

/// Like [`mp4_edits`], for the `soun` track with `tkhd` track_ID `track_id` (the first audio
/// track when `None`), so the edit list always belongs to the track ffmpeg would decode.
fn mp4_edits_for_track(data: &[u8], track_id: Option<u32>) -> Option<Vec<Mp4Edit>> {
    mp4_edits_inner(data, track_id)
}

fn mp4_edits_inner(data: &[u8], wanted_track_id: Option<u32>) -> Option<Vec<Mp4Edit>> {
    let child = |buf: &[u8], name: &[u8; 4]| -> Option<Vec<u8>> {
        mp4_boxes(buf)
            .into_iter()
            .find(|(k, _)| k == name)
            .map(|(_, b)| b.to_vec())
    };
    let moov = child(data, b"moov")?;
    let movie_timescale = child(&moov, b"mvhd").and_then(|b| mp4_timescale(&b));
    let trak = mp4_boxes(&moov).into_iter().find_map(|(kind, trak)| {
        if &kind != b"trak" {
            return None;
        }
        if wanted_track_id.is_some_and(|id| mp4_tkhd_track_id(trak) != Some(id)) {
            return None;
        }
        let mdia = child(trak, b"mdia")?;
        let hdlr = child(&mdia, b"hdlr")?;
        (hdlr.get(8..12) == Some(b"soun".as_slice())).then_some(trak)
    })?;
    let mdia = child(trak, b"mdia")?;
    let media_timescale = child(&mdia, b"mdhd").and_then(|b| mp4_timescale(&b));
    // ffmpeg's mov_read_elst replaces the track's edit list at each `edts`/`elst` it reads, so a
    // duplicated box pair uses the last one. It also ignores the declared entry count and reads
    // the complete entries that fit in the box body (a trailing partial entry is dropped).
    let last_child = |buf: &[u8], name: &[u8; 4]| -> Option<Vec<u8>> {
        mp4_boxes(buf)
            .into_iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, b)| b.to_vec())
    };
    let edts = last_child(trak, b"edts")?;
    let elst = last_child(&edts, b"elst")?;
    let version = *elst.first()?;
    elst.get(4..8)?;
    let entry_size = if version == 1 { 20usize } else { 12 };
    let count = (elst.len() - 8) / entry_size;
    if count == 0 {
        return None;
    }
    let mut edits = Vec::new();
    let mut found_non_empty = false;
    for i in 0..count {
        let at = 8usize.checked_add(i.checked_mul(entry_size)?)?;
        let (segment_duration, media_time) = if version == 1 {
            (
                u64::from_be_bytes(elst.get(at..at + 8)?.try_into().ok()?),
                i64::from_be_bytes(elst.get(at + 8..at + 16)?.try_into().ok()?),
            )
        } else {
            (
                u64::from(u32::from_be_bytes(elst.get(at..at + 4)?.try_into().ok()?)),
                i64::from(i32::from_be_bytes(
                    elst.get(at + 4..at + 8)?.try_into().ok()?,
                )),
            )
        };
        // ffmpeg skips only leading empty edits (`media_time == -1`); an empty edit after a
        // non-empty one enters mov_build_index as a later edit and appends packets from the
        // start of the track up to its duration. Other negative times stay signed like ffmpeg.
        if media_time == -1 && !found_non_empty {
            continue;
        }
        found_non_empty = true;
        let end_media_sample = match (movie_timescale, media_timescale) {
            (Some(movie), Some(media)) if movie > 0 => {
                let scaled = (u128::from(segment_duration) * u128::from(media)
                    + u128::from(movie) / 2)
                    / u128::from(movie);
                let end = i128::from(media_time) + scaled.min(i64::MAX as u128) as i128;
                Some(end.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
            }
            _ => None,
        };
        edits.push(Mp4Edit {
            media_time,
            end_media_sample,
        });
    }
    Some(edits)
}

/// Timescale of an `mvhd` or `mdhd` body (version 0 or 1).
fn mp4_timescale(body: &[u8]) -> Option<u32> {
    let version = *body.first()?;
    let at = if version == 1 { 20 } else { 12 };
    Some(u32::from_be_bytes(body.get(at..at + 4)?.try_into().ok()?))
}

/// Decode a WebM (Matroska, Opus) file from disk. Opus decodes at 48 kHz, as ffmpeg and pydub do. Two trims
/// that symphonia's Opus decoder and mkv reader leave to the caller are applied here: the selected
/// track's OpusHead pre-skip (samples at 48 kHz from the start) and its Matroska DiscardPadding
/// (nanoseconds from the end).
pub fn read_webm(path: impl AsRef<Path>) -> Result<Audio, AudioError> {
    decode_webm_data(std::fs::read(path)?)
}

/// Decode WebM/Matroska bytes with the two trims symphonia leaves to the caller: the OpusHead
/// pre-skip and the Matroska DiscardPadding of the ffmpeg-selected audio track (the first audio
/// track when none is selected; a DiscardPadding on another track is not applied), with
/// DiscardPadding converted at the decoded sample rate.
fn decode_webm_data(mut data: Vec<u8>) -> Result<Audio, AudioError> {
    // ffmpeg's Matroska demuxer requires the EBML header right after any leading ID3v2 tag;
    // junk there is refused (with an ID3v2 tag it decodes like gk). Symphonia alone would skip
    // the junk as if it were top-level elements.
    let start = skip_id3v2(&data);
    let has_ebml_header = (|| {
        let (id, _, id_len) = ebml_vint(&data[start..], true)?;
        if id != 0x1A45_DFA3 || start + id_len + 1 > data.len() {
            return None;
        }
        let (size, unknown, size_len) = ebml_vint(&data[start + id_len..], false)?;
        let body = start + id_len + size_len;
        if !unknown && (body as u64).checked_add(size)? > data.len() as u64 {
            return None;
        }
        Some(())
    })()
    .is_some();
    if !has_ebml_header {
        return Err(AudioError::Decode(
            "not a readable .webm file: it must start with the EBML header (only a leading ID3v2 tag is skipped)"
                .to_string(),
        ));
    }
    webm_normalize_segment(&mut data)?;
    let selected = webm_default_audio_track(&data);
    let pre_skip = match &selected {
        Some(track) => track.pre_skip.unwrap_or(0),
        None => webm_opus_head_pre_skip(&data).unwrap_or(0),
    } as usize;
    let discard = match &selected {
        Some(track) => track.discard,
        None => ebml_last_discard_padding(&data),
    };
    let preferred_track_id = selected.as_ref().and_then(|t| u32::try_from(t.number).ok());
    // Trimmed-out samples do not count against the source cap. Opus pre-skip and the last
    // block's DiscardPadding trim at most `pre_skip + block_samples` frames per channel; allow
    // that bounded room during decode, then enforce the cap on the trimmed result below.
    let channels_hint = selected
        .as_ref()
        .map(|t| t.channels as usize)
        .or_else(|| {
            webm_opus_head(&data)
                .and_then(|h| h.get(9))
                .map(|&c| c as usize)
        })
        .unwrap_or(2)
        .clamp(1, 255);
    let trim_frames = pre_skip.saturating_add(discard.map_or(0, |(_, block)| block));
    let trim = SymphoniaTrim {
        drop_frames: 0,
        keep_frames: None,
        sample_limit: MAX_SOURCE_SAMPLES.saturating_add(trim_frames.saturating_mul(channels_hint)),
    };
    let mut audio = decode_symphonia_core(
        Box::new(std::io::Cursor::new(data)),
        Some("webm"),
        None,
        preferred_track_id,
        trim,
    )?;
    let channels = audio.channels as usize;
    let total = audio.samples.len() / channels.max(1);
    // ffmpeg applies the last BlockGroup's DiscardPadding to that block's decoded samples:
    // a positive value trims from the block's end only when it fits in the block (a larger
    // value is ignored), and a negative value trims |value| from the block's start, clamped
    // to the block. The conversion uses the decoded rate, rounded to the nearest sample (half
    // away from zero), as ffmpeg's av_rescale_q with AV_ROUND_NEAR_INF does.
    if let Some((tail_ns, block_samples)) = discard {
        let block = block_samples.min(total);
        if block > 0 {
            let samples = usize::try_from(
                (tail_ns.unsigned_abs() as u128 * audio.sample_rate as u128 + 500_000_000)
                    / 1_000_000_000,
            )
            .unwrap_or(usize::MAX);
            if tail_ns > 0 {
                if samples <= block {
                    audio.samples.truncate((total - samples) * channels);
                }
            } else if tail_ns < 0 {
                let skip = samples.min(block);
                let start = (total - block) * channels;
                audio.samples.drain(start..start + skip * channels);
            }
        }
    }
    let total = audio.samples.len() / channels.max(1);
    let keep_from = pre_skip.min(total);
    if keep_from > 0 {
        audio.samples.drain(..keep_from * channels);
    }
    if audio.samples.len() > MAX_SOURCE_SAMPLES {
        return Err(source_sample_limit(audio.samples.len(), channels));
    }
    Ok(audio)
}

/// Encode an EBML element size in exactly `len` bytes (marker bit set; the all-ones value is the
/// unknown-size marker and is not a valid known size, so 1 byte holds at most 126).
fn ebml_size_bytes(mut value: u64, len: usize) -> Option<Vec<u8>> {
    if len == 0 || len > 8 || value >= (1u64 << (7 * len)) - 1 {
        return None;
    }
    value |= 1u64 << (7 * len);
    let mut out = vec![0u8; len];
    for i in (0..len).rev() {
        out[i] = (value & 0xff) as u8;
        value >>= 8;
    }
    Some(out)
}

/// Record one EBML header child seen while scanning between the header body and the Segment:
/// the last `DocType` span and whether its NUL-terminated name is one symphonia accepts, and
/// the last span and value of the six numeric header fields (ffmpeg keeps the last).
fn record_ebml_header_child(
    data: &[u8],
    cid: u64,
    elem: usize,
    pay: usize,
    end: usize,
    last_doctype: &mut Option<(usize, usize, bool)>,
    fields: &mut [Option<(usize, usize, u64)>; 6],
) {
    const DOC_TYPE: u64 = 0x4282;
    const FIELD_IDS: [u64; 6] = [0x4286, 0x42F7, 0x42F2, 0x42F3, 0x4287, 0x4285];
    if cid == DOC_TYPE {
        let name = data[pay..end].split(|&b| b == 0).next().unwrap_or(&[]);
        *last_doctype = Some((elem, end, name == b"webm" || name == b"matroska"));
    } else if let Some(i) = FIELD_IDS.iter().position(|&f| f == cid) {
        let value = data[pay..end]
            .iter()
            .fold(0u64, |v, &b| v.saturating_mul(256).saturating_add(b as u64));
        fields[i] = Some((elem, end, value));
    }
}

/// FFmpeg ignores trailing bytes after the Segment and decodes complete blocks of a cut
/// Segment; symphonia's EBML iterator rejects a Segment whose declared end is past EOF
/// ("missing segment element"), follows SeekHead offsets into a cut tail, and trips on
/// trailing bytes after a known-size Segment. Trim trailing bytes, drop the SeekHead (it is
/// only an index), and rewrite a truncated trailing Cluster to its complete children so
/// symphonia sees a well-formed file and decodes exactly the complete blocks.
fn webm_normalize_segment(data: &mut Vec<u8>) -> Result<(), AudioError> {
    const SEGMENT: u64 = 0x1853_8067;
    const CLUSTER: u64 = 0x1F43_B675;
    const SEEK_HEAD: u64 = 0x114D_9B74;
    const EBML_HEADER: u64 = 0x1A45_DFA3;
    let mut pos = skip_id3v2(data);
    // An EBML header with unknown size (the all-ones VINT) runs until the level-0 Segment, just
    // like an unknown-size Segment runs to EOF; ffmpeg accepts it and decodes the same blocks,
    // while symphonia rejects it. A known size that ends on a clean child boundary before the
    // Segment (0 and 16 before the DocType, 23 and 27 after it in the probes) leaves remaining
    // header children at level 0; ffmpeg logs a missing doctype when it is absent and decodes,
    // while symphonia refuses both that and a header with no DocType at all. Rewrite the header
    // size to the bytes before the Segment in both cases, injecting a "webm" DocType when none is
    // present in the header or the trailing level-0 elements; sizes that cut a child or cover the
    // Segment stay refused.
    const DOCTYPE_WEBM: [u8; 7] = [0x42, 0x82, 0x84, b'w', b'e', b'b', b'm'];
    if let Some((id, _, id_len)) = ebml_vint(&data[pos..], true) {
        if id == EBML_HEADER {
            if let Some((size, unknown, size_len)) = ebml_vint(&data[pos + id_len..], false) {
                let body = pos + id_len + size_len;
                // The last DocType element between the header body and the Segment: ffmpeg
                // logs an unknown DocType and still decodes, while symphonia refuses anything
                // other than exactly "webm" or "matroska" (and a missing one), so it is
                // replaced (or inserted when absent) by a canonical "webm" DocType.
                //
                // The numeric header fields likewise differ: ffmpeg accepts an EBML read
                // version <= 1, max id length <= 4, max size length <= 8 and
                // DocTypeReadVersion <= 3 (PATCHWELCOME above) while symphonia wants
                // EBMLVersion >= 1, read version == 1, max id length >= 4, max size length
                // >= 1, DocTypeVersion >= 2 and >= DocTypeReadVersion, and
                // DocTypeReadVersion in 1..=4. Refuse what ffmpeg refuses; rewrite only the
                // last occurrence (both take the last) to a value both accept.
                let mut last_doctype: Option<(usize, usize, bool)> = None;
                let mut header_fields: [Option<(usize, usize, u64)>; 6] = [None; 6];
                let scan_from = if unknown {
                    Some(body)
                } else {
                    usize::try_from(size)
                        .ok()
                        .and_then(|n| body.checked_add(n))
                        .filter(|&end| end <= data.len())
                        .and_then(|hdr_end| {
                            let mut q = body;
                            let mut clean = true;
                            while q < hdr_end {
                                let Some((cid, _, cid_len)) = ebml_vint(&data[q..hdr_end], true)
                                else {
                                    clean = false;
                                    break;
                                };
                                if cid == SEGMENT {
                                    clean = false;
                                    break;
                                }
                                if q + cid_len + 1 > hdr_end {
                                    clean = false;
                                    break;
                                }
                                let Some((csize, cunknown, csize_len)) =
                                    ebml_vint(&data[q + cid_len..hdr_end], false)
                                else {
                                    clean = false;
                                    break;
                                };
                                let Ok(csize) = usize::try_from(csize) else {
                                    clean = false;
                                    break;
                                };
                                if cunknown {
                                    clean = false;
                                    break;
                                }
                                let Some(cend) = q
                                    .checked_add(cid_len)
                                    .and_then(|v| v.checked_add(csize_len))
                                    .and_then(|v| v.checked_add(csize))
                                else {
                                    clean = false;
                                    break;
                                };
                                if cend > hdr_end {
                                    clean = false;
                                    break;
                                }
                                record_ebml_header_child(
                                    data,
                                    cid,
                                    q,
                                    q + cid_len + csize_len,
                                    cend,
                                    &mut last_doctype,
                                    &mut header_fields,
                                );
                                q = cend;
                            }
                            (clean && q == hdr_end).then_some(hdr_end)
                        })
                };
                if let Some(mut q) = scan_from {
                    let mut found_segment = false;
                    while q + 2 <= data.len() {
                        let Some((cid, _, cid_len)) = ebml_vint(&data[q..], true) else {
                            break;
                        };
                        if cid == SEGMENT {
                            found_segment = true;
                            break;
                        }
                        if q + cid_len + 1 > data.len() {
                            break;
                        }
                        let Some((csize, cunknown, csize_len)) =
                            ebml_vint(&data[q + cid_len..], false)
                        else {
                            break;
                        };
                        let Ok(csize) = usize::try_from(csize) else {
                            break;
                        };
                        if cunknown {
                            break;
                        }
                        let cbody = q + cid_len + csize_len;
                        let Some(cend) = cbody.checked_add(csize) else {
                            break;
                        };
                        if cend > data.len() {
                            break;
                        }
                        record_ebml_header_child(
                            data,
                            cid,
                            q,
                            cbody,
                            cend,
                            &mut last_doctype,
                            &mut header_fields,
                        );
                        q = cend;
                    }
                    if found_segment {
                        const EBML_VERSION: u64 = 0x4286;
                        const EBML_READ_VERSION: u64 = 0x42F7;
                        const EBML_MAX_ID_LENGTH: u64 = 0x42F2;
                        const EBML_MAX_SIZE_LENGTH: u64 = 0x42F3;
                        const DOC_TYPE_VERSION: u64 = 0x4287;
                        const DOC_TYPE_READ_VERSION: u64 = 0x4285;
                        let field = |i: usize| header_fields[i].map(|(_, _, v)| v);
                        let refuse = |what: &str, v: u64| {
                            Err(AudioError::Decode(format!(
                                "not a readable .webm file: EBML {what} {v} is not supported"
                            )))
                        };
                        if let Some(v) = field(1) {
                            if v > 1 {
                                return refuse("read version", v);
                            }
                        }
                        if let Some(v) = field(2) {
                            if v > 4 {
                                return refuse("maximum ID length", v);
                            }
                        }
                        if let Some(v) = field(3) {
                            if v > 8 {
                                return refuse("maximum size length", v);
                            }
                        }
                        if let Some(v) = field(5) {
                            if v > 3 {
                                return refuse("document type read version", v);
                            }
                        }
                        let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
                        let mut rewrite = |i: usize, fid: u64, new: u64| {
                            let Some((start, end, v)) = header_fields[i] else {
                                return;
                            };
                            if v != new {
                                edits.push((
                                    start,
                                    end,
                                    vec![(fid >> 8) as u8, fid as u8, 0x81, new as u8],
                                ));
                            }
                        };
                        if field(0) == Some(0) {
                            rewrite(0, EBML_VERSION, 1);
                        }
                        if field(1) == Some(0) {
                            rewrite(1, EBML_READ_VERSION, 1);
                        }
                        if matches!(field(2), Some(v) if v < 4) {
                            rewrite(2, EBML_MAX_ID_LENGTH, 4);
                        }
                        if field(3) == Some(0) {
                            rewrite(3, EBML_MAX_SIZE_LENGTH, 8);
                        }
                        if field(5) == Some(0) {
                            rewrite(5, DOC_TYPE_READ_VERSION, 1);
                        }
                        let dtread = match field(5) {
                            Some(0) | None => 1,
                            Some(v) => v,
                        };
                        let dtver_min = dtread.max(2);
                        match header_fields[4] {
                            Some((_, _, v)) if v >= dtver_min => {}
                            Some(_) => rewrite(4, DOC_TYPE_VERSION, dtver_min),
                            None => edits.push((
                                q,
                                q,
                                vec![
                                    (DOC_TYPE_VERSION >> 8) as u8,
                                    DOC_TYPE_VERSION as u8,
                                    0x81,
                                    dtver_min as u8,
                                ],
                            )),
                        }
                        match last_doctype {
                            Some((start, end, ok)) => {
                                if !ok {
                                    edits.push((start, end, DOCTYPE_WEBM.to_vec()));
                                }
                            }
                            None => edits.push((q, q, DOCTYPE_WEBM.to_vec())),
                        }
                        edits.sort_by_key(|edit| std::cmp::Reverse(edit.0));
                        let mut content_end = q as isize;
                        for (start, end, repl) in edits {
                            content_end += repl.len() as isize - (end - start) as isize;
                            data.splice(start..end, repl);
                        }
                        let content = (content_end - body as isize) as u64;
                        if let Some((len, enc)) = (size_len..=8)
                            .find_map(|len| ebml_size_bytes(content, len).map(|enc| (len, enc)))
                        {
                            if len == size_len {
                                data[pos + id_len..body].copy_from_slice(&enc);
                            } else {
                                data.splice(pos + id_len..body, enc);
                            }
                        }
                    }
                }
            }
        }
    }
    let (seg_pos, seg_id_len, seg_size_len, seg_data_pos, seg_size, seg_unknown) = loop {
        if pos + 2 > data.len() {
            return Ok(());
        }
        let Some((id, _, id_len)) = ebml_vint(&data[pos..], true) else {
            return Ok(());
        };
        if pos + id_len + 1 > data.len() {
            return Ok(());
        }
        let Some((size, unknown, size_len)) = ebml_vint(&data[pos + id_len..], false) else {
            return Ok(());
        };
        let body = pos + id_len + size_len;
        if id == SEGMENT {
            if unknown {
                // An EBML "unknown size" Segment runs to EOF (streaming/live WebM). ffmpeg
                // decodes it; symphonia cannot, so treat the rest of the file as the Segment
                // and rewrite the size below.
                break (
                    pos,
                    id_len,
                    size_len,
                    body,
                    (data.len() - body) as u64,
                    true,
                );
            }
            break (pos, id_len, size_len, body, size, false);
        }
        if unknown || (body as u64).saturating_add(size) > data.len() as u64 {
            return Ok(());
        }
        pos = body + size as usize;
    };
    let seg_end = seg_data_pos as u64 + seg_size;

    // ffmpeg defaults a Cluster without a Timestamp (0xE7) to 0; symphonia leaves it
    // unset and emits no audio, so insert an explicit 0 Timestamp before the children.
    const TIMESTAMP: u64 = 0xE7;
    const TIMESTAMP_ZERO: [u8; 3] = [0xE7, 0x81, 0x00];
    fn has_timestamp(data: &[u8], start: usize, end: usize) -> bool {
        let mut q = start;
        while q + 2 <= end {
            let Some((cid, _, cid_len)) = ebml_vint(&data[q..end], true) else {
                return false;
            };
            if cid == TIMESTAMP {
                return true;
            }
            if q + cid_len + 1 > end {
                return false;
            }
            let Some((csize, cunknown, csize_len)) = ebml_vint(&data[q + cid_len..end], false)
            else {
                return false;
            };
            let cbody = q + cid_len + csize_len;
            if cbody > end || cunknown {
                return false;
            }
            let cend = cbody as u64 + csize;
            if cend > end as u64 {
                return false;
            }
            q = cend as usize;
        }
        false
    }
    fn cluster_without_timestamp(data: &[u8], mut p: usize, end: usize) -> bool {
        while p + 2 <= end {
            let Some((id, _, id_len)) = ebml_vint(&data[p..end], true) else {
                return false;
            };
            if p + id_len + 1 > end {
                return false;
            }
            let Some((size, unknown, size_len)) = ebml_vint(&data[p + id_len..end], false) else {
                return false;
            };
            let body = p + id_len + size_len;
            if body > end || unknown {
                return false;
            }
            let elem_end = body as u64 + size;
            if elem_end > end as u64 {
                return false;
            }
            let elem_end = elem_end as usize;
            if id == CLUSTER && !has_timestamp(data, body, elem_end) {
                return true;
            }
            p = elem_end;
        }
        false
    }
    if !seg_unknown {
        if seg_end < data.len() as u64 {
            data.truncate(seg_end as usize);
        }
        if seg_end <= data.len() as u64
            && !cluster_without_timestamp(data, seg_data_pos, data.len())
        {
            return Ok(());
        }
    }
    fn append_cluster(
        data: &[u8],
        elem: usize,
        id_len: usize,
        size_len: usize,
        body: usize,
        out: &mut Vec<u8>,
    ) {
        let mut payload = Vec::new();
        let mut seen_ts = false;
        let mut q = body;
        while q + 2 <= data.len() {
            let Some((cid, _, cid_len)) = ebml_vint(&data[q..], true) else {
                break;
            };
            if cid == TIMESTAMP {
                seen_ts = true;
            }
            if q + cid_len + 1 > data.len() {
                break;
            }
            let Some((csize, cunknown, csize_len)) = ebml_vint(&data[q + cid_len..], false) else {
                break;
            };
            let cbody = q + cid_len + csize_len;
            if cbody > data.len() || cunknown {
                break;
            }
            let cend = cbody as u64 + csize;
            if cend > data.len() as u64 {
                break;
            }
            let cend = cend as usize;
            payload.extend_from_slice(&data[q..cend]);
            q = cend;
        }
        if payload.is_empty() {
            return;
        }
        if !seen_ts {
            payload.splice(0..0, TIMESTAMP_ZERO);
        }
        // Adding the 3-byte Timestamp can outgrow a narrow Cluster size VINT (e.g. 1 byte
        // holds at most 126, so 124..126 needs a 2-byte size after insertion).
        let Some(encoded) = ebml_size_bytes(payload.len() as u64, size_len)
            .or_else(|| ebml_size_bytes(payload.len() as u64, size_len + 1))
        else {
            return;
        };
        out.extend_from_slice(&data[elem..elem + id_len]);
        out.extend_from_slice(&encoded);
        out.extend_from_slice(&payload);
    }

    let mut out = Vec::with_capacity(data.len() - seg_data_pos);
    let mut p = seg_data_pos;
    while p + 2 <= data.len() {
        let Some((id, _, id_len)) = ebml_vint(&data[p..], true) else {
            break;
        };
        if p + id_len + 1 > data.len() {
            break;
        }
        let Some((size, unknown, size_len)) = ebml_vint(&data[p + id_len..], false) else {
            break;
        };
        let body = p + id_len + size_len;
        if body > data.len() {
            break;
        }
        if unknown {
            if id == CLUSTER {
                append_cluster(data, p, id_len, size_len, body, &mut out);
            }
            break;
        }
        let end = body as u64 + size;
        if end <= data.len() as u64 {
            let end = end as usize;
            if id != SEEK_HEAD {
                let stamped = if id == CLUSTER && !has_timestamp(data, body, end) {
                    let grown = size + TIMESTAMP_ZERO.len() as u64;
                    ebml_size_bytes(grown, size_len)
                        .or_else(|| ebml_size_bytes(grown, size_len + 1))
                } else {
                    None
                };
                if let Some(enc) = stamped {
                    out.extend_from_slice(&data[p..p + id_len]);
                    out.extend_from_slice(&enc);
                    out.extend_from_slice(&TIMESTAMP_ZERO);
                    out.extend_from_slice(&data[body..end]);
                } else {
                    out.extend_from_slice(&data[p..end]);
                }
            }
            p = end;
            continue;
        }
        if id == CLUSTER {
            append_cluster(data, p, id_len, size_len, body, &mut out);
        }
        break;
    }
    let Some(encoded_size) = ebml_size_bytes(out.len() as u64, seg_size_len) else {
        return Ok(());
    };
    let mut rewritten = Vec::with_capacity(seg_pos + seg_id_len + seg_size_len + out.len());
    rewritten.extend_from_slice(&data[..seg_pos + seg_id_len]);
    rewritten.extend_from_slice(&encoded_size);
    rewritten.extend_from_slice(&out);
    *data = rewritten;
    Ok(())
}

/// Bytes in leading ID3v2 tag(s) before a stream (Ogg, WebM, AIFF). Some taggers prepend one and
/// symphonia's probe skips to the container marker; ffmpeg 6.1.1 skips a tagged Ogg or WebM
/// too. The page and EBML walkers must start at the same place.
fn skip_id3v2(data: &[u8]) -> usize {
    let mut pos = 0usize;
    loop {
        if data.len() < pos + 10 || &data[pos..pos + 3] != b"ID3" {
            return pos;
        }
        let flags = data[pos + 5];
        let s = &data[pos + 6..pos + 10];
        if s.iter().any(|&b| b & 0x80 != 0) {
            return pos;
        }
        let size = ((s[0] as usize) << 21)
            | ((s[1] as usize) << 14)
            | ((s[2] as usize) << 7)
            | s[3] as usize;
        let mut end = pos + 10 + size;
        if flags & 0x10 != 0 && data[pos + 3] == 4 {
            end += 10; // ID3v2.4 footer (v2.3 has no footer flag, as ffmpeg reads it)
        }
        if end > data.len() {
            // ffmpeg skips the declared tag size without checking the file length, so a tag
            // running past EOF consumes the rest of the file and leaves no audio.
            return data.len();
        }
        if end <= pos {
            return pos;
        }
        pos = end;
    }
}

/// The first Ogg page's serial and body after any leading ID3v2 tag, when the page is complete.
fn ogg_first_page_body(data: &[u8]) -> Option<(u32, &[u8])> {
    let pos = skip_id3v2(data);
    if data.len() < pos + 27 || &data[pos..pos + 4] != b"OggS" {
        return None;
    }
    let serial = u32::from_le_bytes(data[pos + 14..pos + 18].try_into().ok()?);
    let segments = data[pos + 26] as usize;
    let table_end = pos + 27 + segments;
    if table_end > data.len() {
        return None;
    }
    let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
    if table_end + body > data.len() {
        return None;
    }
    Some((serial, &data[table_end..table_end + body]))
}

/// The Ogg Opus identification packet, only when the stream's first page starts with "OpusHead".
/// A Vorbis comment or tag may contain the string "OpusHead" without being an Opus stream.
fn ogg_opus_head(data: &[u8]) -> Option<&[u8]> {
    let (_, body) = ogg_first_page_body(data)?;
    body.starts_with(b"OpusHead").then_some(body)
}

/// The last non-negative granule position of the first logical stream in an Ogg link (RFC 3533):
/// total PCM frames at the stream's rate, which for Ogg Opus includes the OpusHead pre-skip.
/// Pages of other serials (multiplexed streams) do not contribute.
fn ogg_last_granule(data: &[u8]) -> Option<u64> {
    let (serial, _) = ogg_first_page_body(data)?;
    let serial = serial.to_le_bytes();
    let mut pos = skip_id3v2(data);
    let mut last = None;
    while pos + 27 <= data.len() && &data[pos..pos + 4] == b"OggS" {
        let granule = i64::from_le_bytes(data[pos + 6..pos + 14].try_into().ok()?);
        let segments = data[pos + 26] as usize;
        let table_end = pos + 27 + segments;
        if table_end > data.len() {
            break;
        }
        let body: usize = data[pos + 27..table_end].iter().map(|&b| b as usize).sum();
        let flags = data[pos + 5];
        if &data[pos + 14..pos + 18] == serial.as_slice() {
            if granule >= 0 {
                last = Some(granule as u64);
            }
            // ffmpeg's Ogg demuxer ends the stream at the EOS page: a trailing page for the
            // same serial (e.g. an empty page with granule 0) does not reset the final count.
            if flags & 0x04 != 0 {
                break;
            }
        }
        let next = table_end + body;
        if next <= pos || next > data.len() {
            break;
        }
        pos = next;
    }
    last
}

/// symphonia's Ogg reader returns every Opus packet's full 20 ms frame: it neither drops the
/// OpusHead pre-skip nor trims the final page to its granule position. Apply both here to the
/// selected logical stream's pages (`ogg_select_audio_stream` filters them in `decode_ogg_link`)
/// so an `.ogg` Opus source has the same frame count as ffmpeg/pydub (the Python reference), as
/// `read_webm` already does for WebM Opus. ffmpeg's Ogg demuxer clamps the pre-skip to
/// 24000 samples (0.5 s at 48 kHz; Ogg only, not WebM/Matroska): a 65535 pre-skip on
/// `opus_trim.ogg` leaves 312 samples, not an empty stream.
#[cfg(test)]
fn trim_ogg_opus(data: &[u8], audio: &mut Audio) {
    const FFMPEG_OGG_OPUS_MAX_PRE_SKIP: usize = 24000;
    let Some(head) = ogg_opus_head(data) else {
        return;
    };
    let Some(granule) = ogg_last_granule(data) else {
        return;
    };
    let channels = audio.channels as usize;
    if channels == 0 {
        return;
    }
    let pre_skip = head
        .get(10..12)
        .map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
        .unwrap_or(0)
        .min(FFMPEG_OGG_OPUS_MAX_PRE_SKIP);
    let total = audio.samples.len() / channels;
    let keep_from = pre_skip.min(total);
    let end = usize::try_from(granule).unwrap_or(usize::MAX);
    let keep_to = end.min(total).max(keep_from);
    if keep_from > 0 || keep_to < total {
        audio.samples = audio.samples[keep_from * channels..keep_to * channels].to_vec();
    }
}

/// The OpusHead CodecPrivate of the first audio track in a WebM/Matroska file, when that track
/// is Opus. Metadata (Tags) can contain the bytes "OpusHead" anywhere; every CodecPrivate in
/// the Tracks element does not belong to the tag, so the EBML structure must be walked.
fn webm_opus_head(data: &[u8]) -> Option<&[u8]> {
    let data = &data[skip_id3v2(data)..];
    const SEGMENT: u64 = 0x1853_8067;
    const TRACKS: u64 = 0x1654_AE6B;
    const TRACK_ENTRY: u64 = 0xAE;
    const TRACK_TYPE: u64 = 0x83;
    const CODEC_ID: u64 = 0x86;
    const CODEC_PRIVATE: u64 = 0x63A2;
    const TRACK_TYPE_AUDIO: u64 = 2;

    fn children(buf: &[u8]) -> Vec<(u64, &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos < buf.len() {
            let Some((id, _, idl)) = ebml_vint(&buf[pos..], true) else {
                break;
            };
            let Some((size, unknown, szl)) = ebml_vint(&buf[pos + idl..], false) else {
                break;
            };
            let Some(body_start) = pos.checked_add(idl + szl) else {
                break;
            };
            if body_start > buf.len() {
                break;
            }
            let body_end = if unknown {
                buf.len()
            } else {
                (body_start as u64)
                    .saturating_add(size)
                    .min(buf.len() as u64) as usize
            };
            out.push((id, &buf[body_start..body_end]));
            if body_end <= pos {
                break;
            }
            pos = body_end;
        }
        out
    }

    for (id, body) in children(data) {
        if id != SEGMENT {
            continue;
        }
        for (id, body) in children(body) {
            if id != TRACKS {
                continue;
            }
            for (id, entry) in children(body) {
                if id != TRACK_ENTRY {
                    continue;
                }
                let mut track_type = None;
                let mut codec_id = None;
                let mut codec_private = None;
                for (cid, cbody) in children(entry) {
                    match cid {
                        TRACK_TYPE => {
                            let mut v = 0u64;
                            for &b in cbody {
                                v = (v << 8) | b as u64;
                            }
                            track_type = Some(v);
                        }
                        CODEC_ID => codec_id = Some(cbody),
                        CODEC_PRIVATE => codec_private = Some(cbody),
                        _ => {}
                    }
                }
                if track_type != Some(TRACK_TYPE_AUDIO) {
                    continue;
                }
                // The decoder picks the first audio track; only its codec decides the trim.
                return if codec_id == Some(b"A_OPUS".as_slice()) {
                    codec_private.filter(|p| p.starts_with(b"OpusHead"))
                } else {
                    None
                };
            }
        }
    }
    None
}

/// pre_skip (u16 LE at byte 10) of the first audio track's OpusHead, when that track is Opus.
fn webm_opus_head_pre_skip(data: &[u8]) -> Option<u16> {
    let head = webm_opus_head(data)?;
    let b = head.get(10..12)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

struct WebmAudioTrack {
    number: u64,
    channels: u16,
    pre_skip: Option<u16>,
    discard: Option<(i64, usize)>,
}

/// The audio track ffmpeg's CLI auto-selects in a WebM/Matroska file: highest score of
/// `channels + 100_000_000*(has packets) + 5_000_000*(FlagDefault)` (FlagDefault defaults to
/// 1 when the element is absent, as ffmpeg's matroska demuxer reads it); ties go to the first
/// track. Returns the selected TrackNumber, its Opus pre-skip, and its last DiscardPadding.
fn webm_default_audio_track(data: &[u8]) -> Option<WebmAudioTrack> {
    let data = &data[skip_id3v2(data)..];
    const SEGMENT: u64 = 0x1853_8067;
    const TRACKS: u64 = 0x1654_AE6B;
    const TRACK_ENTRY: u64 = 0xAE;
    const TRACK_NUMBER: u64 = 0xD7;
    const TRACK_TYPE: u64 = 0x83;
    const FLAG_DEFAULT: u64 = 0x88;
    const CODEC_ID: u64 = 0x86;
    const CODEC_PRIVATE: u64 = 0x63A2;
    const AUDIO: u64 = 0xE1;
    const CHANNELS: u64 = 0x9F;
    const TRACK_TYPE_AUDIO: u64 = 2;
    const CLUSTER: u64 = 0x1F43_B675;
    const SIMPLE_BLOCK: u64 = 0xA3;
    const BLOCK_GROUP: u64 = 0xA0;
    const BLOCK: u64 = 0xA1;
    const DISCARD_PADDING: u64 = 0x75A2;

    fn children(buf: &[u8]) -> Vec<(u64, &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos < buf.len() {
            let Some((id, _, idl)) = ebml_vint(&buf[pos..], true) else {
                break;
            };
            let Some((size, unknown, szl)) = ebml_vint(&buf[pos + idl..], false) else {
                break;
            };
            let Some(body_start) = pos.checked_add(idl + szl) else {
                break;
            };
            if body_start > buf.len() {
                break;
            }
            let body_end = if unknown {
                buf.len()
            } else {
                (body_start as u64)
                    .saturating_add(size)
                    .min(buf.len() as u64) as usize
            };
            out.push((id, &buf[body_start..body_end]));
            if body_end <= pos {
                break;
            }
            pos = body_end;
        }
        out
    }
    fn uint(body: &[u8]) -> u64 {
        body.iter().fold(0u64, |v, &b| (v << 8) | u64::from(b))
    }
    fn sint(body: &[u8]) -> i64 {
        let mut v: i64 = if body.first().is_some_and(|b| b & 0x80 != 0) {
            -1
        } else {
            0
        };
        for &b in body {
            v = (v << 8) | i64::from(b);
        }
        v
    }
    fn block_track_and_samples(body: &[u8]) -> Option<(u64, usize)> {
        let (track, _, track_len) = ebml_vint(body, false)?;
        let packet = body.get(track_len + 3..)?;
        Some((track, opus_packet_samples(packet)))
    }

    struct Track {
        number: u64,
        channels: u16,
        default: bool,
        pre_skip: Option<u16>,
        has_packets: bool,
        discard: Option<(i64, usize)>,
    }
    let segment = children(data).into_iter().find(|(id, _)| *id == SEGMENT)?.1;
    let mut tracks: Vec<Track> = Vec::new();
    for (id, body) in children(segment) {
        if id != TRACKS {
            continue;
        }
        for (eid, entry) in children(body) {
            if eid != TRACK_ENTRY {
                continue;
            }
            let mut number = None;
            let mut track_type = None;
            let mut flag_default = true;
            let mut codec_id = None;
            let mut codec_private = None;
            let mut channels = 1u16;
            for (cid, cbody) in children(entry) {
                match cid {
                    TRACK_NUMBER => number = Some(uint(cbody)),
                    TRACK_TYPE => track_type = Some(uint(cbody)),
                    FLAG_DEFAULT => flag_default = uint(cbody) != 0,
                    CODEC_ID => codec_id = Some(cbody),
                    CODEC_PRIVATE => codec_private = Some(cbody),
                    AUDIO => {
                        if let Some((_, ch)) =
                            children(cbody).into_iter().find(|(id, _)| *id == CHANNELS)
                        {
                            channels = uint(ch) as u16;
                        }
                    }
                    _ => {}
                }
            }
            if track_type != Some(TRACK_TYPE_AUDIO) {
                continue;
            }
            let Some(number) = number else {
                continue;
            };
            let pre_skip = (codec_id == Some(b"A_OPUS".as_slice()))
                .then(|| codec_private.filter(|p| p.starts_with(b"OpusHead")))
                .flatten()
                .and_then(|head| head.get(10..12))
                .map(|b| u16::from_le_bytes([b[0], b[1]]));
            tracks.push(Track {
                number,
                channels,
                default: flag_default,
                pre_skip,
                has_packets: false,
                discard: None,
            });
        }
    }
    for (id, body) in children(segment) {
        if id != CLUSTER {
            continue;
        }
        for (cid, cbody) in children(body) {
            match cid {
                SIMPLE_BLOCK => {
                    if let Some((track, _)) = block_track_and_samples(cbody) {
                        if let Some(t) = tracks.iter_mut().find(|t| t.number == track) {
                            t.has_packets = true;
                        }
                    }
                }
                BLOCK_GROUP => {
                    let kids = children(cbody);
                    let Some((_, block)) = kids.iter().find(|(id, _)| *id == BLOCK) else {
                        continue;
                    };
                    let Some((track, samples)) = block_track_and_samples(block) else {
                        continue;
                    };
                    let Some(t) = tracks.iter_mut().find(|t| t.number == track) else {
                        continue;
                    };
                    t.has_packets = true;
                    if let Some((_, pad)) = kids.iter().find(|(id, _)| *id == DISCARD_PADDING) {
                        t.discard = Some((sint(pad), samples));
                    }
                }
                _ => {}
            }
        }
    }
    let mut best: Option<(u64, usize)> = None;
    for (i, track) in tracks.iter().enumerate() {
        let mut score = u64::from(track.channels);
        if track.has_packets {
            score += 100_000_000;
        }
        if track.default {
            score += 5_000_000;
        }
        if score > 0 && best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, i));
        }
    }
    let (_, index) = best?;
    let track = &tracks[index];
    Some(WebmAudioTrack {
        number: track.number,
        channels: track.channels,
        pre_skip: track.pre_skip,
        discard: track.discard,
    })
}

/// Read one EBML variable-length integer. Returns (value, is_unknown_size, length). The ID form keeps its
/// marker bit; the size form strips it, and all-ones marks an unknown size.
fn ebml_vint(buf: &[u8], keep_marker: bool) -> Option<(u64, bool, usize)> {
    let first = *buf.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || buf.len() < len {
        return None;
    }
    let mut value = if keep_marker {
        first as u64
    } else {
        (first as u64) & ((1u64 << (8 - len)) - 1)
    };
    for &b in &buf[1..len] {
        value = (value << 8) | b as u64;
    }
    let all_ones = !keep_marker && value == (1u64 << (7 * len)) - 1;
    Some((value, all_ones, len))
}

/// Decoded samples at 48 kHz of one Opus packet (from its TOC byte): frame duration times the
/// frame count, the block duration ffmpeg compares DiscardPadding against.
fn opus_packet_samples(packet: &[u8]) -> usize {
    let Some(&toc) = packet.first() else {
        return 0;
    };
    let config = toc >> 3;
    let frame = match config {
        0..=11 => [480usize, 960, 1920, 2880][(config % 4) as usize],
        12..=15 => [480usize, 960][(config % 2) as usize],
        _ => [120usize, 240, 480, 960][(config % 4) as usize],
    };
    let count = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |b| (b & 0x3f) as usize),
    };
    frame.saturating_mul(count)
}

/// The DiscardPadding (0x75A2, signed nanoseconds) of the last BlockGroup in the file and the
/// decoded sample count of its Block (Opus TOC at 48 kHz), walking Segment, Cluster and
/// BlockGroup masters. Unknown-size masters extend to the end of their parent.
fn ebml_last_discard_padding(data: &[u8]) -> Option<(i64, usize)> {
    let data = &data[skip_id3v2(data)..];
    const SEGMENT: u64 = 0x1853_8067;
    const CLUSTER: u64 = 0x1F43_B675;
    const BLOCK_GROUP: u64 = 0xA0;
    const BLOCK: u64 = 0xA1;
    const DISCARD_PADDING: u64 = 0x75A2;
    let mut found = None;
    fn children(buf: &[u8]) -> Vec<(u64, &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos < buf.len() {
            let Some((id, _, idl)) = ebml_vint(&buf[pos..], true) else {
                break;
            };
            let Some((size, unknown, szl)) = ebml_vint(&buf[pos + idl..], false) else {
                break;
            };
            let body_start = pos + idl + szl;
            if body_start > buf.len() {
                break;
            }
            let body_end = if unknown {
                buf.len()
            } else {
                (body_start as u64 + size).min(buf.len() as u64) as usize
            };
            out.push((id, &buf[body_start..body_end]));
            pos = body_end;
        }
        out
    }
    fn signed(body: &[u8]) -> i64 {
        let mut v: i64 = if body.first().is_some_and(|b| b & 0x80 != 0) {
            -1
        } else {
            0
        };
        for &b in body {
            v = (v << 8) | b as i64;
        }
        v
    }
    fn block_samples(body: &[u8]) -> usize {
        // Block: track-number vint, 2-byte timecode, 1-byte flags, then the Opus packet.
        let Some((_, _, track_len)) = ebml_vint(body, false) else {
            return 0;
        };
        let packet = body.get(track_len + 3..).unwrap_or(&[]);
        opus_packet_samples(packet)
    }
    fn walk(buf: &[u8], found: &mut Option<(i64, usize)>) {
        for (id, body) in children(buf) {
            match id {
                SEGMENT | CLUSTER => walk(body, found),
                BLOCK_GROUP => {
                    let kids = children(body);
                    if let Some((_, pad)) = kids.iter().find(|(id, _)| *id == DISCARD_PADDING) {
                        let samples = kids
                            .iter()
                            .find(|(id, _)| *id == BLOCK)
                            .map_or(0, |(_, block)| block_samples(block));
                        *found = Some((signed(pad), samples));
                    }
                }
                _ => {}
            }
        }
    }
    walk(data, &mut found);
    found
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

/// Full-bandwidth mp3 bitrate, the Python default (`automixer/utils.py` `MP3_BITRATE_DEFAULT`, "320k").
#[cfg(feature = "mp3-encode")]
pub const MP3_BITRATE_KBPS: u16 = 320;

/// Downmix interleaved multichannel audio to stereo for mp3, as ffmpeg's swresample does for the
/// Python program's pydub export. Coefficients are ffmpeg's: centre at 1/sqrt 2, back centre at
/// 1/2, surround at 1/sqrt 2 into its own side, LFE dropped. The whole matrix is then scaled by
/// the reciprocal of its largest output row sum (ffmpeg's normalisation), so the result never
/// clips. Measured with `ffmpeg -ac 2` (per-input gains, 1 kHz tone on one channel at a time):
/// 3ch FL FR LFE (FC is not a 3ch role: it reads as LFE, dropped), gains 1.0;
/// 4ch FL FR FC BC (not quad), gains FL 0.4531, FC 0.3203 to both, BC 0.2265 to both;
/// 5ch FL FR FC BL BR, gains FL 0.4142, FC 0.2929 to both, BL 0.2929 to L, BR 0.2929 to R;
/// 6ch FL FR FC LFE BL BR, the same as 5ch with LFE 0. Channels past those roles are dropped.
#[cfg(feature = "mp3-encode")]
fn mp3_stereo_downmix(samples: &[f32], channels: usize) -> Vec<f32> {
    const K: f32 = std::f32::consts::FRAC_1_SQRT_2;
    // (left, right) coefficient per input channel index, by layout, before normalisation.
    let coeffs: &[(f32, f32)] = match channels {
        3 => &[(1.0, 0.0), (0.0, 1.0), (0.0, 0.0)],
        4 => &[(1.0, 0.0), (0.0, 1.0), (K, K), (0.5, 0.5)],
        5 => &[(1.0, 0.0), (0.0, 1.0), (K, K), (K, 0.0), (0.0, K)],
        6 => &[
            (1.0, 0.0),
            (0.0, 1.0),
            (K, K),
            (0.0, 0.0),
            (K, 0.0),
            (0.0, K),
        ],
        _ => &[(1.0, 0.0), (0.0, 1.0)],
    };
    let sum_l: f32 = coeffs.iter().map(|c| c.0).sum();
    let sum_r: f32 = coeffs.iter().map(|c| c.1).sum();
    let scale = 1.0 / sum_l.max(sum_r);
    let mut out = Vec::with_capacity(samples.len() / channels * 2);
    for frame in samples.chunks_exact(channels) {
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for (&s, &(gl, gr)) in frame.iter().zip(coeffs) {
            l += s * gl;
            r += s * gr;
        }
        out.push(l * scale);
        out.push(r * scale);
    }
    out
}

/// Encode audio as an mp3 (LAME, CBR at `MP3_BITRATE_KBPS`), same 16-bit quantisation as
/// `encode_wav_i16`. Interleaved input; more than two channels are downmixed to stereo first
/// (`mp3_stereo_downmix`), since libmp3lame only encodes mono and stereo.
/// Frames per LAME call in `encode_mp3` (about 10 s at 44.1 kHz).
#[cfg(feature = "mp3-encode")]
const MP3_ENCODE_CHUNK_FRAMES: usize = 441_000;

/// LAME 4.0's built-in resampler leaves an untrimmed startup transient when the input rate is
/// below this: measured 15 Hz 1 s -> 1.067 s, 14 Hz 1 s -> 1.143 s, 12 Hz 1 s -> 1.333 s,
/// 3 Hz 2 s -> 5.4 s. Those sub-audible rates are linearly resampled to 8 kHz here instead;
/// from 16 Hz up LAME's resampler keeps the right length (100 Hz and 4 kHz checked).
#[cfg(feature = "mp3-encode")]
const MP3_MIN_LAME_IN_RATE: u32 = 16;

/// Ceiling on MP3 output frames after resampling (about 3.1 h at 48 kHz, 18 h at 8 kHz).
#[cfg(feature = "mp3-encode")]
const MP3_MAX_OUTPUT_FRAMES: usize = 1 << 29;

/// Output sample rate MP3 encoding uses for `input`: the nearest MP3 rate, with a tie going to the
/// higher rate, as ffmpeg's libmp3lame export picks (the Python tool's MP3). The nine MP3 rates
/// run 8-48 kHz, so an input below 8 kHz is resampled up to 8 kHz and one above 48 kHz down to
/// 48 kHz, and an odd rate such as 12.345 kHz becomes 12 kHz (not 16 kHz).
#[cfg(feature = "mp3-encode")]
fn mp3_output_rate(input: u32) -> u32 {
    const MP3_RATES: [u32; 9] = [8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000];
    MP3_RATES
        .iter()
        .copied()
        .min_by_key(|&rate| (input.abs_diff(rate), std::cmp::Reverse(rate)))
        .unwrap_or(48000)
}

/// Frames a linear resample at `out_rate` produces for `frames` input frames at `in_rate`
/// (rounded up). Used for the sub-audible resample and the frame-count checks below.
#[cfg(feature = "mp3-encode")]
fn resampled_frames(frames: usize, in_rate: u32, out_rate: u32) -> Option<usize> {
    if in_rate == 0 {
        return None;
    }
    let out = (frames as u128 * out_rate as u128).div_ceil(in_rate as u128);
    usize::try_from(out).ok()
}

#[cfg(feature = "mp3-encode")]
pub fn encode_mp3(audio: &Audio) -> Result<Vec<u8>, AudioError> {
    use mp3lame_encoder::{Bitrate, Builder, FlushGap, InterleavedPcm, MonoPcm, Quality};
    let bad = |what: &str| AudioError::Unsupported(format!("mp3 encode: {what}"));
    let bitrate = match MP3_BITRATE_KBPS {
        320 => Bitrate::Kbps320,
        _ => return Err(bad("unsupported bitrate")),
    };
    if audio.channels == 0 {
        return Err(bad("0 channels"));
    }
    if audio.sample_rate == 0 {
        return Err(bad("0 Hz"));
    }
    let downmixed;
    let audio = if audio.channels > 2 {
        downmixed = Audio {
            samples: mp3_stereo_downmix(&audio.samples, audio.channels as usize),
            channels: 2,
            sample_rate: audio.sample_rate,
        };
        &downmixed
    } else {
        audio
    };
    // Below 16 Hz the audio is linearly resampled to 8 kHz first (LAME's own resampler leaves a
    // startup transient there). That resample and the i16 quantization happen per LAME chunk:
    // a tiny 1 Hz source expands 8000-fold, and materialising the whole expanded stream (f32
    // then i16) took 1.2 GiB for a 49 KB source, approaching an allocation abort at the frame
    // ceiling.
    let sub_audible = audio.sample_rate < MP3_MIN_LAME_IN_RATE;
    let in_rate = if sub_audible { 8000 } else { audio.sample_rate };
    let out_rate = mp3_output_rate(in_rate);
    let ch = audio.channels as usize;
    let src_frames = audio.samples.len() / ch;
    let frames = if sub_audible {
        resampled_frames(src_frames, audio.sample_rate, in_rate)
            .ok_or_else(|| bad("resampled output is too long"))?
    } else {
        src_frames
    };
    let total_out = resampled_frames(frames, in_rate, out_rate)
        .ok_or_else(|| bad("resampled output is too long"))?;
    if total_out > MP3_MAX_OUTPUT_FRAMES {
        return Err(bad(&format!(
            "the {out_rate} Hz MP3 would have {total_out} frames, past the {MP3_MAX_OUTPUT_FRAMES}-frame limit"
        )));
    }
    let mut b = Builder::new().ok_or_else(|| bad("LAME builder"))?;
    b.set_num_channels(audio.channels as u8)
        .map_err(|e| bad(&format!("channels: {e:?}")))?;
    b.set_sample_rate(in_rate)
        .map_err(|e| bad(&format!("sample rate: {e:?}")))?;
    // Pin the output rate LAME would otherwise pick itself, so the buffer sizing below matches
    // its resampler: input below 8 kHz is expanded up to 8 kHz (LAME's minimum MP3 rate).
    b.set_output_sample_rate(std::num::NonZeroU32::new(out_rate))
        .map_err(|e| bad(&format!("output sample rate: {e:?}")))?;
    b.set_brate(bitrate)
        .map_err(|e| bad(&format!("bitrate: {e:?}")))?;
    // ffmpeg's libmp3lame default is `-compression_level 3` (Quality::VeryNice here); Python's
    // `_save_mix` MP3 is that encoder, and quality 0 (Best) differs from it by up to 932 LSB.
    b.set_quality(Quality::VeryNice)
        .map_err(|e| bad(&format!("quality: {e:?}")))?;
    // LAME writes a placeholder Info frame first and fills it at flush. It carries the encoder delay and
    // padding that a decoder such as ffmpeg (Python's pydub path) uses to trim the gapless lead and tail.
    b.set_to_write_vbr_tag(true)
        .map_err(|e| bad(&format!("lame tag: {e:?}")))?;
    let mut enc = b.build().map_err(|e| bad(&format!("build: {e:?}")))?;
    let quantize = |s: f32| -> i16 {
        (s.clamp(-1.0, 1.0) * 32768.0)
            .floor()
            .clamp(-32768.0, 32767.0) as i16
    };
    // LAME is fed in chunks of MP3_ENCODE_CHUNK_FRAMES frames. One call over a whole 20-minute mix took
    // superlinear time (2026-12-09 gnawa stall: 15-20 min excerpts encoded in 6-9 s, the 20.8 min clip
    // in 78 s to over 400 s); LAME keeps its state across calls, so the bitstream is the same.
    // encode_to_vec writes into spare capacity, so reserve LAME's worst case first (the crate's
    // own example does the same); an empty Vec there hands LAME a zero-length output buffer.
    // At a rate below the MP3 minimum, LAME resamples up, so each chunk is chosen to produce about
    // MP3_ENCODE_CHUNK_FRAMES output frames and both reservations use the expanded frame count.
    let mut out = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(total_out));
    let encode_chunk = |enc: &mut mp3lame_encoder::Encoder,
                        pcm: &[i16],
                        chunk_frames: usize,
                        out: &mut Vec<u8>|
     -> Result<(), AudioError> {
        let chunk_out = resampled_frames(chunk_frames, in_rate, out_rate)
            .ok_or_else(|| bad("resampled output is too long"))?;
        out.reserve(mp3lame_encoder::max_required_buffer_size(chunk_out));
        match audio.channels {
            1 => {
                enc.encode_to_vec(MonoPcm(pcm), out)
                    .map_err(|e| bad(&format!("encode: {e:?}")))?;
            }
            2 => {
                enc.encode_to_vec(InterleavedPcm(pcm), out)
                    .map_err(|e| bad(&format!("encode: {e:?}")))?;
            }
            n => return Err(bad(&format!("{n} channels"))),
        }
        Ok(())
    };
    if sub_audible {
        // Same linear interpolation as before, evaluated per output frame of the whole stream:
        // output frame j reads source position j * src_rate / 8000. Output frames round up, so
        // the tail holds the last source frame.
        let last = src_frames.saturating_sub(1);
        let src_rate = audio.sample_rate as u128;
        let mut j0 = 0usize;
        while j0 < frames {
            let j1 = (j0 + MP3_ENCODE_CHUNK_FRAMES).min(frames);
            let mut pcm = Vec::with_capacity((j1 - j0) * ch);
            for j in j0..j1 {
                let num = j as u128 * src_rate;
                let i = (num / 8000) as usize;
                let frac = (num % 8000) as f32 / 8000.0;
                if i >= last {
                    for c in 0..ch {
                        pcm.push(quantize(audio.samples[last * ch + c]));
                    }
                } else {
                    for c in 0..ch {
                        let a = audio.samples[i * ch + c];
                        let b = audio.samples[(i + 1) * ch + c];
                        pcm.push(quantize(a + (b - a) * frac));
                    }
                }
            }
            encode_chunk(&mut enc, &pcm, j1 - j0, &mut out)?;
            j0 = j1;
        }
    } else {
        let chunk_frames = if in_rate >= out_rate {
            MP3_ENCODE_CHUNK_FRAMES
        } else {
            // Below 8 kHz LAME resamples up to 8 kHz, so pick an input chunk that produces about
            // MP3_ENCODE_CHUNK_FRAMES output frames (at 16 Hz that is 882 input frames).
            (MP3_ENCODE_CHUNK_FRAMES as u128 * in_rate as u128 / out_rate as u128) as usize
        };
        let chunk_frames = chunk_frames.max(1);
        let mut s0 = 0usize;
        while s0 < src_frames {
            let s1 = (s0 + chunk_frames).min(src_frames);
            let pcm: Vec<i16> = audio.samples[s0 * ch..s1 * ch]
                .iter()
                .map(|&s| quantize(s))
                .collect();
            encode_chunk(&mut enc, &pcm, s1 - s0, &mut out)?;
            s0 = s1;
        }
    }
    // FlushGap pads the last frame, so the decoded length is the input length plus the LAME tag's trim.
    // FlushNoGap dropped about 1458 tail frames (decoded 54767 of 56225). Reserve the documented
    // flush minimum (7200 bytes) because the spare left from the last encode can be less.
    out.reserve(mp3lame_encoder::max_required_buffer_size(0));
    enc.flush_to_vec::<FlushGap>(&mut out)
        .map_err(|e| bad(&format!("flush: {e:?}")))?;
    // Replace the placeholder frame at the head of the stream with the filled Info frame.
    let mut tag = Vec::with_capacity(enc.lame_tag_size());
    if enc.lame_tag_encode_to_vec(&mut tag).is_some() && tag.len() <= out.len() {
        out[..tag.len()].copy_from_slice(&tag);
    }
    Ok(out)
}

#[cfg(test)]
mod odd_chunk_tests {
    use super::*;

    fn rebuilt(bytes: &[u8]) -> Option<Vec<u8>> {
        rebuild_wav(bytes).expect("unexpected sample-limit error")
    }

    /// A 16-bit mono WAV whose `LIST` chunk has an odd size (7) and so a pad byte before `data`,
    /// the layout some editors write and Python's wave/soundfile read.
    fn wav_with_odd_list_chunk(samples: &[i16]) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes()); // PCM
        body.extend_from_slice(&1u16.to_le_bytes()); // mono
        body.extend_from_slice(&22050u32.to_le_bytes());
        body.extend_from_slice(&(22050u32 * 2).to_le_bytes());
        body.extend_from_slice(&2u16.to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&7u32.to_le_bytes());
        body.extend_from_slice(b"INFOabc");
        body.push(0); // RIFF pad byte for the odd-sized chunk
        body.extend_from_slice(b"data");
        body.extend_from_slice(&((samples.len() * 2) as u32).to_le_bytes());
        for s in samples {
            body.extend_from_slice(&s.to_le_bytes());
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn odd_sized_chunk_before_data_decodes_through_the_chunk_walk() {
        let samples = [0i16, 16384, -16384, 32767];
        let bytes = wav_with_odd_list_chunk(&samples);
        let canonical = rebuilt(&bytes).expect("a RIFF/WAVE file with fmt and data");
        let a = decode_wav(std::io::Cursor::new(canonical)).unwrap();
        assert_eq!(a.channels, 1);
        assert_eq!(a.sample_rate, 22050);
        let want: Vec<f32> = samples.iter().map(|&s| s as f32 / 32768.0).collect();
        assert_eq!(a.samples, want);
    }

    #[test]
    fn read_wav_opens_the_odd_chunk_file_from_disk() {
        let path =
            std::env::temp_dir().join(format!("gk-audio-odd-chunk-{}.wav", std::process::id()));
        std::fs::write(&path, wav_with_odd_list_chunk(&[8192, -8192])).unwrap();
        let a = read_wav(&path);
        let _ = std::fs::remove_file(&path);
        let a = a.expect("read_wav falls back to the chunk walk");
        assert_eq!(a.frames(), 2);
        assert_eq!(a.samples, vec![0.25, -0.25]);
    }

    #[test]
    fn unpadded_odd_chunk_before_fmt_is_rejected_like_ffmpeg() {
        // An odd-sized chunk before `fmt ` without its RIFF pad byte shifts every later
        // chunk header: ffmpeg 6.1.1 finds no `fmt ` tag and rejects the file, so gk must
        // not fall back to hound's forgiving reader.
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        body.extend_from_slice(b"JUNK");
        body.extend_from_slice(&3u32.to_le_bytes());
        body.extend_from_slice(b"abc"); // no pad byte
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes()); // PCM
        body.extend_from_slice(&1u16.to_le_bytes()); // mono
        body.extend_from_slice(&8000u32.to_le_bytes());
        body.extend_from_slice(&8000u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&8u16.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(&4u32.to_le_bytes());
        body.extend_from_slice(&[0x80, 0x80, 0x80, 0x80]);
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        let path = std::env::temp_dir().join(format!(
            "gk-audio-unpadded-odd-chunk-{}.wav",
            std::process::id()
        ));
        std::fs::write(&path, out).unwrap();
        let result = read_wav(&path);
        let _ = std::fs::remove_file(&path);
        let err = result.expect_err("no fmt chunk found after the shifted header");
        assert!(
            err.plain().contains("not a readable WAV"),
            "{}",
            err.plain()
        );
    }

    #[test]
    fn incomplete_wav_names_a_chunk_that_declares_more_bytes_than_the_file() {
        let mut body = b"WAVE".to_vec();
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&9999u32.to_le_bytes());
        body.extend_from_slice(b"xx");
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        let err = read_audio_bytes(out, "wav").expect_err("no fmt chunk and an overrunning LIST");
        assert_eq!(
            err.plain(),
            "not a readable WAV (its content is not WAV audio, or it is truncated or damaged; the header or audio data is incomplete); chunk 'LIST' at byte 12 declares 9999 bytes but the file is only 22 bytes"
        );
    }

    #[test]
    fn unpadded_odd_chunk_after_fmt_before_data_is_rejected_like_ffmpeg() {
        // An odd-sized `JUNK` between `fmt ` and `data` without its RIFF pad byte shifts the
        // `data` header: ffmpeg 6.1.1 finds no `data` tag and rejects the file (so does
        // Python's wave), while hound's forgiving reader used to decode it.
        let make = |padded: bool| -> Vec<u8> {
            let mut body = Vec::new();
            body.extend_from_slice(b"WAVE");
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&16u32.to_le_bytes());
            body.extend_from_slice(&1u16.to_le_bytes()); // PCM
            body.extend_from_slice(&1u16.to_le_bytes()); // mono
            body.extend_from_slice(&8000u32.to_le_bytes());
            body.extend_from_slice(&16000u32.to_le_bytes());
            body.extend_from_slice(&2u16.to_le_bytes());
            body.extend_from_slice(&16u16.to_le_bytes());
            body.extend_from_slice(b"JUNK");
            body.extend_from_slice(&3u32.to_le_bytes());
            body.extend_from_slice(b"abc");
            if padded {
                body.push(0);
            }
            body.extend_from_slice(b"data");
            body.extend_from_slice(&16000u32.to_le_bytes());
            let audio = body.len();
            body.resize(audio + 16000, 0);
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        };
        let err = read_audio_bytes(make(false), "wav")
            .expect_err("no data chunk found after the shifted header");
        assert!(
            err.plain().contains("not a readable WAV"),
            "{}",
            err.plain()
        );
        let path = std::env::temp_dir().join(format!(
            "gk-audio-unpadded-after-fmt-{}.wav",
            std::process::id()
        ));
        std::fs::write(&path, make(false)).unwrap();
        let err = read_wav(&path).expect_err("read_wav must reject it too");
        let _ = std::fs::remove_file(&path);
        assert!(
            err.plain().contains("not a readable WAV"),
            "{}",
            err.plain()
        );
        let padded = read_audio_bytes(make(true), "wav").expect("padded odd chunk decodes");
        assert_eq!(padded.frames(), 8000);
        // An ID3v2 tag before the WAV must not let the forgiving fallback skip the same check.
        let mut tag = b"ID3\x04\x00\x00\x00\x00\x00\x40".to_vec();
        tag.resize(74, 0);
        let mut tagged_unpadded = tag.clone();
        tagged_unpadded.extend_from_slice(&make(false));
        let err = read_audio_bytes(tagged_unpadded.clone(), "wav")
            .expect_err("tagged WAV bytes must be rejected too");
        assert!(
            err.plain().contains("not a readable WAV"),
            "{}",
            err.plain()
        );
        let tagged_path = std::env::temp_dir().join(format!(
            "gk-audio-unpadded-after-fmt-id3-{}.wav",
            std::process::id()
        ));
        std::fs::write(&tagged_path, &tagged_unpadded).unwrap();
        let err = read_wav(&tagged_path).expect_err("tagged read_wav must reject it too");
        assert!(
            err.plain().contains("not a readable WAV"),
            "{}",
            err.plain()
        );
        let mut tagged_padded = tag;
        tagged_padded.extend_from_slice(&make(true));
        let audio = read_audio_bytes(tagged_padded.clone(), "wav").expect("tagged padded decodes");
        assert_eq!(audio.frames(), 8000);
        std::fs::write(&tagged_path, &tagged_padded).unwrap();
        let audio = read_wav(&tagged_path).expect("tagged padded decodes from disk");
        let _ = std::fs::remove_file(&tagged_path);
        assert_eq!(audio.frames(), 8000);
    }

    #[test]
    fn eight_bit_g711_alaw_and_mulaw_wavs_decode_like_ffmpeg() {
        let make = |tag: u16, data: &[u8]| -> Vec<u8> {
            let mut body = Vec::new();
            body.extend_from_slice(b"WAVE");
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&16u32.to_le_bytes());
            body.extend_from_slice(&tag.to_le_bytes());
            body.extend_from_slice(&1u16.to_le_bytes()); // mono
            body.extend_from_slice(&8000u32.to_le_bytes());
            body.extend_from_slice(&8000u32.to_le_bytes());
            body.extend_from_slice(&1u16.to_le_bytes());
            body.extend_from_slice(&8u16.to_le_bytes());
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        };
        // Values ffmpeg decodes these bytes to (all 256 codes checked against ffmpeg).
        let cases: [(u16, &[u8], &[i16]); 2] = [
            (7, &[0x00, 0x7f, 0x80, 0xff], &[-32124, 0, 32124, 0]),
            (6, &[0x00, 0xd5, 0x55, 0xff], &[-5504, 8, -8, 848]),
        ];
        for (i, (tag, codes, want)) in cases.into_iter().enumerate() {
            let path =
                std::env::temp_dir().join(format!("gk-audio-g711-{i}-{}.wav", std::process::id()));
            std::fs::write(&path, make(tag, codes)).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("a G.711 WAV decodes through read_wav");
            assert_eq!(a.sample_rate, 8000);
            assert_eq!(a.channels, 1);
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(a.samples, want_f32);
        }
    }

    #[test]
    fn g711_wavs_ignore_declared_bits_and_block_align_like_ffmpeg() {
        // ffmpeg selects pcm_alaw/pcm_mulaw from the tag alone: one byte per sample,
        // whatever wBitsPerSample and wBlockAlign claim (checked against ffmpeg 6.1.1).
        let make = |tag: u16, channels: u16, bits: u16, block_align: u16, data: &[u8]| -> Vec<u8> {
            let mut body = Vec::new();
            body.extend_from_slice(b"WAVE");
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&16u32.to_le_bytes());
            body.extend_from_slice(&tag.to_le_bytes());
            body.extend_from_slice(&channels.to_le_bytes());
            body.extend_from_slice(&8000u32.to_le_bytes());
            body.extend_from_slice(&(8000u32 * block_align as u32).to_le_bytes());
            body.extend_from_slice(&block_align.to_le_bytes());
            body.extend_from_slice(&bits.to_le_bytes());
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        };
        let cases: [(u16, u16, &[u8], Vec<i16>); 3] = [
            (7, 1, &[0x00, 0x7f, 0x80, 0xff], vec![-32124, 0, 32124, 0]),
            (6, 2, &[0x00, 0xd5, 0x55, 0xff], vec![-5504, 8, -8, 848]),
            // Odd byte count: every byte is a sample, not a block_align-sized frame.
            (
                7,
                1,
                &[0x00, 0x7f, 0x80, 0xff, 1, 2, 3],
                [0x00, 0x7f, 0x80, 0xff, 1, 2, 3]
                    .iter()
                    .map(|&b| mulaw_to_i16(b))
                    .collect(),
            ),
        ];
        for (i, (tag, channels, data, want)) in cases.into_iter().enumerate() {
            let wav = make(tag, channels, 16, 2 * channels, data);
            let path = std::env::temp_dir()
                .join(format!("gk-audio-g711-16-{i}-{}.wav", std::process::id()));
            std::fs::write(&path, &wav).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("a G.711 WAV decodes regardless of declared bits");
            assert_eq!(a.channels, channels);
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(a.samples, want_f32);
        }
    }

    #[test]
    fn ima_adpcm_wavs_decode_like_ffmpeg() {
        let make =
            |channels: u16, block: u16, spb: u16, header: &[u8], payload: &[u8]| -> Vec<u8> {
                let mut fmt = Vec::new();
                fmt.extend_from_slice(&0x0011u16.to_le_bytes()); // WAVE_FORMAT_DVI_ADPCM
                fmt.extend_from_slice(&channels.to_le_bytes());
                fmt.extend_from_slice(&8000u32.to_le_bytes());
                fmt.extend_from_slice(&8000u32.to_le_bytes());
                fmt.extend_from_slice(&block.to_le_bytes());
                fmt.extend_from_slice(&4u16.to_le_bytes());
                fmt.extend_from_slice(&2u16.to_le_bytes());
                fmt.extend_from_slice(&spb.to_le_bytes());
                let mut data = header.to_vec();
                data.extend_from_slice(payload);
                let mut body = b"WAVE".to_vec();
                body.extend_from_slice(b"fmt ");
                body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
                body.extend_from_slice(&fmt);
                body.extend_from_slice(b"data");
                body.extend_from_slice(&(data.len() as u32).to_le_bytes());
                body.extend_from_slice(&data);
                let mut out = b"RIFF".to_vec();
                out.extend_from_slice(&(body.len() as u32).to_le_bytes());
                out.extend_from_slice(&body);
                out
            };
        // Values ffmpeg's adpcm_ima_wav decodes these blocks to (low nibble first; mono, then
        // 8-nibble runs alternating channels for stereo).
        let mono = make(1, 8, 9, &[0x64, 0x00, 5, 0], &[0x31, 0x8c, 0x70, 0x2f]);
        let stereo = make(
            2,
            16,
            9,
            &[0x64, 0x00, 5, 0, 0x38, 0xff, 10, 0],
            &[0x31, 0x8c, 0x70, 0x2f, 0x12, 0x43, 0x76, 0x98],
        );
        let cases: [(Vec<u8>, Vec<i16>); 2] = [
            (mono, vec![100, 104, 113, 102, 101, 102, 120, 81, 109]),
            (
                stereo,
                vec![
                    100, -200, 104, -189, 113, -183, 102, -169, 101, -154, 102, -127, 120, -69, 81,
                    -77, 109, -99,
                ],
            ),
        ];
        for (i, (bytes, want)) in cases.into_iter().enumerate() {
            let path =
                std::env::temp_dir().join(format!("gk-audio-ima-{i}-{}.wav", std::process::id()));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("an IMA ADPCM WAV decodes through read_wav");
            assert_eq!(
                (a.sample_rate, a.channels),
                (8000, if i == 0 { 1 } else { 2 })
            );
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(a.samples, want_f32);
        }
        // Trailing partial blocks: ffmpeg decodes a remainder of at least 4*ch header bytes by
        // emitting the header sample plus each complete 8-sample group of 4*ch payload bytes
        // and ignoring trailing bytes short of a group; a remainder shorter than the header is
        // dropped. Expected samples are ffmpeg 6.1.1's `adpcm_ima_wav` decode.
        let mono_header = [0x64, 0x00, 5, 0];
        let mono_payload = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        let mono_want_full: Vec<i16> = vec![
            100, 104, 108, 114, 119, 126, 132, 139, 149, 164, 186, 223, 289, 425, 719, 677, 639,
        ];
        let mono_group = vec![100, 104, 108, 114, 119, 126, 132, 139, 149];
        // (payload bytes present, expected samples): header only (4 B), one group (8 B),
        // that group plus 3 leftover bytes (11 B), and the full block (12 B).
        let mono_cases: Vec<(usize, Vec<i16>)> = vec![
            (0, vec![100]),
            (4, mono_group.clone()),
            (7, mono_group),
            (8, mono_want_full),
        ];
        for (i, (take, want)) in mono_cases.into_iter().enumerate() {
            let bytes = make(1, 12, 17, &mono_header, &mono_payload[..take]);
            let path = std::env::temp_dir().join(format!(
                "gk-audio-ima-partial-mono-{i}-{}.wav",
                std::process::id()
            ));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("a partial IMA block decodes through read_wav");
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(
                a.samples, want_f32,
                "mono IMA case with {take} payload bytes"
            );
        }
        // Stereo partial blocks need a complete 4*channels = 8-byte group per 8 samples per channel.
        let stereo_header = [0x64, 0x00, 5, 0, 0x38, 0xff, 10, 0];
        let stereo_payload = [
            0x31, 0x8c, 0x70, 0x2f, 0x12, 0x43, 0x76, 0x98, 0x5a, 0xcd, 0xa5, 0x3c, 0x9b, 0x6e,
            0x05, 0xf4,
        ];
        let stereo_first_group: Vec<i16> = vec![
            100, -200, 104, -189, 113, -183, 102, -169, 101, -154, 102, -127, 120, -69, 81, -77,
            109, -99,
        ];
        let stereo_cases: Vec<(usize, Vec<i16>)> = vec![
            (0, vec![100, -200]),    // 8-byte header only
            (4, vec![100, -200]),    // 4 payload bytes: incomplete group ignored
            (8, stereo_first_group), // 16 bytes: one complete group
        ];
        for (i, (take, want)) in stereo_cases.into_iter().enumerate() {
            let bytes = make(2, 24, 17, &stereo_header, &stereo_payload[..take]);
            let path = std::env::temp_dir().join(format!(
                "gk-audio-ima-partial-stereo-{i}-{}.wav",
                std::process::id()
            ));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("a partial stereo IMA block decodes through read_wav");
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(
                a.samples, want_f32,
                "stereo IMA case with {take} payload bytes"
            );
        }
        // A remainder shorter than the 4-byte mono header has no samples to decode.
        assert!(rebuilt(&make(1, 8, 9, &[0x64, 0x00, 5], &[])).is_none());
    }

    #[test]
    fn ima_invalid_step_index_keeps_earlier_blocks_like_ffmpeg() {
        let make = |channels: u16, block: u16, spb: u16, data: &[u8]| -> Vec<u8> {
            let mut fmt = Vec::new();
            fmt.extend_from_slice(&0x0011u16.to_le_bytes()); // WAVE_FORMAT_DVI_ADPCM
            fmt.extend_from_slice(&channels.to_le_bytes());
            fmt.extend_from_slice(&8000u32.to_le_bytes());
            fmt.extend_from_slice(&8000u32.to_le_bytes());
            fmt.extend_from_slice(&block.to_le_bytes());
            fmt.extend_from_slice(&4u16.to_le_bytes());
            fmt.extend_from_slice(&2u16.to_le_bytes());
            fmt.extend_from_slice(&spb.to_le_bytes());
            let mut body = b"WAVE".to_vec();
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
            body.extend_from_slice(&fmt);
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        };
        let decode = |i: usize, bytes: &[u8]| -> Result<Vec<f32>, AudioError> {
            let path = std::env::temp_dir().join(format!(
                "gk-audio-ima-badstep-{i}-{}.wav",
                std::process::id()
            ));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            a.map(|a| a.samples)
        };
        // ffmpeg 6.1.1 reads the step index as a 16-bit LE word (step byte plus pad byte) and
        // errors above 88. It stops at that block, keeps the complete blocks decoded before it
        // and ignores later ones. Case from probe19: two 4-byte mono blocks, the second with
        // step bytes 0x70 0x2f (12144) -> ffmpeg writes the first block's single sample (100).
        let two_blocks = make(1, 4, 1, &[0x64, 0, 5, 0, 0xc8, 0, 0x70, 0x2f]);
        let got = decode(0, &two_blocks).expect("the first block is kept");
        assert_eq!(got, vec![100.0 / 32768.0]);
        // Three 8-byte mono blocks (9 samples each): an invalid second block keeps the nine
        // samples of the first and stops before the third (ffmpeg output: 100 104 113 102 101
        // 102 120 81 109).
        let good = [0x64u8, 0, 5, 0, 0x31, 0x8c, 0x70, 0x2f];
        let bad = [0xc8u8, 0, 0x70, 0, 0x11, 0x11, 0x11, 0x11];
        let third = [0x2cu8, 0, 10, 0, 0x11, 0x22, 0x33, 0x44];
        let mut mid = good.to_vec();
        mid.extend_from_slice(&bad);
        mid.extend_from_slice(&third);
        let want: Vec<f32> = [100, 104, 113, 102, 101, 102, 120, 81, 109]
            .iter()
            .map(|&s| s as f32 / 32768.0)
            .collect();
        assert_eq!(
            decode(1, &make(1, 8, 9, &mid)).expect("keeps block 1"),
            want
        );
        // A bad first block decodes nothing; ffmpeg reports no frames.
        let mut first = bad.to_vec();
        first.extend_from_slice(&good);
        first.extend_from_slice(&third);
        assert!(decode(2, &make(1, 8, 9, &first)).is_err());
        // The pad byte is the high half of the 16-bit step index: step 5 with pad 1 is 261.
        let pad = [0x64u8, 0, 5, 1, 0x31, 0x8c, 0x70, 0x2f];
        assert!(decode(3, &make(1, 8, 9, &pad)).is_err());
        // A stereo block whose second channel has step 112 yields no samples either.
        let stereo_bad = [0x64u8, 0, 5, 0, 0xc8, 0, 0x70, 0];
        assert!(decode(4, &make(2, 8, 1, &stereo_bad)).is_err());
    }

    #[test]
    fn adpcm_header_fields_follow_ffmpeg_rules() {
        fn wav(fmt: &[u8], data: &[u8]) -> Vec<u8> {
            let mut body = b"WAVE".to_vec();
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
            body.extend_from_slice(fmt);
            if fmt.len() % 2 == 1 {
                body.push(0);
            }
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        }
        fn fmt(tag: u16, ch: u16, block: u16, bits: u16) -> Vec<u8> {
            let mut v = Vec::new();
            v.extend_from_slice(&tag.to_le_bytes());
            v.extend_from_slice(&ch.to_le_bytes());
            v.extend_from_slice(&8000u32.to_le_bytes());
            v.extend_from_slice(&8000u32.to_le_bytes());
            v.extend_from_slice(&block.to_le_bytes());
            v.extend_from_slice(&bits.to_le_bytes());
            v
        }
        fn decode(bytes: &[u8]) -> Result<Audio, AudioError> {
            let path = std::env::temp_dir().join(format!(
                "gk-audio-adpcm-header-{}-{}.wav",
                std::process::id(),
                bytes.as_ptr() as usize
            ));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let out = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            out
        }
        let ms_block = [0u8, 16, 0, 0, 0, 0, 0, 0x11];
        // ffmpeg selects MS ADPCM from the format tag alone, ignoring wBitsPerSample (8 and a
        // 14-byte WAVEFORMAT whose bits default to 8 both decode) and a zero block align makes
        // the whole chunk one block.
        for (bits, block, fmt_len) in [(8, 8, None), (4, 0, None), (4, 8, Some(14))] {
            let mut f = fmt(2, 1, block, bits);
            if let Some(n) = fmt_len {
                f.truncate(n);
            }
            let a = decode(&wav(&f, &ms_block)).expect("MS ADPCM decodes");
            let want: Vec<f32> = [0, 0, 16, 32].iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(
                a.samples, want,
                "MS fmt len {:?} bits {bits} block {block}",
                fmt_len
            );
        }
        // MS ADPCM with a zero block align: one 13-byte block decodes 14 samples.
        let ms_b = fmt(2, 1, 0, 4);
        let block13 = [
            0u8, 16, 0, 100, 0, 0xce, 0xff, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11,
        ];
        let a = decode(&wav(&ms_b, &block13)).expect("MS zero block align decodes");
        assert_eq!(a.samples.len(), 14);
        assert_eq!(a.samples[0], -50.0 / 32768.0);
        assert_eq!(a.samples[1], 100.0 / 32768.0);
        assert_eq!(a.samples[2], 116.0 / 32768.0);
        // IMA ADPCM accepts a 16-byte fmt (no samplesPerBlock extension), derives samples per
        // block from block align, and ignores a wrong samplesPerBlock field (ffmpeg does).
        let ima_block = [0x64u8, 0, 5, 0, 0x31, 0x8c, 0x70, 0x2f];
        let want: Vec<f32> = [100, 104, 113, 102, 101, 102, 120, 81, 109]
            .iter()
            .map(|&s| s as f32 / 32768.0)
            .collect();
        for (block, fmt_extra) in [
            (8u16, Vec::new()),
            (0, Vec::new()),
            (16, [2u8, 0, 5, 0].to_vec()),
        ] {
            let mut f = fmt(0x11, 1, block, 4);
            f.extend_from_slice(&fmt_extra);
            let mut data = ima_block.to_vec();
            if block == 16 {
                data.resize(16, 0);
                data.extend_from_slice(&[0u8; 16]);
            }
            let a = decode(&wav(&f, &data)).expect("IMA ADPCM decodes");
            if block == 16 {
                assert_eq!(a.samples.len(), 50, "ignored samplesPerBlock field");
            } else {
                assert_eq!(a.samples, want, "IMA block {block}");
            }
        }
        // An odd fmt chunk size is accepted like ffmpeg: fields read past the body continue
        // into the RIFF pad byte (a 15-byte fmt reads wBits across the pad).
        let want_ima: Vec<f32> = [100, 104, 113, 102, 101, 102, 120, 81, 109]
            .iter()
            .map(|&s| s as f32 / 32768.0)
            .collect();
        let want_ms: Vec<f32> = [0, 0, 16, 32].iter().map(|&s| s as f32 / 32768.0).collect();
        let mut odd_ms = fmt(2, 1, 8, 8);
        odd_ms.push(0);
        let a = decode(&wav(&odd_ms, &ms_block)).expect("odd MS fmt decodes like ffmpeg");
        assert_eq!(a.samples, want_ms);
        let mut odd_ima = fmt(0x11, 1, 8, 4);
        odd_ima.push(0);
        let a = decode(&wav(&odd_ima, &ima_block)).expect("odd IMA fmt decodes like ffmpeg");
        assert_eq!(a.samples, want_ima);
        let mut odd15 = fmt(0x11, 1, 8, 4);
        odd15.truncate(14);
        odd15.push(4);
        let a = decode(&wav(&odd15, &ima_block)).expect("15-byte IMA fmt crosses the pad");
        assert_eq!(a.samples, want_ima);
        // gk handles only the 4-bit IMA layout (0 is treated like 4). ffmpeg's adpcm_ima_wav
        // also decodes 2/3/5-bit layouts and maps 8 bits to ADPCM_ZORK; those stay unsupported.
        for bits in [1u16, 2, 3, 5, 6, 7, 8] {
            assert!(
                decode(&wav(&fmt(0x11, 1, 8, bits), &ima_block)).is_err(),
                "IMA bits {bits} must be refused"
            );
        }
        // WAVE_FORMAT_EXTENSIBLE IMA selects the layout from effective bits exactly like
        // ffmpeg's parse_waveformatex: a non-zero wValidBitsPerSample overrides
        // wBitsPerSample. 8 container bits with 4 valid bits decodes as the 4-bit IMA layout;
        // 4 container bits with 8/16 valid bits selects an unsupported layout (ZORK/invalid)
        // and is refused instead of silently decoding as 4-bit IMA.
        let ext_ima = |bits: u16, valid: u16| -> Vec<u8> {
            let mut f = fmt(0xFFFE, 1, 8, bits);
            f.extend_from_slice(&22u16.to_le_bytes()); // cbSize
            f.extend_from_slice(&valid.to_le_bytes());
            f.extend_from_slice(&0u32.to_le_bytes()); // channel mask
            f.extend_from_slice(&[
                0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38,
                0x9b, 0x71,
            ]);
            f
        };
        let a = decode(&wav(&ext_ima(8, 4), &ima_block))
            .expect("extensible IMA with 8 bits / 4 valid bits decodes as 4-bit");
        assert_eq!(a.samples, want_ima);
        let a = decode(&wav(&ext_ima(4, 0), &ima_block))
            .expect("extensible IMA with 0 valid bits uses wBitsPerSample");
        assert_eq!(a.samples, want_ima);
        for (bits, valid) in [(4u16, 8u16), (4, 16), (8, 8), (8, 16)] {
            assert!(
                decode(&wav(&ext_ima(bits, valid), &ima_block)).is_err(),
                "extensible IMA bits {bits} valid {valid} must be refused"
            );
        }
    }

    #[test]
    fn ms_adpcm_wavs_decode_like_ffmpeg() {
        let make = |channels: u16, block: u16, data: &[u8]| -> Vec<u8> {
            let mut fmt = Vec::new();
            fmt.extend_from_slice(&0x0002u16.to_le_bytes()); // WAVE_FORMAT_ADPCM
            fmt.extend_from_slice(&channels.to_le_bytes());
            fmt.extend_from_slice(&8000u32.to_le_bytes());
            fmt.extend_from_slice(&8000u32.to_le_bytes());
            fmt.extend_from_slice(&block.to_le_bytes());
            fmt.extend_from_slice(&4u16.to_le_bytes());
            fmt.extend_from_slice(&32u16.to_le_bytes());
            fmt.extend_from_slice(&0u16.to_le_bytes());
            fmt.extend_from_slice(&7u16.to_le_bytes());
            for (a, b) in [
                (256i16, 0i16),
                (512, -256),
                (0, 0),
                (192, 64),
                (240, 0),
                (460, -208),
                (392, -232),
            ] {
                fmt.extend_from_slice(&a.to_le_bytes());
                fmt.extend_from_slice(&b.to_le_bytes());
            }
            let mut body = b"WAVE".to_vec();
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
            body.extend_from_slice(&fmt);
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out
        };
        // Values ffmpeg's adpcm_ms decodes these blocks to. Mono: one 13-byte block
        // (predictor 5, delta 200, sample1 -1000, sample2 2000) plus a trailing 5-byte partial
        // block shorter than the 7-byte header, which must be dropped. Stereo: one 18-byte block (predictors 1/3, field-major header),
        // payload bytes splitting high nibble to ch0 and low to ch1.
        let mut mono_data = vec![
            5, 200, 0, 0x18, 0xfc, 0xd0, 0x07, /* header s1=-1000 s2=2000 */
            0x07, 0x8f, 0x6c, 0xde, 0x11, 0x22,
        ];
        mono_data.extend_from_slice(&[0xaa, 0xbb, 0xcc, 0xdd, 0xee]);
        let mono = make(1, 13, &mono_data);
        let mut stereo_data = vec![1, 3];
        stereo_data.extend_from_slice(&100i16.to_le_bytes());
        stereo_data.extend_from_slice(&250i16.to_le_bytes());
        stereo_data.extend_from_slice(&(-3000i16).to_le_bytes());
        stereo_data.extend_from_slice(&12000i16.to_le_bytes());
        stereo_data.extend_from_slice(&5000i16.to_le_bytes());
        stereo_data.extend_from_slice(&(-12000i16).to_le_bytes());
        stereo_data.extend_from_slice(&[0x08, 0x7f, 0xf0, 0x9a]);
        let stereo = make(2, 18, &stereo_data);
        let cases: [(Vec<u8>, u16, Vec<i16>); 2] = [
            (
                mono,
                1,
                vec![
                    2000, -1000, -3421, -4081, -7985, -12319, -8711, -14891, -27995, -32768,
                    -32768, -30247, -24118, -15521,
                ],
            ),
            (
                stereo,
                2,
                vec![
                    5000, -12000, -3000, 12000, -11000, 4000, -18377, 5250, -25967, 4937, -32768,
                    1391,
                ],
            ),
        ];
        for (i, (bytes, channels, want)) in cases.into_iter().enumerate() {
            let path =
                std::env::temp_dir().join(format!("gk-audio-ms-{i}-{}.wav", std::process::id()));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("an MS ADPCM WAV decodes through read_wav");
            assert_eq!((a.sample_rate, a.channels), (8000, channels));
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(a.samples, want_f32);
        }
        // Trailing partial blocks: ffmpeg decodes a remainder of at least the 7*ch header by
        // emitting the two header samples plus every available payload byte (mono: two
        // samples, stereo: one frame), and drops a remainder shorter than the header. Expected
        // samples are ffmpeg 6.1.1's `adpcm_ms` decode.
        let mono_partial_header: Vec<u8> = {
            let mut d = vec![0u8];
            d.extend_from_slice(&200i16.to_le_bytes());
            d.extend_from_slice(&1000i16.to_le_bytes());
            d.extend_from_slice(&2000i16.to_le_bytes());
            d
        };
        let mono_partial_payload = [0x07, 0x8f, 0x6c, 0xde, 0x11, 0x22];
        let mono_partial_want: Vec<i16> = vec![
            2000, 1000, 1000, 2253, -1179, -2466, 4470, -4778, -13094, -18074, -15837, -13828,
        ];
        // (payload bytes present, expected samples): 7-byte header-only (2), 1 byte (4),
        // 5 bytes (12), and the full 6-byte payload (14).
        let mono_partial_cases: Vec<(usize, Vec<i16>)> = vec![
            (0, vec![2000, 1000]),
            (1, vec![2000, 1000, 1000, 2253]),
            (5, mono_partial_want[..12].to_vec()),
            (
                6,
                vec![
                    2000, 1000, 1000, 2253, -1179, -2466, 4470, -4778, -13094, -18074, -15837,
                    -13828, -10220, -6980,
                ],
            ),
        ];
        for (i, (take, want)) in mono_partial_cases.into_iter().enumerate() {
            let mut data = mono_partial_header.clone();
            data.extend_from_slice(&mono_partial_payload[..take]);
            let bytes = make(1, 13, &data);
            let path = std::env::temp_dir().join(format!(
                "gk-audio-ms-partial-mono-{i}-{}.wav",
                std::process::id()
            ));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("a partial MS ADPCM block decodes through read_wav");
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(
                a.samples, want_f32,
                "mono MS case with {take} payload bytes"
            );
        }
        // A remainder shorter than the 7-byte mono header is dropped.
        let short = make(1, 13, &mono_partial_header[..6]);
        assert!(rebuilt(&short).is_none());
        // Stereo partial blocks: 14-byte header then one frame per payload byte.
        let stereo_partial_header: Vec<u8> = {
            let mut d = vec![1u8, 3u8];
            d.extend_from_slice(&100i16.to_le_bytes());
            d.extend_from_slice(&250i16.to_le_bytes());
            d.extend_from_slice(&(-3000i16).to_le_bytes());
            d.extend_from_slice(&12000i16.to_le_bytes());
            d.extend_from_slice(&5000i16.to_le_bytes());
            d.extend_from_slice(&(-12000i16).to_le_bytes());
            d
        };
        let stereo_partial_payload = [0x08, 0x7f, 0xf0, 0x9a];
        let stereo_partial_want: Vec<i16> = vec![
            5000, -12000, -3000, 12000, -11000, 4000, -18377, 5250, -25967, 4937, -32768, 1391,
        ];
        let stereo_partial_cases: Vec<(usize, Vec<i16>)> = vec![
            (0, vec![5000, -12000, -3000, 12000]), // header only: 4 samples
            (1, stereo_partial_want[..6].to_vec()), // 1 payload byte: 6 samples
            (3, stereo_partial_want[..10].to_vec()), // 3 payload bytes: 10 samples
            (4, stereo_partial_want),              // full block: 12 samples
        ];
        for (i, (take, want)) in stereo_partial_cases.into_iter().enumerate() {
            let mut data = stereo_partial_header.clone();
            data.extend_from_slice(&stereo_partial_payload[..take]);
            let bytes = make(2, 18, &data);
            let path = std::env::temp_dir().join(format!(
                "gk-audio-ms-partial-stereo-{i}-{}.wav",
                std::process::id()
            ));
            std::fs::write(&path, bytes).expect("write the test WAV");
            let a = read_wav(&path);
            let _ = std::fs::remove_file(&path);
            let a = a.expect("a partial stereo MS ADPCM block decodes through read_wav");
            let want_f32: Vec<f32> = want.iter().map(|&s| s as f32 / 32768.0).collect();
            assert_eq!(
                a.samples, want_f32,
                "stereo MS case with {take} payload bytes"
            );
        }
        // A remainder shorter than the 14-byte stereo header is dropped.
        let short_stereo = make(2, 18, &stereo_partial_header[..13]);
        assert!(rebuilt(&short_stereo).is_none());
    }

    #[test]
    fn rebuild_wav_refuses_what_is_not_a_wave_file() {
        assert!(rebuilt(b"RIFF\0\0\0\0AVI ").is_none());
        assert!(rebuilt(b"not a wav at all").is_none());
    }

    #[test]
    fn truncated_wav_corrects_the_header_to_the_bytes_present() {
        // A 4-sample data chunk whose header claims 400 samples: a cut download keeps half the data.
        let mut bytes = wav_with_odd_list_chunk(&[0i16; 200]);
        let data_at = bytes
            .windows(4)
            .position(|w| w == b"data")
            .expect("the data chunk");
        bytes.truncate(data_at + 8 + 8); // header + four samples
        let fixed = rebuilt(&bytes).expect("the available frames are rebuilt");
        let a = decode_wav(std::io::Cursor::new(fixed)).unwrap();
        assert_eq!(a.frames(), 4);
        assert!(a.samples.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn rf64_wav_takes_its_data_size_from_ds64() {
        let samples: [i16; 4] = [1000, -1000, 32767, -32768];
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut fmt = vec![1u8, 0, 1, 0]; // PCM, mono
        fmt.extend_from_slice(&44100u32.to_le_bytes());
        fmt.extend_from_slice(&(44100u32 * 2).to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let mut ds64 = Vec::new();
        ds64.extend_from_slice(&0u64.to_le_bytes()); // riff size (unused)
        ds64.extend_from_slice(&(data.len() as u64).to_le_bytes());
        ds64.extend_from_slice(&(samples.len() as u64).to_le_bytes());
        ds64.extend_from_slice(&0u32.to_le_bytes()); // no table
        let mut bytes = b"RF64".to_vec();
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"ds64");
        bytes.extend_from_slice(&(ds64.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&ds64);
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&fmt);
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(&data);
        let fixed = rebuilt(&bytes).expect("an RF64 file with ds64 is rebuilt");
        let a = decode_wav(std::io::Cursor::new(fixed)).unwrap();
        let want: Vec<f32> = samples.iter().map(|&s| s as f32 / 32768.0).collect();
        assert_eq!(a.samples, want);
        // Without ds64 the 64-bit sizes cannot be resolved.
        let mut no_ds64 = bytes[..12].to_vec();
        no_ds64.extend_from_slice(&bytes[12 + 8 + ds64.len()..]);
        assert!(rebuilt(&no_ds64).is_none());
    }

    #[test]
    fn rf64_uses_ds64_data_size_regardless_of_chunk_raw_size() {
        let samples: [i16; 8] = [1000, -1000, 2000, -2000, 3000, -3000, 4000, -4000];
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut fmt = vec![1u8, 0, 1, 0];
        fmt.extend_from_slice(&8000u32.to_le_bytes());
        fmt.extend_from_slice(&16000u32.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let build = |magic: &[u8; 4], ds_size: u64, chunks: &[u8]| {
            let mut ds64 = Vec::new();
            ds64.extend_from_slice(&0u64.to_le_bytes());
            ds64.extend_from_slice(&ds_size.to_le_bytes());
            ds64.extend_from_slice(&0u64.to_le_bytes());
            ds64.extend_from_slice(&0u32.to_le_bytes());
            let mut b = magic.to_vec();
            b.extend_from_slice(&u32::MAX.to_le_bytes());
            b.extend_from_slice(b"WAVE");
            b.extend_from_slice(b"ds64");
            b.extend_from_slice(&(ds64.len() as u32).to_le_bytes());
            b.extend_from_slice(&ds64);
            b.extend_from_slice(chunks);
            b
        };
        let mut fmt_chunk = b"fmt ".to_vec();
        fmt_chunk.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        fmt_chunk.extend_from_slice(&fmt);
        // Chunk raw size 8 but ds64.dataSize 16: ffmpeg decodes all 8 samples.
        let mut chunk = b"data".to_vec();
        chunk.extend_from_slice(&8u32.to_le_bytes());
        chunk.extend_from_slice(&data);
        let mut chunks = fmt_chunk.clone();
        chunks.extend_from_slice(&chunk);
        for magic in [b"RF64", b"BW64"] {
            let bytes = build(magic, 16, &chunks);
            let fixed = rebuilt(&bytes).expect("rebuilt");
            let a = decode_wav(std::io::Cursor::new(fixed)).unwrap();
            assert_eq!(a.frames(), 8, "{}", String::from_utf8_lossy(magic));
        }
        // Zero-size data chunk with ds64.dataSize 8: ffmpeg reads 8 bytes from the position
        // where the next data chunk's header starts (the header bytes themselves), 4 samples.
        let mut chunks = fmt_chunk;
        chunks.extend_from_slice(b"data");
        chunks.extend_from_slice(&0u32.to_le_bytes());
        chunks.extend_from_slice(&chunk);
        let bytes = build(b"RF64", 8, &chunks);
        let fixed = rebuilt(&bytes).expect("rebuilt");
        assert_eq!(decode_wav(std::io::Cursor::new(fixed)).unwrap().frames(), 4);
    }

    #[test]
    fn truncated_wav_drops_a_partial_frame_and_refuses_no_frames() {
        let mut bytes = wav_with_odd_list_chunk(&[0i16; 200]);
        let data_at = bytes.windows(4).position(|w| w == b"data").unwrap();
        bytes.truncate(data_at + 8 + 7); // three whole frames and one byte
        let fixed = rebuilt(&bytes).expect("three frames are rebuilt");
        let a = decode_wav(std::io::Cursor::new(fixed)).unwrap();
        assert_eq!(a.frames(), 3);
        let mut none = wav_with_odd_list_chunk(&[0i16; 200]);
        none.truncate(data_at + 8 + 1); // less than one frame
        assert!(rebuilt(&none).is_none());
        let complete = rebuilt(&wav_with_odd_list_chunk(&[1, 2])).expect("whole file");
        assert_eq!(
            decode_wav(std::io::Cursor::new(complete)).unwrap().frames(),
            2
        );
    }

    /// A WAV built from a raw `fmt ` body and raw `data` bytes, with the header length set to
    /// `declared` when given (an over-claim models a cut download).
    fn wav_with_fmt_data(fmt: &[u8], data: &[u8], declared: usize) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        body.extend_from_slice(fmt);
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(declared as u32).to_le_bytes());
        body.extend_from_slice(data);
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn pcm32_with_waveformatex_fmt_chunk_decodes() {
        let samples: [i32; 4] = [0, 1 << 30, -(1 << 30), i32::MAX];
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        for fmt_len in [18usize, 40] {
            let mut fmt = vec![1u8, 0, 1, 0]; // PCM, mono
            fmt.extend_from_slice(&22050u32.to_le_bytes());
            fmt.extend_from_slice(&(22050u32 * 4).to_le_bytes());
            fmt.extend_from_slice(&4u16.to_le_bytes());
            fmt.extend_from_slice(&32u16.to_le_bytes());
            fmt.extend_from_slice(&0u16.to_le_bytes()); // cbSize
            fmt.resize(fmt_len, 0); // WAVEFORMATEX padding or full 40-byte form
            let bytes = wav_with_fmt_data(&fmt, &data, data.len());
            let a = decode_wav(std::io::Cursor::new(rebuilt(&bytes).expect("rebuilt")))
                .expect("hound reads the normalized fmt");
            assert_eq!(a.samples.len(), 4);
            let want: Vec<f32> = samples.iter().map(|&s| s as f32 / 2147483648.0).collect();
            assert_eq!(a.samples, want);
        }
    }

    #[test]
    fn pcm16_fmt18_with_cbsize_decodes_like_fmt16() {
        // WAVEFORMATEX PCM16 has an 18-byte fmt chunk with cbSize=0; ffmpeg and editors write it.
        let samples: [i16; 4] = [0, 16384, -16384, -32768];
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut fmt16 = vec![1u8, 0, 1, 0]; // PCM, mono
        fmt16.extend_from_slice(&22050u32.to_le_bytes());
        fmt16.extend_from_slice(&(22050u32 * 2).to_le_bytes());
        fmt16.extend_from_slice(&2u16.to_le_bytes());
        fmt16.extend_from_slice(&16u16.to_le_bytes());
        let mut fmt18 = fmt16.clone();
        fmt18.extend_from_slice(&0u16.to_le_bytes()); // cbSize
        let short = wav_with_fmt_data(&fmt16, &data, data.len());
        let long = wav_with_fmt_data(&fmt18, &data, data.len());
        let a = read_audio_bytes(short, "wav").expect("fmt16 decodes");
        let b = read_audio_bytes(long, "wav").expect("fmt18 decodes");
        assert_eq!((a.channels, a.sample_rate), (1, 22050));
        assert_eq!(a.samples, b.samples);
        let want: Vec<f32> = samples.iter().map(|&s| s as f32 / 32768.0).collect();
        assert_eq!(b.samples, want);
    }

    #[test]
    fn float64_wav_decodes_as_f32_in_plain_and_extensible_fmt() {
        let values: [f64; 4] = [0.0, 0.25, -0.5, 1.0];
        let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let plain = [3u8, 0, 1, 0]
            .into_iter()
            .chain(22050u32.to_le_bytes())
            .chain((22050u32 * 8).to_le_bytes())
            .chain(8u16.to_le_bytes())
            .chain(64u16.to_le_bytes())
            .collect::<Vec<u8>>();
        let mut ext = vec![0xFE, 0xFF, 1, 0];
        ext.extend_from_slice(&22050u32.to_le_bytes());
        ext.extend_from_slice(&(22050u32 * 8).to_le_bytes());
        ext.extend_from_slice(&8u16.to_le_bytes());
        ext.extend_from_slice(&64u16.to_le_bytes());
        ext.extend_from_slice(&22u16.to_le_bytes());
        ext.extend_from_slice(&64u16.to_le_bytes());
        ext.extend_from_slice(&0u32.to_le_bytes());
        ext.extend_from_slice(&[3, 0]);
        ext.extend_from_slice(&[0u8; 14]);
        for fmt in [plain, ext] {
            let bytes = wav_with_fmt_data(&fmt, &data, data.len());
            // decode_wav itself rejects 64-bit float (plain as Wav, extensible as Unsupported);
            // read_audio_bytes and read_wav recover through rebuild_wav.
            assert!(decode_wav(std::io::Cursor::new(bytes.clone())).is_err());
            let a = read_audio_bytes(bytes, "wav").expect("float64 WAV decodes");
            assert_eq!(a.samples, vec![0.0f32, 0.25, -0.5, 1.0]);
        }
    }

    #[test]
    fn float64_wav_drops_a_partial_frame_when_cut() {
        let data: Vec<u8> = [0.0f64, 0.5]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .chain([1u8, 2, 3])
            .collect();
        let fmt = [3u8, 0, 1, 0]
            .into_iter()
            .chain(22050u32.to_le_bytes())
            .chain((22050u32 * 8).to_le_bytes())
            .chain(8u16.to_le_bytes())
            .chain(64u16.to_le_bytes())
            .collect::<Vec<u8>>();
        let bytes = wav_with_fmt_data(&fmt, &data, 16);
        let a = read_audio_bytes(bytes, "wav").expect("two whole frames");
        assert_eq!(a.samples, vec![0.0f32, 0.5]);
    }

    #[test]
    fn zero_rate_wav_is_refused_instead_of_an_absurd_grid() {
        let mut fmt = vec![1u8, 0, 1, 0]; // PCM, mono
        fmt.extend_from_slice(&0u32.to_le_bytes()); // 0 Hz
        fmt.extend_from_slice(&0u32.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes());
        fmt.extend_from_slice(&16u16.to_le_bytes());
        let bytes = wav_with_fmt_data(&fmt, &[0u8; 4096], 4096);
        let err = read_audio_bytes(bytes.clone(), "wav").expect_err("0 Hz must be refused");
        assert!(matches!(err, AudioError::Decode(_)), "got {err:?}");
        assert!(err.plain().contains("0 Hz"), "got: {}", err.plain());
        let path =
            std::env::temp_dir().join(format!("gk-audio-zero-rate-{}.wav", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let err = read_wav(&path).expect_err("0 Hz must be refused from disk too");
        let _ = std::fs::remove_file(&path);
        assert!(err.plain().contains("0 Hz"), "got: {}", err.plain());
    }

    /// A 16-bit mono WAV with `channels` interleaved channels (all but the first negated), so a
    /// frame is `channels` samples and the block alignment is visible in the decoded length.
    fn wav_with_channels(samples_per_channel: usize, channels: u16) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes()); // PCM
        body.extend_from_slice(&channels.to_le_bytes());
        body.extend_from_slice(&22050u32.to_le_bytes());
        body.extend_from_slice(&(22050u32 * 2 * channels as u32).to_le_bytes());
        body.extend_from_slice(&(2 * channels).to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(
            &((samples_per_channel * channels as usize * 2) as u32).to_le_bytes(),
        );
        for i in 0..samples_per_channel {
            let v = (i as i16).wrapping_mul(1024);
            for c in 0..channels {
                let s = if c == 0 { v } else { v.wrapping_neg() };
                body.extend_from_slice(&s.to_le_bytes());
            }
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn six_channel_wav_reads_every_channel() {
        let a = decode_wav(std::io::Cursor::new(wav_with_channels(32, 6))).unwrap();
        assert_eq!(a.channels, 6);
        assert_eq!(a.frames(), 32);
        assert!(a.samples[7] < 0.0, "second channel is the negated one");
        assert!(a.samples[6] > 0.0, "frame 1 starts at channel 0 again");
    }

    #[test]
    fn truncated_multichannel_wav_drops_the_partial_frame() {
        // A cut 6-channel file: the header claims 32 frames, the bytes hold 20 frames and a bit.
        let mut bytes = wav_with_channels(32, 6);
        let data_at = bytes.windows(4).position(|w| w == b"data").unwrap();
        let block = 6 * 2;
        bytes.truncate(data_at + 8 + 20 * block + 5);
        let fixed = rebuilt(&bytes).expect("the whole frames are rebuilt");
        let a = decode_wav(std::io::Cursor::new(fixed)).unwrap();
        assert_eq!(a.channels, 6);
        assert_eq!(
            a.frames(),
            20,
            "the partial frame is dropped, not misaligned"
        );
    }

    /// A 16-byte base `fmt ` body plus `extra` (WAVEFORMATEX/WAVEFORMATEXTENSIBLE tail).
    fn fmt_body(
        tag: u16,
        channels: u16,
        rate: u32,
        block: u16,
        bits: u16,
        extra: &[u8],
    ) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&tag.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        fmt.extend_from_slice(&block.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        fmt.extend_from_slice(extra);
        fmt
    }

    /// 40-byte WAVEFORMATEXTENSIBLE `fmt ` body with a PCM SubFormat GUID and `valid` bits.
    fn ext_pcm_fmt(bits: u16, valid: u16, block: u16) -> Vec<u8> {
        let mut extra = Vec::new();
        extra.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        extra.extend_from_slice(&valid.to_le_bytes());
        extra.extend_from_slice(&0u32.to_le_bytes()); // channel mask
        extra.extend_from_slice(&[
            1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
        ]);
        fmt_body(0xFFFE, 1, 8000, block, bits, &extra)
    }

    fn decode_bytes_wav(fmt: &[u8], data: &[u8]) -> Audio {
        let bytes = wav_with_fmt_data(fmt, data, data.len());
        read_audio_bytes(bytes, "wav").expect("WAV decodes")
    }

    #[test]
    fn non_byte_and_64_bit_pcm_wavs_decode_like_ffmpeg() {
        // 12-bit PCM in 2-byte samples: ffmpeg picks pcm_s16le and reads the raw container.
        let fmt12 = fmt_body(1, 1, 8000, 2, 12, &[]);
        let data12: Vec<u8> = [1000i16, -1000, 2000, -2000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let a = decode_bytes_wav(&fmt12, &data12);
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(got, vec![0x3cfa0000, 0xbcfa0000, 0x3d7a0000, 0xbd7a0000]);
        // 20-bit PCM in 3-byte samples: ffmpeg picks pcm_s24le (raw signed 24-bit container).
        let fmt20 = fmt_body(1, 1, 8000, 3, 20, &[]);
        let data20: Vec<u8> = [0u32, 1, 0x0F_FFFF, 0x08_0000]
            .iter()
            .flat_map(|v| v.to_le_bytes()[..3].to_vec())
            .collect();
        let a = decode_bytes_wav(&fmt20, &data20);
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(got, vec![0x0, 0x34000000, 0x3dfffff0, 0x3d800000]);
        // 64-bit signed PCM: ffmpeg picks pcm_s64le, normalised by 2^63.
        let fmt64 = fmt_body(1, 1, 8000, 8, 64, &[]);
        let data64: Vec<u8> = [1i64 << 40, -(1i64 << 40), 0, 1i64 << 62]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let a = decode_bytes_wav(&fmt64, &data64);
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(got, vec![0x34000000, 0xb4000000, 0x0, 0x3f000000]);
    }

    #[test]
    fn audition_24_0_float_wavs_decode_like_ffmpeg_pcm_f24le() {
        // Audition "24.0 float": PCM tag with 24 bits in a 4-byte frame. ffmpeg decodes it
        // as 32-bit floats scaled by 2^23 (pcm_f24le). Values and bits are ffmpeg 6.1.1's.
        let data: Vec<u8> = [f32::from_bits(0x40490fdb), -0.125, 8_388_607.5, 0.0]
            .iter()
            .flat_map(|f| f.to_le_bytes())
            .collect();
        let plain = wav_with_fmt_data(&fmt_body(1, 1, 8000, 4, 24, &[]), &data, data.len());
        let a = read_audio_bytes(plain.clone(), "wav").expect("Audition 24.0 float decodes");
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(got, vec![0x34c90fdb, 0xb2800000, 0x3f7fffff, 0x0]);
        // The file path takes the same rebuild branch through the header pre-check.
        let path = std::env::temp_dir().join(format!("gk-audio-f24le-{}.wav", std::process::id()));
        std::fs::write(&path, plain).unwrap();
        let from_file = read_wav(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(from_file.unwrap().samples, a.samples);
        // ffmpeg 6.1.1 selects the codec from wValidBitsPerSample: a 32-bit PCM container
        // with 24 valid bits also lands on pcm_f24le.
        let ext = wav_with_fmt_data(&ext_pcm_fmt(32, 24, 4), &data, data.len());
        let a = read_audio_bytes(ext, "wav").expect("extensible 24-in-32 decodes like ffmpeg");
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(got, vec![0x34c90fdb, 0xb2800000, 0x3f7fffff, 0x0]);
    }

    #[test]
    fn extensible_valid_bits_select_the_codec_like_ffmpeg() {
        // 16 valid bits in a 32-bit container: ffmpeg reads 2-byte pcm_s16le samples.
        let data16: Vec<u8> = [1000i16, -1000, 2000, -2000, 3000, -3000, 4000, -4000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let a = decode_bytes_wav(&ext_pcm_fmt(32, 16, 4), &data16);
        assert_eq!(a.samples.len(), 8);
        assert_eq!(a.samples[0].to_bits(), 0x3cfa0000);
        assert_eq!(a.samples[7].to_bits(), 0xbdfa0000);
        // 20 valid bits in a 24-bit container: reads 3-byte pcm_s24le samples.
        let data20: Vec<u8> = [0u32, 1, 0x7F_FFFF, 0x40_0000, 0x80_0000, 0xC0_0000]
            .iter()
            .flat_map(|v| v.to_le_bytes()[..3].to_vec())
            .collect();
        let a = decode_bytes_wav(&ext_pcm_fmt(24, 20, 4), &data20);
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(
            got,
            vec![0x0, 0x34000000, 0x3f7ffffe, 0x3f000000, 0xbf800000, 0xbf000000]
        );
        // validBitsPerSample 0 falls back to the container bits (32-bit signed PCM).
        let data32: Vec<u8> = [0i32, 1 << 20, -(1 << 20), 1 << 30, 1, -1, 2, -2]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let a = decode_bytes_wav(&ext_pcm_fmt(32, 0, 4), &data32);
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(
            got,
            vec![
                0x0, 0x3a000000, 0xba000000, 0x3f000000, 0x30000000, 0xb0000000, 0x30800000,
                0xb0800000
            ]
        );
    }

    fn riff_of(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut body = b"WAVE".to_vec();
        for chunk in chunks {
            body.extend_from_slice(chunk);
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    fn riff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        if body.len() & 1 == 1 {
            out.push(0);
        }
        out
    }

    #[test]
    fn duplicate_fmt_and_data_chunks_follow_ffmpeg() {
        // ffmpeg parses only the first `fmt ` and uses the last nonzero `data`.
        let fmt16 = fmt_body(1, 1, 8000, 2, 16, &[]);
        let fmt8 = fmt_body(1, 1, 16000, 1, 8, &[]);
        let data_a: Vec<u8> = [1000i16, -1000, 2000, -2000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let data_b: Vec<u8> = [3000i16, -3000, 4000, -4000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let first16 = riff_of(&[
            riff_chunk(b"fmt ", &fmt16),
            riff_chunk(b"fmt ", &fmt8),
            riff_chunk(b"data", &data_a),
        ]);
        let a = read_audio_bytes(first16.clone(), "wav").expect("duplicate fmt decodes");
        assert_eq!((a.sample_rate, a.channels, a.frames()), (8000, 1, 4));
        assert_eq!(
            a.samples,
            [1000i16, -1000, 2000, -2000]
                .iter()
                .map(|&s| s as f32 / 32768.0)
                .collect::<Vec<_>>()
        );
        // The disk path uses the same header scan.
        let path = std::env::temp_dir().join(format!("gk-audio-dupfmt-{}.wav", std::process::id()));
        std::fs::write(&path, &first16).unwrap();
        let from_file = read_wav(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(from_file.unwrap().samples, a.samples);
        // Reversed: first fmt is 8-bit 16 kHz, so the same data bytes are 8 u8 samples.
        let first8 = riff_of(&[
            riff_chunk(b"fmt ", &fmt8),
            riff_chunk(b"fmt ", &fmt16),
            riff_chunk(b"data", &data_a),
        ]);
        let a = read_audio_bytes(first8, "wav").expect("duplicate fmt reversed decodes");
        assert_eq!((a.sample_rate, a.frames()), (16000, 8));
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(
            got,
            vec![
                0x3f500000, 0xbf7a0000, 0xbf500000, 0x3f780000, 0x3f200000, 0xbf720000, 0xbf200000,
                0x3f700000
            ]
        );
        // Duplicate data: the later chunk wins (values are ffmpeg 6.1.1's).
        let dup_data = riff_of(&[
            riff_chunk(b"fmt ", &fmt16),
            riff_chunk(b"data", &data_a),
            riff_chunk(b"data", &data_b),
        ]);
        let a = read_audio_bytes(dup_data, "wav").expect("duplicate data decodes");
        assert_eq!(
            a.samples,
            [3000i16, -3000, 4000, -4000]
                .iter()
                .map(|&s| s as f32 / 32768.0)
                .collect::<Vec<_>>()
        );
        // data before fmt is still accepted by ffmpeg's seekable WAV demuxer.
        let data_first = riff_of(&[riff_chunk(b"data", &data_a), riff_chunk(b"fmt ", &fmt16)]);
        let a = read_audio_bytes(data_first, "wav").expect("data before fmt decodes");
        assert_eq!(a.frames(), 4);
    }

    #[test]
    fn zero_size_data_takes_the_rest_of_the_file_and_stops_scanning() {
        let fmt16 = fmt_body(1, 1, 8000, 2, 16, &[]);
        let data_a: Vec<u8> = [1000i16, -1000, 2000, -2000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let second = riff_chunk(b"data", &data_a);
        // A zero-size `data` chunk means "rest of file from body": the second chunk's header
        // and body are decoded as PCM samples (8 samples total), as ffmpeg 6.1.1 does.
        let bytes = riff_of(&[
            riff_chunk(b"fmt ", &fmt16),
            riff_chunk(b"data", &[]),
            second.clone(),
        ]);
        let a = read_audio_bytes(bytes, "wav").expect("zero-size data decodes the tail");
        assert_eq!(a.frames(), 8);
        let mut tail = second;
        tail.truncate(16);
        let want: Vec<f32> = tail
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect();
        assert_eq!(a.samples, want);
        // A zero-size `data` after a nonzero one overrides it with the empty tail.
        let zero_last = riff_of(&[
            riff_chunk(b"fmt ", &fmt16),
            riff_chunk(b"data", &data_a),
            riff_chunk(b"data", &[]),
        ]);
        let a = read_audio_bytes(zero_last, "wav").expect("empty tail is a zero-frame stream");
        assert_eq!(a.frames(), 0);
        // A lone zero-size data chunk is the same empty stream.
        let lone = riff_of(&[riff_chunk(b"fmt ", &fmt16), riff_chunk(b"data", &[])]);
        assert_eq!(read_audio_bytes(lone, "wav").unwrap().frames(), 0);
    }

    #[test]
    fn fmt14_defaults_to_8_bit_like_ffmpeg() {
        let fmt16 = fmt_body(1, 1, 8000, 2, 16, &[]);
        let fmt14 = &fmt16[..14];
        let data_a: Vec<u8> = [1000i16, -1000, 2000, -2000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let bytes = riff_of(&[riff_chunk(b"fmt ", fmt14), riff_chunk(b"data", &data_a)]);
        let a = read_audio_bytes(bytes, "wav").expect("fmt14 decodes as u8 like ffmpeg");
        assert_eq!((a.sample_rate, a.channels, a.frames()), (8000, 1, 8));
        let got: Vec<u32> = a.samples.iter().map(|s| s.to_bits()).collect();
        assert_eq!(
            got,
            vec![
                0x3f500000, 0xbf7a0000, 0xbf500000, 0x3f780000, 0x3f200000, 0xbf720000, 0xbf200000,
                0x3f700000
            ]
        );
    }
}

#[cfg(all(test, feature = "mp3-encode"))]
mod mp3_encode_tests {
    use super::*;

    fn tone(channels: u16, rate: u32, frames: usize) -> Audio {
        let mut samples = Vec::with_capacity(frames * channels as usize);
        for i in 0..frames {
            let v = (i as f32 * 0.05).sin() * 0.5;
            for _ in 0..channels {
                samples.push(v);
            }
        }
        Audio {
            samples,
            channels,
            sample_rate: rate,
        }
    }

    #[test]
    fn mono_and_stereo_encode_to_an_mp3_frame_stream() {
        for ch in [1u16, 2] {
            let bytes = encode_mp3(&tone(ch, 44100, 44100)).expect("encode");
            // An ID3v2 tag or an MPEG frame sync (0xFFEx) must start the stream.
            assert!(bytes.len() > 4000, "ch {ch}: {} bytes", bytes.len());
            let sync = bytes
                .windows(2)
                .any(|w| w[0] == 0xFF && (w[1] & 0xE0) == 0xE0);
            assert!(sync, "ch {ch}: no mpeg frame sync");
        }
    }

    #[test]
    fn info_tag_trims_the_gapless_lead_and_tail() {
        // The LAME Info tag carries the encoder delay and padding, so a decoder that honours it
        // (symphonia does, as ffmpeg does) returns the input length, not the padded stream length.
        let frames = 22050;
        let bytes = encode_mp3(&tone(1, 22050, frames)).expect("encode");
        let back =
            decode_symphonia(Box::new(std::io::Cursor::new(bytes)), Some("mp3")).expect("decode");
        assert_eq!(back.samples.len(), frames, "decoded frames");
    }

    #[test]
    fn mp3_output_rate_matches_ffmpeg_and_encodes_at_the_nearest_rate() {
        // ffmpeg 6.1.1 `-c:a libmp3lame -b:a 320k` output sample rates for these inputs.
        for (input, want) in [
            (4000u32, 8000u32),
            (7999, 8000),
            (9000, 8000),
            (10000, 11025),
            (11512, 11025),
            (11513, 12000),
            (12345, 12000),
            (14000, 16000),
            (18000, 16000),
            (22050, 22050),
            (23026, 24000),
            (28000, 32000),
            (34000, 32000),
            (37800, 32000),
            (40000, 44100),
            (44551, 44100),
            (48001, 48000),
            (96000, 48000),
        ] {
            assert_eq!(mp3_output_rate(input), want, "{input} Hz");
        }
        // End to end on an odd rate: 12345 frames at 12.345 kHz is one second, which must decode
        // as one second at 12 kHz, not 0.77 s at 16 kHz.
        let bytes = encode_mp3(&tone(1, 12345, 12345)).expect("encode");
        let back =
            decode_symphonia(Box::new(std::io::Cursor::new(bytes)), Some("mp3")).expect("decode");
        assert_eq!(back.sample_rate, 12000);
        let frames = back.samples.len() as i64;
        assert!(
            (frames - 12000).abs() <= 8,
            "decoded {frames} frames, want 12000"
        );
    }

    #[test]
    fn low_sample_rate_input_resamples_up_into_a_sized_buffer() {
        // Below the MP3 minimum of 8 kHz the MP3 is resampled up to 8 kHz, so the output has more
        // frames than the input: the output buffer must be sized for the expanded count. Input
        // below 16 Hz is resampled here because LAME 4.0's own resampler leaves a startup
        // transient (12 Hz -> 1.333 s for 1 s, 3 Hz 2 s -> 5.4 s); from 16 Hz up LAME resamples.
        for rate in [1u32, 2, 3, 7, 11, 15, 16, 100, 4000, 7000] {
            let second = tone(1, rate, rate as usize);
            let bytes = encode_mp3(&second).unwrap_or_else(|e| panic!("{rate} Hz: {e}"));
            let back = decode_symphonia(Box::new(std::io::Cursor::new(bytes)), Some("mp3"))
                .unwrap_or_else(|e| panic!("{rate} Hz decode: {e}"));
            assert_eq!(back.sample_rate, 8000, "{rate} Hz decodes at 8 kHz");
            let frames = back.samples.len();
            assert!(
                (frames as i64 - 8000).abs() <= 8,
                "{rate} Hz: decoded {frames} frames, want 8000"
            );
        }
        // A source whose expanded 8 kHz stream crosses the 441000-frame encode chunk boundary
        // still decodes to the full expanded length (60 s at 1 Hz = 480000 frames): the
        // resample is streamed per chunk, not held as one expanded buffer.
        let bytes = encode_mp3(&tone(1, 1, 60)).expect("encode 1 Hz 60 s");
        let back = decode_symphonia(Box::new(std::io::Cursor::new(bytes)), Some("mp3"))
            .expect("decode 1 Hz 60 s");
        let frames = back.samples.len();
        assert!(
            (frames as i64 - 480_000).abs() <= 8,
            "1 Hz 60 s: decoded {frames} frames, want 480000"
        );
    }

    #[test]
    fn multichannel_encodes_to_a_stereo_mp3() {
        // libmp3lame takes mono and stereo only; like the Python export (ffmpeg), >2 channels are
        // downmixed, so a 6-channel input decodes as a 2-channel stream.
        for ch in [3u16, 4, 5, 6] {
            let bytes = encode_mp3(&tone(ch, 44100, 22050)).expect("encode");
            let back = decode_symphonia(Box::new(std::io::Cursor::new(bytes)), Some("mp3"))
                .expect("decode");
            assert_eq!(back.channels, 2, "ch {ch}");
            assert_eq!(back.samples.len() / 2, 22050, "ch {ch} frames");
        }
    }

    #[test]
    fn downmix_uses_ffmpeg_gains_and_drops_lfe() {
        // Per-input stereo gains measured with ffmpeg -ac 2 (see mp3_stereo_downmix).
        // Stereo output of one frame with a unit signal on input channel `idx`.
        let unit = |ch: usize, idx: usize| {
            let mut f = vec![0.0f32; ch];
            f[idx] = 1.0;
            mp3_stereo_downmix(&f, ch)
        };
        let close = |a: f32, b: f32| (a - b).abs() < 2e-4;
        // 3ch FL FR LFE: FL and FR unity, LFE dropped.
        assert!(close(unit(3, 0)[0], 1.0) && close(unit(3, 1)[1], 1.0));
        assert!(
            unit(3, 2).iter().all(|&x| x == 0.0),
            "3ch LFE is not a 3ch role"
        );
        // 4ch FL FR FC BC: FL 0.4531, FC 0.3203 to both, BC 0.2265 to both.
        assert!(close(unit(4, 0)[0], 0.4531) && unit(4, 0)[1] == 0.0);
        assert!(close(unit(4, 2)[0], 0.3203) && close(unit(4, 2)[1], 0.3203));
        assert!(close(unit(4, 3)[0], 0.2265) && close(unit(4, 3)[1], 0.2265));
        // 5ch FL FR FC BL BR: FL 0.4142, FC 0.2929 to both, BL to L, BR to R.
        assert!(close(unit(5, 0)[0], 0.4142));
        assert!(close(unit(5, 2)[0], 0.2929) && close(unit(5, 2)[1], 0.2929));
        assert!(close(unit(5, 3)[0], 0.2929) && unit(5, 3)[1] == 0.0);
        assert!(close(unit(5, 4)[1], 0.2929) && unit(5, 4)[0] == 0.0);
        // 6ch: the 5ch gains with LFE (index 3) dropped.
        assert!(unit(6, 3).iter().all(|&x| x == 0.0), "6ch LFE dropped");
        assert!(close(unit(6, 0)[0], 0.4142) && close(unit(6, 4)[0], 0.2929));
    }
}

#[cfg(test)]
mod empty_file_tests {
    use super::*;

    #[test]
    fn empty_wav_says_the_file_is_empty() {
        let dir = std::env::temp_dir().join(format!("gk-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("empty.wav");
        std::fs::write(&path, b"").unwrap();
        let err = read_source(&path).expect_err("empty file must fail");
        let text = err.plain();
        assert!(text.contains("empty (0 bytes)"), "got: {text}");
        assert!(!text.contains("enough bytes"), "got: {text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_source_file_over_the_file_limit_is_refused_before_decoding() {
        let dir = std::env::temp_dir().join(format!("gk-huge-source-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("huge.mp3");
        let file = std::fs::File::create(&path).unwrap();
        let too_big = MAX_SOURCE_BYTES + 1;
        file.set_len(too_big).unwrap();
        drop(file);
        let text = read_source(&path)
            .expect_err("a file over the byte limit is refused")
            .plain();
        assert!(
            text.contains("too large")
                && text.contains(&too_big.to_string())
                && text.contains(&MAX_SOURCE_BYTES.to_string())
                && text.contains("file limit"),
            "got: {text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_source_is_refused_instead_of_hanging_when_it_is_reopened() {
        let dir = std::env::temp_dir().join(format!("gk-fifo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pipe.wav");
        let status = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo must run");
        assert!(status.success(), "mkfifo failed: {status:?}");
        let text = read_source(&path)
            .expect_err("a pipe is not a regular file")
            .plain();
        assert!(
            text.contains("not a regular file") && text.contains("pipe"),
            "got: {text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_or_unknown_extension_names_the_accepted_ones() {
        let dir = std::env::temp_dir().join(format!("gk-ext-msg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let noext = dir.join("song");
        std::fs::write(&noext, b"not audio").unwrap();
        let text = read_source(&noext)
            .expect_err("no extension must fail")
            .plain();
        assert!(
            text.contains("no extension") && text.contains(".wav") && text.contains(".webm"),
            "got: {text}"
        );
        let unknown = dir.join("song.xyz");
        std::fs::write(&unknown, b"not audio").unwrap();
        let text = read_source(&unknown)
            .expect_err("unknown extension must fail")
            .plain();
        assert!(
            text.contains("source extension 'xyz' is not supported")
                && text.contains(".wav")
                && text.contains(".webm"),
            "got: {text}"
        );
        let text = read_audio_bytes(b"not audio".to_vec(), "")
            .expect_err("bytes with no extension must fail")
            .plain();
        assert!(text.contains("no extension"), "got: {text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn whitespace_around_an_extension_still_chooses_the_decoder() {
        // A literal source name may end in whitespace (`"song.wav "`); the visible extension
        // still picks WAV for bytes and for a file. One 16-bit mono 22050 Hz sample.
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&38u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&22050u32.to_le_bytes());
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&2u32.to_le_bytes());
        wav.extend_from_slice(&0i16.to_le_bytes());
        for ext in ["wav ", " WAV\t"] {
            let audio = read_audio_bytes(wav.clone(), ext)
                .unwrap_or_else(|e| panic!("bytes with extension {ext:?}: {}", e.plain()));
            assert_eq!(
                (audio.frames(), audio.channels, audio.sample_rate),
                (1, 1, 22050)
            );
        }
    }

    #[test]
    fn a_known_extension_with_wrong_content_names_that_extension_and_the_mismatch() {
        let dir = std::env::temp_dir().join(format!("gk-mismatch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("noise.wav");
        std::fs::write(
            &wav,
            [
                b"RIFF".as_slice(),
                &32u32.to_le_bytes(),
                b"WAVEfmt ",
                &16u32.to_le_bytes(),
                &1u16.to_le_bytes(),
                &1u16.to_le_bytes(),
                &8000u32.to_le_bytes(),
                &16000u32.to_le_bytes(),
                &2u16.to_le_bytes(),
                &16u16.to_le_bytes(),
                b"data",
                &0u32.to_le_bytes(),
            ]
            .concat(),
        )
        .unwrap();
        let renamed = dir.join("noise.mp3");
        std::fs::rename(&wav, &renamed).unwrap();
        let text = read_source(&renamed)
            .expect_err("WAV bytes named .mp3 must fail")
            .plain();
        assert!(
            text.contains("not a readable .mp3 file")
                && text.contains("content is not .mp3")
                && text.contains("extension"),
            "got: {text}"
        );
        let wav = dir.join("song.wav");
        std::fs::write(&wav, b"plain text, not audio").unwrap();
        let text = read_source(&wav)
            .expect_err("text named .wav must fail")
            .plain();
        assert!(text.contains("content is not WAV audio"), "got: {text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn truncated_wav_is_not_called_enough_bytes() {
        let dir = std::env::temp_dir().join(format!("gk-trunc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("short.wav");
        std::fs::write(&path, b"RIFF\x10\0\0\0WAVEfmt ").unwrap();
        let err = read_source(&path).expect_err("truncated file must fail");
        let text = err.plain();
        assert!(
            text.contains("truncated") && !text.contains("enough bytes"),
            "got: {text}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod ogg_opus_tests {
    use super::*;

    #[test]
    fn opus_and_oga_extensions_decode_the_same_ogg_opus_file() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/reference/decode/opus_trim.ogg");
        let data = std::fs::read(&fixture).expect("read the Ogg Opus fixture");
        let expected = read_ogg(&fixture).expect("the .ogg fixture decodes");
        let dir = std::env::temp_dir().join(format!("gk-opus-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["take.opus", "take.oga", "take.OPUS"] {
            let path = dir.join(name);
            std::fs::write(&path, &data).unwrap();
            let got = read_source(&path).expect("an Opus-extension source decodes");
            assert_eq!(got.samples, expected.samples, "{name}");
            assert_eq!(got.sample_rate, expected.sample_rate, "{name}");
        }
        for ext in ["opus", "OGA"] {
            let got = read_audio_bytes(data.clone(), ext).expect("bytes decode");
            assert_eq!(got.samples, expected.samples, "{ext}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    fn ogg_page(granule: i64, body: &[u8]) -> Vec<u8> {
        assert!(body.len() <= 255);
        let mut p = Vec::with_capacity(27 + body.len());
        p.extend_from_slice(b"OggS");
        p.push(0); // version
        p.push(0); // header type
        p.extend_from_slice(&granule.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // serial
        p.extend_from_slice(&0u32.to_le_bytes()); // sequence
        p.extend_from_slice(&0u32.to_le_bytes()); // crc
        p.push(1); // one segment
        p.push(body.len() as u8);
        p.extend_from_slice(body);
        p
    }

    fn opus_head(pre_skip: u16) -> Vec<u8> {
        let mut h = b"OpusHead".to_vec();
        h.push(1); // version
        h.push(1); // channels
        h.extend_from_slice(&pre_skip.to_le_bytes());
        h.extend_from_slice(&48000u32.to_le_bytes());
        h.extend_from_slice(&[0, 0, 0]); // gain, mapping family
        h
    }

    #[test]
    fn chained_ogg_links_decode_and_trim_per_link() {
        for name in ["F1.ogg", "opus_trim.ogg"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/reference/decode")
                .join(name);
            let data = std::fs::read(&path).expect("read the Ogg fixture");
            let single = read_ogg(&path).expect("single link decodes");
            assert!(!single.samples.is_empty(), "{name}");
            let mut chained = data.clone();
            chained.extend_from_slice(&data);
            assert_eq!(ogg_chain_links(&chained).len(), 2, "{name}");
            let got = read_audio_bytes(chained, "ogg").expect("chained links decode");
            let mut expected = single.samples.clone();
            expected.extend_from_slice(&single.samples);
            assert_eq!(got.samples, expected, "{name}");
            assert_eq!(got.channels, single.channels, "{name}");
            assert_eq!(got.sample_rate, single.sample_rate, "{name}");
        }
    }

    #[test]
    fn chained_ogg_links_with_different_formats_are_refused() {
        // F1.ogg is 22050 Hz mono, opus_trim.ogg is 48000 Hz mono. ffmpeg 6.1.1 keeps only the
        // first link here (logs "failed to create or replace stream", 70560 samples); for Vorbis
        // links whose rate or channel count differ it resamples/downmixes to the first stream
        // (44100 Hz mono + 22050 Hz stereo decodes to 89284 mono frames at 44100 Hz). Resampling
        // was dropped (owner 2026-12-07), so gk refuses the mismatch instead of joining wrong
        // rates.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode");
        let mut chained = std::fs::read(dir.join("F1.ogg")).expect("read F1.ogg");
        chained.extend_from_slice(&std::fs::read(dir.join("opus_trim.ogg")).expect("read opus"));
        let err =
            read_audio_bytes(chained, "ogg").expect_err("differing link formats must be refused");
        assert!(
            err.to_string()
                .contains("chained Ogg streams differ in format"),
            "{err}"
        );
    }

    #[test]
    fn a_cut_later_chained_ogg_link_keeps_the_complete_earlier_links() {
        // A download cut inside the second link of a chained Ogg file: ffmpeg 6.1.1 decodes
        // the complete first link and drops a second link that has no complete audio page
        // (F1.ogg cut at half decodes 0 frames alone). gk used to fail the whole file.
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.ogg");
        let data = std::fs::read(&path).expect("read F1.ogg");
        let single = read_audio_bytes(data.clone(), "ogg").expect("single link");
        let mut chained = data.clone();
        chained.extend_from_slice(&data[..data.len() / 2]);
        let got = read_audio_bytes(chained, "ogg").expect("earlier link kept");
        assert_eq!(got.samples, single.samples);
        assert_eq!(
            (got.channels, got.sample_rate),
            (single.channels, single.sample_rate)
        );
        // A later link cut after complete audio pages still contributes those pages.
        let cut = data.len() * 9 / 10;
        let partial = read_audio_bytes(data[..cut].to_vec(), "ogg").expect("cut alone");
        let mut chained = data.clone();
        chained.extend_from_slice(&data[..cut]);
        let got = read_audio_bytes(chained, "ogg").expect("earlier links plus partial link");
        let mut expected = single.samples;
        expected.extend_from_slice(&partial.samples);
        assert_eq!(got.samples, expected);
    }

    #[test]
    fn ogg_opus_granule_stops_at_eos_page() {
        // A trailing empty page after the EOS page (granule 0, same serial) must not reset the
        // final granule: ffmpeg decodes the full stream, gk used to trim to 0 samples.
        let mut data = ogg_page(0, &opus_head(2));
        data.extend(ogg_page(0, b"packet"));
        let mut eos = ogg_page(8, b"packet");
        eos[5] = 0x04;
        data.extend(eos);
        data.extend(ogg_page(0, b""));
        assert_eq!(ogg_last_granule(&data), Some(8));
        let mut audio = Audio {
            samples: (0..20).map(|i| i as f32).collect(),
            channels: 2,
            sample_rate: 48000,
        };
        trim_ogg_opus(&data, &mut audio);
        assert_eq!(
            audio.samples,
            (4..16).map(|i| i as f32).collect::<Vec<f32>>()
        );
    }

    #[test]
    fn ogg_opus_trims_preskip_and_last_granule() {
        let mut data = ogg_page(0, &opus_head(2));
        data.extend(ogg_page(0, b"packet"));
        data.extend(ogg_page(8, b"packet"));
        assert_eq!(ogg_last_granule(&data), Some(8));
        // 10 decoded frames of 2 channels: the OpusHead pre-skip drops the first 2 and the last
        // granule (8 frames, pre-skip included) drops the tail padding beyond frame 8.
        let mut audio = Audio {
            samples: (0..20).map(|i| i as f32).collect(),
            channels: 2,
            sample_rate: 48000,
        };
        trim_ogg_opus(&data, &mut audio);
        assert_eq!(
            audio.samples,
            (4..16).map(|i| i as f32).collect::<Vec<f32>>()
        );
    }

    fn id3_tag(size: usize, flags: u8) -> Vec<u8> {
        let mut t = b"ID3".to_vec();
        t.extend_from_slice(&[3, 0, flags]);
        t.extend_from_slice(&[
            ((size >> 21) & 0x7f) as u8,
            ((size >> 14) & 0x7f) as u8,
            ((size >> 7) & 0x7f) as u8,
            (size & 0x7f) as u8,
        ]);
        t.extend(vec![0u8; size]);
        t
    }

    #[test]
    fn ogg_opus_preskip_is_clamped_to_24000_like_ffmpeg() {
        // ffmpeg 6.1.1 on opus_trim.ogg with patched OpusHead pre-skip: 24000/24001/48000/65535
        // all leave 312 samples, while WebM/Matroska keeps the full pre-skip.
        let mut data = ogg_page(0, &opus_head(65535));
        data.extend(ogg_page(0, b"packet"));
        data.extend(ogg_page(30000, b"packet"));
        assert_eq!(ogg_last_granule(&data), Some(30000));
        let mut audio = Audio {
            samples: (0..24005).map(|i| i as f32).collect(),
            channels: 1,
            sample_rate: 48000,
        };
        trim_ogg_opus(&data, &mut audio);
        assert_eq!(
            audio.samples,
            (24000..24005).map(|i| i as f32).collect::<Vec<f32>>()
        );
    }

    #[test]
    fn id3_prefixed_ogg_opus_still_trims_preskip_and_granule() {
        let mut data = id3_tag(4, 0);
        data.extend(ogg_page(0, &opus_head(2)));
        data.extend(ogg_page(0, b"packet"));
        data.extend(ogg_page(8, b"packet"));
        assert_eq!(ogg_last_granule(&data), Some(8));
        let mut audio = Audio {
            samples: (0..20).map(|i| i as f32).collect(),
            channels: 2,
            sample_rate: 48000,
        };
        trim_ogg_opus(&data, &mut audio);
        assert_eq!(
            audio.samples,
            (4..16).map(|i| i as f32).collect::<Vec<f32>>()
        );

        // A chained file behind a leading ID3v2 tag still splits at the second BOS page.
        let mut chained = id3_tag(4, 0);
        chained.extend(ogg_page(0, &opus_head(0)));
        chained.extend(ogg_page(4, b"packet"));
        let mut second = ogg_page(0, &opus_head(0));
        second[5] = 0x02; // BOS
        chained.extend(second.clone());
        chained.extend(ogg_page(4, b"packet"));
        assert_eq!(ogg_chain_links(&chained).len(), 2);

        // Tags before each concatenated link stay with their link: both links are found and
        // each range starts at its own tag, so the Opus trim helpers still see its first page.
        let mut both = id3_tag(4, 0);
        both.extend(ogg_page(0, &opus_head(0)));
        both.extend(ogg_page(4, b"packet"));
        let tag2_at = both.len();
        both.extend(id3_tag(4, 0));
        both.extend(second.clone());
        both.extend(ogg_page(4, b"packet"));
        let ranges = ogg_chain_links(&both);
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0], 0..tag2_at);
        assert_eq!(ranges[1].start, tag2_at);
        assert_eq!(ogg_chain_links(&both[ranges[1].clone()]).len(), 1);
    }

    #[test]
    fn a_vorbis_comment_containing_opus_head_is_not_trimmed() {
        // The bytes "OpusHead" in a Vorbis comment (or any later page) are not the Opus
        // identification header; only a first page starting with it enables Opus trimming.
        let mut data = ogg_page(0, b"\x01vorbis fake first page");
        let mut comment = b"xxOpusHead".to_vec();
        comment.extend_from_slice(&3u16.to_le_bytes());
        data.extend(ogg_page(10, &comment));
        let mut audio = Audio {
            samples: (0..10).map(|i| i as f32).collect(),
            channels: 1,
            sample_rate: 48000,
        };
        trim_ogg_opus(&data, &mut audio);
        assert_eq!(
            audio.samples,
            (0..10).map(|i| i as f32).collect::<Vec<f32>>()
        );
    }

    fn ebml(id: &[u8], body: &[u8]) -> Vec<u8> {
        assert!(body.len() < 0x40);
        let mut out = id.to_vec();
        out.push(0x80 | body.len() as u8);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn webm_opus_preskip_comes_from_the_audio_tracks_codec_private() {
        let track_entry = ebml(
            &[0xae],
            &[
                ebml(&[0x83], &[2]), // TrackType audio
                ebml(&[0x86], b"A_OPUS"),
                ebml(&[0x63, 0xa2], &opus_head(312)),
            ]
            .concat(),
        );
        let tracks = ebml(&[0x16, 0x54, 0xae, 0x6b], &track_entry);
        // Metadata written before Tracks must not be mistaken for the CodecPrivate header.
        let tags = ebml(&[0x12, 0x54, 0xc3, 0x67], b"OpusHead\xff\xff");
        let segment = ebml(&[0x18, 0x53, 0x80, 0x67], &[tags, tracks].concat());
        assert_eq!(webm_opus_head_pre_skip(&segment), Some(312));

        let vorbis_entry = ebml(
            &[0xae],
            &[
                ebml(&[0x83], &[2]),
                ebml(&[0x86], b"A_VORBIS"),
                ebml(&[0x63, 0xa2], b"\x03vorbis"),
            ]
            .concat(),
        );
        let vorbis_tracks = ebml(&[0x16, 0x54, 0xae, 0x6b], &vorbis_entry);
        let mut vorbis = ebml(&[0x12, 0x54, 0xc3, 0x67], b"TITLE=OpusHead");
        vorbis.extend(vorbis_tracks);
        let vorbis_segment = ebml(&[0x18, 0x53, 0x80, 0x67], &vorbis);
        assert_eq!(webm_opus_head_pre_skip(&vorbis_segment), None);
    }

    #[test]
    fn multiplexed_ogg_selects_most_channel_audio_stream_like_ffmpeg() {
        fn page(granule: u64, serial: u32, bos: bool, body: &[u8]) -> Vec<u8> {
            let mut p = Vec::new();
            p.extend_from_slice(b"OggS");
            p.push(0);
            p.push(if bos { 2 } else { 0 });
            p.extend_from_slice(&granule.to_le_bytes());
            p.extend_from_slice(&serial.to_le_bytes());
            p.extend_from_slice(&0u32.to_le_bytes());
            p.extend_from_slice(&0u32.to_le_bytes());
            p.push(1);
            p.push(body.len() as u8);
            p.extend_from_slice(body);
            p
        }
        fn vorbis_head(channels: u8) -> Vec<u8> {
            let mut h = b"\x01vorbis".to_vec();
            h.extend_from_slice(&[0, 0, 0, 0]);
            h.push(channels);
            h
        }
        let mut data = page(0, 1, true, &vorbis_head(1));
        data.extend(page(0, 2, true, &vorbis_head(2)));
        data.extend(page(10, 1, false, b"mono data"));
        data.extend(page(20, 2, false, b"stereo data"));
        let selected = ogg_select_audio_stream(&data);
        assert!(selected.starts_with(b"OggS"));
        let serial = u32::from_le_bytes(selected[14..18].try_into().unwrap());
        assert_eq!(serial, 2);
        assert!(selected.windows(11).any(|w| w == b"stereo data"));
        assert!(!selected.windows(9).any(|w| w == b"mono data"));
    }

    #[test]
    fn webm_default_audio_track_follows_flag_default_and_channels() {
        fn e(id: &[u8], body: &[u8]) -> Vec<u8> {
            let mut out = id.to_vec();
            if body.len() < 0x7f {
                out.push(0x80 | body.len() as u8);
            } else {
                let len = body.len() as u16;
                out.push(0x40 | (len >> 8) as u8);
                out.push((len & 0xff) as u8);
            }
            out.extend_from_slice(body);
            out
        }
        fn track(
            number: u8,
            channels: u8,
            flag_default: Option<u8>,
            opus_pre_skip: u16,
        ) -> Vec<u8> {
            let mut parts = vec![
                e(&[0xd7], &[number]),
                e(&[0x83], &[2]),
                e(&[0x86], b"A_OPUS"),
                e(&[0x63, 0xa2], &opus_head(opus_pre_skip)),
                e(&[0xe1], &e(&[0x9f], &[channels])),
            ];
            if let Some(flag) = flag_default {
                parts.push(e(&[0x88], &[flag]));
            }
            e(&[0xae], &parts.concat())
        }
        fn block(number: u8) -> Vec<u8> {
            e(&[0xa3], &[0x80 | number, 0, 0, 0, 0xfc])
        }
        fn webm(entries: &[Vec<u8>], blocks: &[Vec<u8>]) -> Vec<u8> {
            let tracks = e(&[0x16, 0x54, 0xae, 0x6b], &entries.concat());
            let cluster = e(&[0x1f, 0x43, 0xb6, 0x75], &blocks.concat());
            e(&[0x18, 0x53, 0x80, 0x67], &[tracks, cluster].concat())
        }
        // Mono first (FlagDefault 1) beats disabled stereo.
        let mono_default = webm(
            &[track(1, 1, Some(1), 100), track(2, 2, Some(0), 200)],
            &[block(1), block(2)],
        );
        let picked = webm_default_audio_track(&mono_default).unwrap();
        assert_eq!((picked.number, picked.pre_skip), (1, Some(100)));
        // Both default -> stereo wins; neither default -> stereo wins; absent FlagDefault = 1.
        let both = webm(
            &[track(1, 1, Some(1), 0), track(2, 2, Some(1), 0)],
            &[block(1), block(2)],
        );
        assert_eq!(webm_default_audio_track(&both).unwrap().number, 2);
        let neither = webm(
            &[track(1, 1, Some(0), 0), track(2, 2, Some(0), 0)],
            &[block(1), block(2)],
        );
        assert_eq!(webm_default_audio_track(&neither).unwrap().number, 2);
        // A track with no blocks loses to one with blocks despite more channels/default.
        let empty = webm(
            &[track(1, 1, None, 0), track(2, 2, Some(1), 0)],
            &[block(1)],
        );
        assert_eq!(webm_default_audio_track(&empty).unwrap().number, 1);
    }

    #[test]
    fn ogg_vorbis_and_truncated_opus_are_not_over_trimmed() {
        let vorbis = ogg_page(10, b"vorbis packet without opus head");
        let mut audio = Audio {
            samples: (0..10).map(|i| i as f32).collect(),
            channels: 1,
            sample_rate: 48000,
        };
        trim_ogg_opus(&vorbis, &mut audio);
        assert_eq!(
            audio.samples,
            (0..10).map(|i| i as f32).collect::<Vec<f32>>()
        );

        // A cut file whose last granule claims more than was decoded keeps every decoded frame
        // after the pre-skip instead of clamping to nothing.
        let mut data = ogg_page(0, &opus_head(2));
        data.extend(ogg_page(1000, b"packet"));
        let mut audio = Audio {
            samples: (0..10).map(|i| i as f32).collect(),
            channels: 1,
            sample_rate: 48000,
        };
        trim_ogg_opus(&data, &mut audio);
        assert_eq!(
            audio.samples,
            (2..10).map(|i| i as f32).collect::<Vec<f32>>()
        );
    }
}

#[cfg(test)]
mod aac_tests {
    use super::*;

    #[test]
    fn aac_extension_decodes_adts_aac_from_path_and_bytes() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.aac");
        let data = std::fs::read(&fixture).expect("read the ADTS AAC fixture");
        let expected = read_aac(&fixture).expect("the .aac fixture decodes");
        assert_eq!(expected.sample_rate, 22050);
        assert_eq!(expected.channels, 1);
        // 70 AAC frames of 1024 samples; ffmpeg decodes the same ADTS file to 71680 frames (ADTS
        // carries no encoder-delay metadata to trim, unlike M4A's edit list).
        assert_eq!(expected.samples.len(), 71680);
        assert_eq!(
            read_source(&fixture)
                .expect("read_source dispatches .aac")
                .samples,
            expected.samples
        );
        let dir = std::env::temp_dir().join(format!("gk-aac-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let upper = dir.join("take.AAC");
        std::fs::write(&upper, &data).unwrap();
        assert_eq!(
            read_source(&upper).expect(".AAC decodes").samples,
            expected.samples
        );
        for ext in ["aac", "AAC"] {
            let got = read_audio_bytes(data.clone(), ext).expect("AAC bytes decode");
            assert_eq!(got.samples.len(), expected.samples.len(), "{ext}");
            assert_eq!(got.samples, expected.samples, "{ext}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod m4a_edit_list_tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn hdlr(kind: &[u8; 4]) -> Vec<u8> {
        let mut body = vec![0u8; 8];
        body.extend_from_slice(kind);
        body.extend_from_slice(&[0u8; 12]);
        bx(b"hdlr", &body)
    }

    fn trak(handler: &[u8; 4], elst: Option<(u8, Vec<(u32, i64)>)>) -> Vec<u8> {
        let mut parts = vec![bx(b"mdia", &hdlr(handler))];
        if let Some((version, entries)) = elst {
            let mut body = vec![version, 0, 0, 0];
            body.extend_from_slice(&(entries.len() as u32).to_be_bytes());
            for (dur, media_time) in entries {
                if version == 1 {
                    body.extend_from_slice(&(u64::from(dur)).to_be_bytes());
                    body.extend_from_slice(&media_time.to_be_bytes());
                } else {
                    body.extend_from_slice(&dur.to_be_bytes());
                    body.extend_from_slice(&(media_time as i32).to_be_bytes());
                }
                body.extend_from_slice(&1i16.to_be_bytes());
                body.extend_from_slice(&0i16.to_be_bytes());
            }
            parts.push(bx(b"edts", &bx(b"elst", &body)));
        }
        bx(b"trak", &parts.concat())
    }

    fn file(traks: &[Vec<u8>]) -> Vec<u8> {
        bx(b"moov", &traks.concat())
    }

    fn tkhd(id: u32) -> Vec<u8> {
        let mut body = vec![0u8; 12];
        body.extend_from_slice(&id.to_be_bytes());
        body.extend_from_slice(&[0u8; 60]);
        bx(b"tkhd", &body)
    }

    fn stsd(channels: u16) -> Vec<u8> {
        let mut entry = vec![0u8; 28];
        entry[16..18].copy_from_slice(&channels.to_be_bytes());
        let mut body = vec![0u8; 8];
        body.extend_from_slice(&bx(b"mp4a", &entry));
        bx(b"stsd", &body)
    }

    fn stsz(samples: u32) -> Vec<u8> {
        let mut body = vec![0u8; 12];
        body[8..12].copy_from_slice(&samples.to_be_bytes());
        bx(b"stsz", &body)
    }

    fn tkhd_flags(id: u32, flags: u32) -> Vec<u8> {
        let mut body = vec![0u8; 12];
        body[1..4].copy_from_slice(&flags.to_be_bytes()[1..]);
        body.extend_from_slice(&id.to_be_bytes());
        body.extend_from_slice(&[0u8; 60]);
        bx(b"tkhd", &body)
    }

    fn track_full(id: u32, channels: u16, flags: u32, samples: u32) -> Vec<u8> {
        let mdia = [
            hdlr(b"soun"),
            bx(
                b"minf",
                &bx(b"stbl", &[stsd(channels), stsz(samples)].concat()),
            ),
        ];
        bx(
            b"trak",
            &[tkhd_flags(id, flags), bx(b"mdia", &mdia.concat())].concat(),
        )
    }

    fn elst_box(version: u8, entries: &[(u32, i64)]) -> Vec<u8> {
        let mut body = vec![version, 0, 0, 0];
        body.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for &(dur, media_time) in entries {
            if version == 1 {
                body.extend_from_slice(&u64::from(dur).to_be_bytes());
                body.extend_from_slice(&media_time.to_be_bytes());
            } else {
                body.extend_from_slice(&dur.to_be_bytes());
                body.extend_from_slice(&(media_time as i32).to_be_bytes());
            }
            body.extend_from_slice(&1i16.to_be_bytes());
            body.extend_from_slice(&0i16.to_be_bytes());
        }
        bx(b"edts", &bx(b"elst", &body))
    }

    fn track_with_id(
        id: u32,
        handler: &[u8; 4],
        channels: Option<u16>,
        elst: Option<Vec<u8>>,
    ) -> Vec<u8> {
        let mut mdia = vec![hdlr(handler)];
        if let Some(ch) = channels {
            mdia.push(bx(b"minf", &bx(b"stbl", &stsd(ch))));
        }
        let mut parts = vec![tkhd(id), bx(b"mdia", &mdia.concat())];
        if let Some(e) = elst {
            parts.push(e);
        }
        bx(b"trak", &parts.concat())
    }

    #[test]
    fn default_audio_track_is_the_one_with_the_most_channels_like_ffmpeg() {
        let bytes = file(&[
            track_with_id(1, b"vide", None, Some(elst_box(0, &[(3000, 0)]))),
            track_with_id(2, b"soun", Some(1), Some(elst_box(0, &[(3000, 1024)]))),
            track_with_id(3, b"soun", Some(2), Some(elst_box(0, &[(3000, 2048)]))),
        ]);
        assert_eq!(mp4_default_audio_track_id(&bytes), Some(3));
        assert_eq!(
            mp4_edits_for_track(&bytes, Some(3)).unwrap()[0].media_time,
            2048
        );
        assert_eq!(mp4_edits(&bytes).unwrap()[0].media_time, 1024);
        // Ties go to the first audio track; six channels beats two in either order.
        let tie = file(&[
            track_with_id(4, b"soun", Some(2), Some(elst_box(0, &[(3000, 111)]))),
            track_with_id(5, b"soun", Some(2), Some(elst_box(0, &[(3000, 222)]))),
        ]);
        assert_eq!(mp4_default_audio_track_id(&tie), Some(4));
        let six_second = file(&[
            track_with_id(6, b"soun", Some(2), None),
            track_with_id(7, b"soun", Some(6), None),
        ]);
        assert_eq!(mp4_default_audio_track_id(&six_second), Some(7));
        let six_first = file(&[
            track_with_id(8, b"soun", Some(6), None),
            track_with_id(9, b"soun", Some(2), None),
        ]);
        assert_eq!(mp4_default_audio_track_id(&six_first), Some(8));
        // A selected track without an edit list does not inherit the other track's elst.
        let no_edits = file(&[
            track_with_id(10, b"soun", Some(1), Some(elst_box(0, &[(3000, 1024)]))),
            track_with_id(11, b"soun", Some(2), None),
        ]);
        assert_eq!(mp4_default_audio_track_id(&no_edits), Some(11));
        assert!(mp4_edits_for_track(&no_edits, Some(11)).is_none());
        assert!(mp4_edits_for_track(&no_edits, Some(10)).is_some());
        // ffmpeg prefers a tkhd-enabled (AV_DISPOSITION_DEFAULT) track over one with more
        // channels, in either order; when both or neither are enabled, channels decide.
        let enabled_mono_first = file(&[track_full(12, 1, 3, 10), track_full(13, 2, 2, 10)]);
        assert_eq!(mp4_default_audio_track_id(&enabled_mono_first), Some(12));
        let enabled_mono_second = file(&[track_full(14, 2, 2, 10), track_full(15, 1, 3, 10)]);
        assert_eq!(mp4_default_audio_track_id(&enabled_mono_second), Some(15));
        let both_enabled = file(&[track_full(16, 1, 3, 10), track_full(17, 2, 3, 10)]);
        assert_eq!(mp4_default_audio_track_id(&both_enabled), Some(17));
        let neither_enabled = file(&[track_full(18, 1, 2, 10), track_full(19, 2, 2, 10)]);
        assert_eq!(mp4_default_audio_track_id(&neither_enabled), Some(19));
        // A track with no samples gets no NEW_PACKETS bonus, so a non-empty mono track beats
        // an empty enabled stereo track.
        let empty_stereo = file(&[track_full(20, 2, 3, 0), track_full(21, 1, 2, 10)]);
        assert_eq!(mp4_default_audio_track_id(&empty_stereo), Some(21));
    }

    /// Copy `trak` with a new `tkhd` track_ID, every `stsd` sample entry set to `channels`,
    /// and its `edts` removed (so the duplicated track has no edit list).
    fn retrack(trak: &[u8], id: u32, channels: u16) -> Vec<u8> {
        let mut out = Vec::new();
        for (kind, body) in mp4_boxes(trak) {
            match &kind {
                b"tkhd" => {
                    let mut b = body.to_vec();
                    let at = if b.first() == Some(&1) { 20 } else { 12 };
                    b[at..at + 4].copy_from_slice(&id.to_be_bytes());
                    out.extend_from_slice(&bx(b"tkhd", &b));
                }
                b"edts" => {}
                b"mdia" => {
                    let mut md = Vec::new();
                    for (mk, mb) in mp4_boxes(body) {
                        if &mk != b"minf" {
                            md.extend_from_slice(&bx(&mk, mb));
                            continue;
                        }
                        let mut mi = Vec::new();
                        for (ik, ib) in mp4_boxes(mb) {
                            if &ik != b"stbl" {
                                mi.extend_from_slice(&bx(&ik, ib));
                                continue;
                            }
                            let mut st = Vec::new();
                            for (sk, sb) in mp4_boxes(ib) {
                                if &sk != b"stsd" {
                                    st.extend_from_slice(&bx(&sk, sb));
                                    continue;
                                }
                                let mut sd = sb[..8].to_vec();
                                for (ek, eb) in mp4_boxes(&sb[8..]) {
                                    let mut e = eb.to_vec();
                                    e[16..18].copy_from_slice(&channels.to_be_bytes());
                                    sd.extend_from_slice(&bx(&ek, &e));
                                }
                                st.extend_from_slice(&bx(b"stsd", &sd));
                            }
                            mi.extend_from_slice(&bx(b"stbl", &st));
                        }
                        md.extend_from_slice(&bx(b"minf", &mi));
                    }
                    out.extend_from_slice(&bx(b"mdia", &md));
                }
                _ => out.extend_from_slice(&bx(&kind, body)),
            }
        }
        out
    }

    #[test]
    fn m4a_decodes_the_highest_channel_audio_track_and_its_edit_list() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.m4a");
        let original = std::fs::read(&fixture).expect("read F1.m4a");
        let base = read_m4a(&fixture).expect("F1.m4a decodes");
        let frames = base.samples.len() / base.channels as usize;
        assert_eq!(frames, 70656);
        let mut out = Vec::new();
        for (kind, body) in mp4_boxes(&original) {
            if &kind != b"moov" {
                out.extend_from_slice(&bx(&kind, body));
                continue;
            }
            let mut moov = Vec::new();
            for (tk, tb) in mp4_boxes(body) {
                moov.extend_from_slice(&bx(&tk, tb));
                if &tk == b"trak" {
                    // F1.m4a's only track is audio (mono). Duplicate it as a stereo track with
                    // no edit list: ffmpeg selects the most-channel track, so gk must decode
                    // all 71680 raw samples of track 2, not the 70656 edited samples of track 1.
                    let copy = retrack(tb, 99, 2);
                    moov.extend_from_slice(&bx(b"trak", &copy));
                }
            }
            out.extend_from_slice(&bx(b"moov", &moov));
        }
        let dir = std::env::temp_dir().join(format!("gk-two-track-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two-track.m4a");
        std::fs::write(&path, out).unwrap();
        let got = read_m4a(&path).expect("two-track m4a decodes");
        assert_eq!(got.channels, base.channels);
        assert_eq!(got.samples.len() / got.channels as usize, 71680);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_single_edit_uses_its_media_time_in_both_versions() {
        for version in [0u8, 1] {
            let bytes = file(&[trak(b"soun", Some((version, vec![(3000, 1024)])))]);
            assert_eq!(
                mp4_edits(&bytes)
                    .expect("edit list")
                    .iter()
                    .map(|e| e.media_time)
                    .collect::<Vec<_>>(),
                vec![1024],
                "v{version}"
            );
        }
    }

    #[test]
    fn leading_empty_edits_are_skipped() {
        for version in [0u8, 1] {
            let bytes = file(&[trak(
                b"soun",
                Some((version, vec![(500, -1), (0, -1), (3000, 1024)])),
            )]);
            assert_eq!(
                mp4_edits(&bytes)
                    .expect("edit list")
                    .iter()
                    .map(|e| e.media_time)
                    .collect::<Vec<_>>(),
                vec![1024],
                "v{version}"
            );
            let empty = file(&[trak(b"soun", Some((version, vec![(500, -1)])))]);
            assert_eq!(mp4_edits(&empty), Some(Vec::new()), "v{version}");
        }
    }

    #[test]
    fn the_audio_track_edit_list_is_used_not_a_leading_video_track() {
        let bytes = file(&[
            trak(b"vide", Some((0, vec![(3000, 0)]))),
            trak(b"soun", Some((0, vec![(3000, 1024)]))),
        ]);
        assert_eq!(
            mp4_edits(&bytes)
                .expect("edit list")
                .iter()
                .map(|e| e.media_time)
                .collect::<Vec<_>>(),
            vec![1024]
        );
        let audio_without_edts = file(&[
            trak(b"vide", Some((0, vec![(3000, 500)]))),
            trak(b"soun", None),
        ]);
        assert!(mp4_edits(&audio_without_edts).is_none());
    }

    /// Rebuild `buf` replacing the first `elst` box (descending into moov/trak/edts) with
    /// `new_body`, as a muxer writing a leading empty edit would.
    fn replace_elst(buf: &[u8], new_body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for (kind, body) in mp4_boxes(buf) {
            let body = if &kind == b"elst" {
                new_body.to_vec()
            } else if matches!(&kind, b"moov" | b"trak" | b"edts") {
                replace_elst(body, new_body)
            } else {
                body.to_vec()
            };
            out.extend_from_slice(&bx(&kind, &body));
        }
        out
    }

    fn elst_body(
        version: u8,
        declared_count: u32,
        entries: &[(u32, i64)],
        extra: &[u8],
    ) -> Vec<u8> {
        let mut body = vec![version, 0, 0, 0];
        body.extend_from_slice(&declared_count.to_be_bytes());
        for &(dur, media_time) in entries {
            if version == 1 {
                body.extend_from_slice(&u64::from(dur).to_be_bytes());
                body.extend_from_slice(&media_time.to_be_bytes());
            } else {
                body.extend_from_slice(&dur.to_be_bytes());
                body.extend_from_slice(&(media_time as i32).to_be_bytes());
            }
            body.extend_from_slice(&1i16.to_be_bytes());
            body.extend_from_slice(&0i16.to_be_bytes());
        }
        body.extend_from_slice(extra);
        body
    }

    fn trak_with_edts(handler: &[u8; 4], edts_boxes: &[Vec<u8>]) -> Vec<u8> {
        let mut parts = vec![bx(b"mdia", &hdlr(handler))];
        parts.extend(edts_boxes.iter().cloned());
        bx(b"trak", &parts.concat())
    }

    #[test]
    fn elst_entry_count_is_ignored_and_last_box_wins_like_ffmpeg() {
        let one = bx(b"elst", &elst_body(0, 1, &[(1000, 1024)], &[]));
        // A declared count of 0 or 5 does not change the entry read from the box body, and
        // trailing bytes that do not form a whole entry are dropped.
        for declared in [0u32, 5, 1] {
            let body = elst_body(0, declared, &[(1000, 1024)], &[0u8; 7]);
            let bytes = file(&[trak_with_edts(b"soun", &[bx(b"edts", &bx(b"elst", &body))])]);
            let edits = mp4_edits(&bytes).expect("edit list");
            assert_eq!(edits.len(), 1, "declared {declared}");
            assert_eq!(edits[0].media_time, 1024, "declared {declared}");
        }
        let two = elst_body(0, 1, &[(1000, 1024), (500, 2048)], &[]);
        let bytes = file(&[trak_with_edts(b"soun", &[bx(b"edts", &bx(b"elst", &two))])]);
        assert_eq!(mp4_edits(&bytes).expect("edit list").len(), 2);
        let none = elst_body(0, 1, &[], &[]);
        let bytes = file(&[trak_with_edts(b"soun", &[bx(b"edts", &bx(b"elst", &none))])]);
        assert!(mp4_edits(&bytes).is_none());
        // Duplicate elst boxes in one edts, and duplicate edts boxes: the last one is used.
        let second = bx(b"elst", &elst_body(0, 1, &[(500, 2048)], &[]));
        let bytes = file(&[trak_with_edts(
            b"soun",
            &[bx(b"edts", &[one.clone(), second].concat())],
        )]);
        assert_eq!(mp4_edits(&bytes).expect("edit list")[0].media_time, 2048);
        let bytes = file(&[trak_with_edts(
            b"soun",
            &[
                bx(b"edts", &one),
                bx(b"edts", &bx(b"elst", &elst_body(0, 1, &[(500, 2048)], &[]))),
            ],
        )]);
        assert_eq!(mp4_edits(&bytes).expect("edit list")[0].media_time, 2048);
    }

    /// Replace the first `edts` box of the real F1.m4a fixture with `new_edts` boxes.
    fn with_new_edts(buf: &[u8], new_edts: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for (kind, body) in mp4_boxes(buf) {
            if &kind == b"moov" {
                let mut moov = Vec::new();
                for (tk, tb) in mp4_boxes(body) {
                    if &tk == b"trak" {
                        let mut trak = Vec::new();
                        let mut replaced = false;
                        for (ck, cb) in mp4_boxes(tb) {
                            if &ck == b"edts" && !replaced {
                                for e in new_edts {
                                    trak.extend_from_slice(e);
                                }
                                replaced = true;
                            } else {
                                trak.extend_from_slice(&bx(&ck, cb));
                            }
                        }
                        moov.extend_from_slice(&bx(b"trak", &trak));
                    } else {
                        moov.extend_from_slice(&bx(&tk, tb));
                    }
                }
                out.extend_from_slice(&bx(b"moov", &moov));
            } else {
                out.extend_from_slice(&bx(&kind, body));
            }
        }
        out
    }

    #[test]
    fn patched_edit_lists_with_odd_counts_and_duplicate_boxes_decode_like_ffmpeg() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.m4a");
        let original = std::fs::read(&fixture).expect("read F1.m4a");
        let dir = std::env::temp_dir().join(format!("gk-elst-count-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // ffmpeg 6.1.1 frame counts for F1.m4a patched with these boxes.
        let cases: &[(&str, Vec<Vec<u8>>, usize)] = &[
            (
                "count0-one-entry",
                vec![bx(
                    b"edts",
                    &bx(b"elst", &elst_body(0, 0, &[(1000, 1024)], &[])),
                )],
                22528,
            ),
            (
                "count5-one-entry",
                vec![bx(
                    b"edts",
                    &bx(b"elst", &elst_body(0, 5, &[(1000, 1024)], &[])),
                )],
                22528,
            ),
            (
                "count1-two-entries",
                vec![bx(
                    b"edts",
                    &bx(
                        b"elst",
                        &elst_body(0, 1, &[(1000, 1024), (1000, 2000)], &[]),
                    ),
                )],
                45056,
            ),
            (
                "count1-no-entries",
                vec![bx(b"edts", &bx(b"elst", &elst_body(0, 1, &[], &[])))],
                71680,
            ),
            (
                "duplicate-elst",
                vec![bx(
                    b"edts",
                    &[
                        bx(b"elst", &elst_body(0, 1, &[(1000, 1024)], &[])),
                        bx(b"elst", &elst_body(0, 1, &[(500, 1024)], &[])),
                    ]
                    .concat(),
                )],
                11264,
            ),
            (
                "duplicate-edts",
                vec![
                    bx(
                        b"edts",
                        &bx(b"elst", &elst_body(0, 1, &[(1000, 1024)], &[])),
                    ),
                    bx(b"edts", &bx(b"elst", &elst_body(0, 1, &[(500, 1024)], &[]))),
                ],
                11264,
            ),
        ];
        for (name, edts, frames) in cases {
            let path = dir.join(format!("{name}.m4a"));
            std::fs::write(&path, with_new_edts(&original, edts)).unwrap();
            let got = read_m4a(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(got.samples.len() / got.channels as usize, *frames, "{name}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_leading_empty_edit_on_a_real_m4a_trims_the_same_priming() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.m4a");
        let original = std::fs::read(&fixture).expect("read F1.m4a");
        let expected = read_m4a(&fixture).expect("F1.m4a decodes");
        let mut elst = vec![0u8, 0, 0, 0];
        elst.extend_from_slice(&2u32.to_be_bytes());
        elst.extend_from_slice(&500u32.to_be_bytes());
        elst.extend_from_slice(&(-1i32).to_be_bytes());
        elst.extend_from_slice(&1i16.to_be_bytes());
        elst.extend_from_slice(&0i16.to_be_bytes());
        elst.extend_from_slice(&3200u32.to_be_bytes());
        elst.extend_from_slice(&1024i32.to_be_bytes());
        elst.extend_from_slice(&1i16.to_be_bytes());
        elst.extend_from_slice(&0i16.to_be_bytes());
        let dir = std::env::temp_dir().join(format!("gk-empty-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("empty-edit.m4a");
        std::fs::write(&path, replace_elst(&original, &elst)).unwrap();
        let got = read_m4a(&path).expect("the patched m4a decodes");
        assert_eq!(got.samples, expected.samples);
        assert_eq!(got.sample_rate, expected.sample_rate);
        assert_eq!(got.channels, expected.channels);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn one_entry_elst(duration: u32, media_time: i32) -> Vec<u8> {
        let mut elst = vec![0u8, 0, 0, 0];
        elst.extend_from_slice(&1u32.to_be_bytes());
        elst.extend_from_slice(&duration.to_be_bytes());
        elst.extend_from_slice(&media_time.to_be_bytes());
        elst.extend_from_slice(&1i16.to_be_bytes());
        elst.extend_from_slice(&0i16.to_be_bytes());
        elst
    }

    fn entries_elst(entries: &[(u32, i32)]) -> Vec<u8> {
        let mut elst = vec![0u8, 0, 0, 0];
        elst.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for &(duration, media_time) in entries {
            elst.extend_from_slice(&duration.to_be_bytes());
            elst.extend_from_slice(&media_time.to_be_bytes());
            elst.extend_from_slice(&1i16.to_be_bytes());
            elst.extend_from_slice(&0i16.to_be_bytes());
        }
        elst
    }

    #[test]
    fn multiple_non_empty_edits_concatenate_their_packet_ranges_like_ffmpeg() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.m4a");
        let original_bytes = std::fs::read(&fixture).expect("read F1.m4a");
        let original = read_m4a(&fixture).expect("F1.m4a decodes");
        let dir = std::env::temp_dir().join(format!("gk-multi-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // ffmpeg 6.1.1 frame counts for F1.m4a patched with these elst entries:
        let cases: &[(&[(u32, i32)], usize)] = &[
            (&[(1000, 500), (1000, 30000)], 44556),
            (&[(1000, 1024), (1000, 30500)], 45056),
            (&[(1000, 1024), (1000, 30000)], 44032),
            (&[(1000, 30000)], 22224),
        ];
        for (i, (entries, frames)) in cases.iter().enumerate() {
            let path = dir.join(format!("multi-{i}.m4a"));
            let patched = replace_elst(&original_bytes, &entries_elst(entries));
            std::fs::write(&path, patched).unwrap();
            let got = read_m4a(&path).expect("the patched m4a decodes");
            assert_eq!(
                got.samples.len() / got.channels as usize,
                *frames,
                "entries {entries:?}"
            );
        }
        // The first segment keeps raw samples 1024..23552 (trimmed 1024 from packets < 23074)
        // and the second keeps packets 30720..52224; relative to F1's decoded samples
        // (raw 1024..71680) that is [0..22528] then [29696..51200], sample for sample.
        let path = dir.join("multi-check.m4a");
        std::fs::write(
            &path,
            replace_elst(
                &original_bytes,
                &entries_elst(&[(1000, 1024), (1000, 30000)]),
            ),
        )
        .unwrap();
        let got = read_m4a(&path).expect("the two-edit m4a decodes");
        let ch = original.channels as usize;
        let mut expected = original.samples[..22528 * ch].to_vec();
        expected.extend_from_slice(&original.samples[29696 * ch..51200 * ch]);
        assert_eq!(got.samples, expected);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_edit_list_duration_trims_the_tail_at_packet_granularity() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.m4a");
        let original = std::fs::read(&fixture).expect("read F1.m4a");
        let dir = std::env::temp_dir().join(format!("gk-trailing-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // F1.m4a: mvhd timescale 1000, mdhd/media timescale 22050, AAC packet 1024 samples,
        // media_time 1024. ffmpeg keeps packets whose start sample is below
        // media_time + duration, then drops media_time samples at the front.
        let cases = [
            (3200u32, 1024i32, 70656usize),
            (1500, 1024, 33792),
            (2000, 1024, 45056),
            (1000, 1024, 22528),
            (0, 1024, 0),
            (3200, 1000, 70680),
            (3200, 512, 71168),
        ];
        for (duration, media_time, frames) in cases {
            let path = dir.join(format!("edit-{duration}-{media_time}.m4a"));
            std::fs::write(
                &path,
                replace_elst(&original, &one_entry_elst(duration, media_time)),
            )
            .unwrap();
            let got = read_m4a(&path).expect("the patched m4a decodes");
            assert_eq!(
                got.samples.len() / got.channels as usize,
                frames,
                "duration {duration} ms, media_time {media_time}"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_edit_after_a_non_empty_edit_appends_from_the_start_like_ffmpeg() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.m4a");
        let original_bytes = std::fs::read(&fixture).expect("read F1.m4a");
        let original = read_m4a(&fixture).expect("F1.m4a decodes");
        let dir = std::env::temp_dir().join(format!("gk-empty-after-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // ffmpeg 6.1.1 frame counts for F1.m4a patched with these elst entries (ffmpeg's
        // mov_build_index skips only leading media_time -1 entries; a later -1 entry enters
        // the index as a later edit, appending packets from the start up to its duration).
        let cases: &[(&[(u32, i32)], usize)] = &[
            (&[(500, -1)], 0),
            (&[(1000, 1024), (500, -1)], 33792),
            (&[(1000, 1024), (500, -1), (1000, 30000)], 55296),
            (&[(1000, 1024), (10, -1), (1000, 30000)], 45056),
            (&[(1000, 1024), (0, -1), (1000, 30000)], 44032),
            (&[(1000, 1024), (500, -2)], 33792),
            (&[(0, 0)], 0),
        ];
        for (i, (entries, frames)) in cases.iter().enumerate() {
            let path = dir.join(format!("empty-edit-{i}.m4a"));
            std::fs::write(&path, replace_elst(&original_bytes, &entries_elst(entries))).unwrap();
            let got = read_m4a(&path).expect("the patched m4a decodes");
            assert_eq!(
                got.samples.len() / got.channels as usize,
                *frames,
                "entries {entries:?}"
            );
            assert_eq!(got.sample_rate, original.sample_rate, "entries {entries:?}");
            assert_eq!(got.channels, original.channels, "entries {entries:?}");
        }
        // The first segment of a trailing empty edit is the same audio as the leading edit.
        let path = dir.join("empty-prefix.m4a");
        std::fs::write(
            &path,
            replace_elst(&original_bytes, &entries_elst(&[(1000, 1024), (500, -1)])),
        )
        .unwrap();
        let got = read_m4a(&path).expect("the trailing-empty m4a decodes");
        let ch = original.channels as usize;
        assert_eq!(got.samples[..22528 * ch], original.samples[..22528 * ch]);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod aiff_tests {
    use super::*;

    fn ext80(rate: u32) -> [u8; 10] {
        let v = rate as f64;
        let exp = v.log2().floor() as i32;
        let mant = (v / 2f64.powi(exp) * 2f64.powi(63)) as u64;
        let mut out = [0u8; 10];
        out[..2].copy_from_slice(&((16383 + exp) as u16).to_be_bytes());
        out[2..].copy_from_slice(&mant.to_be_bytes());
        out
    }

    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
        if !body.len().is_multiple_of(2) {
            out.push(0);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn aiff(
        aifc: bool,
        channels: u16,
        frames: u32,
        bits: u16,
        rate: u32,
        compression: Option<&[u8; 4]>,
        data: &[u8],
        before_ssnd: &[u8],
    ) -> Vec<u8> {
        let mut comm = Vec::new();
        comm.extend_from_slice(&channels.to_be_bytes());
        comm.extend_from_slice(&frames.to_be_bytes());
        comm.extend_from_slice(&bits.to_be_bytes());
        comm.extend_from_slice(&ext80(rate));
        if aifc {
            comm.extend_from_slice(compression.unwrap());
            comm.extend_from_slice(&[0, 0]); // empty compression name + pad
        }
        let mut ssnd = Vec::new();
        ssnd.extend_from_slice(&0u32.to_be_bytes()); // offset
        ssnd.extend_from_slice(&0u32.to_be_bytes()); // block size
        ssnd.extend_from_slice(data);
        let mut body = Vec::new();
        body.extend_from_slice(&chunk(b"COMM", &comm));
        body.extend_from_slice(before_ssnd);
        body.extend_from_slice(&chunk(b"SSND", &ssnd));
        let mut out = Vec::new();
        out.extend_from_slice(b"FORM");
        out.extend_from_slice(&((4 + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(if aifc { b"AIFC" } else { b"AIFF" });
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn extended80_reads_common_sample_rates() {
        for rate in [8000u32, 22050, 44100, 48000, 96000] {
            assert_eq!(extended80_to_u32(&ext80(rate)), Some(rate));
        }
        assert_eq!(extended80_to_u32(&[0u8; 10]), None);
        let mut negative = ext80(44100);
        negative[0] |= 0x80;
        assert_eq!(extended80_to_u32(&negative), None);
    }

    #[test]
    fn aiff_sixteen_bit_pcm_decodes_big_endian_signed() {
        let pcm: [i16; 5] = [0, 16384, -16384, -32768, 32767];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let bytes = aiff(false, 1, 5, 16, 22050, None, &data, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate), (1, 22050));
        assert_eq!(
            a.samples,
            pcm.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()
        );
    }

    #[test]
    fn aiff_frame_count_comes_from_ssnd_not_a_smaller_comm_field() {
        // A stale COMM frame count does not truncate the SSND data (ffmpeg, libsndfile).
        let pcm: [i16; 5] = [100, -200, 300, -400, 500];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let bytes = aiff(false, 1, 2, 16, 22050, None, &data, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 5);
        assert_eq!(
            a.samples,
            pcm.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()
        );
    }

    #[test]
    fn aiff_non_byte_width_samples_decode_msb_justified() {
        // 12-bit sample in 2 bytes: the low nibble is padding, so the value is the signed 16-bit
        // container / 32768, like ffmpeg and libsndfile.
        let pcm: [i16; 2] = [0x1230, -0x4560];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let bytes = aiff(false, 1, 2, 12, 22050, None, &data, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 2);
        assert_eq!(
            a.samples,
            pcm.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()
        );
        // 20-bit sample in 3 bytes (24-bit container, low nibble padding).
        let raw = [0x12u8, 0x30, 0x40, 0xed, 0xcb, 0xb0]; // 0x123040, -0x123450
        let bytes = aiff(false, 1, 2, 20, 22050, None, &raw, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(
            a.samples,
            vec![0x123040 as f32 / 8388608.0, -0x123450 as f32 / 8388608.0]
        );
    }

    #[test]
    fn aifc_sowt_floats_and_ulaw_decode() {
        let pcm: [i16; 4] = [1000, -1000, 32767, -32768];
        let sowt: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let bytes = aiff(true, 1, 4, 16, 44100, Some(b"sowt"), &sowt, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.sample_rate, 44100);
        assert_eq!(
            a.samples,
            pcm.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()
        );

        let floats: [f32; 3] = [0.0, 0.5, -0.25];
        let fdata: Vec<u8> = floats.iter().flat_map(|f| f.to_be_bytes()).collect();
        let bytes = aiff(true, 1, 3, 32, 44100, Some(b"fl32"), &fdata, &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().samples, floats);

        let bytes = aiff(true, 1, 2, 8, 8000, Some(b"ulaw"), &[0xff, 0x00], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(
            a.samples,
            vec![
                mulaw_to_i16(0xff) as f32 / 32768.0,
                mulaw_to_i16(0) as f32 / 32768.0
            ]
        );
    }

    #[test]
    fn aifc_raw_is_unsigned_eight_bit_pcm() {
        // AIFC `raw ` is 8-bit unsigned PCM, the same scaling as WAV 8-bit (ffmpeg pcm_u8).
        let bytes = aiff(true, 1, 3, 8, 22050, Some(b"raw "), &[0, 128, 255], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, vec![-1.0, 0.0, 127.0 / 128.0]);
    }

    #[test]
    fn aiff_skips_odd_chunks_and_decodes_whole_stereo_frames_only() {
        // A 3-byte odd chunk before SSND forces a pad byte; stereo 16-bit with 7 bytes = 1 frame + 3.
        let odd = chunk(b"ANNO", b"abc");
        let pcm: [i16; 2] = [256, -256];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let bytes = aiff(false, 2, 10, 16, 22050, None, &data, &odd);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.channels, 2);
        assert_eq!(a.frames(), 1);
        assert_eq!(a.samples, vec![256.0 / 32768.0, -256.0 / 32768.0]);
    }

    #[test]
    fn aiff_decodes_when_ssnd_precedes_comm() {
        // IFF allows the chunks in any order; some writers put SSND before COMM.
        let pcm: [i16; 3] = [128, -256, 1024];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let normal = aiff(false, 1, 3, 16, 22050, None, &data, &[]);
        let expected = decode_aiff(&normal).unwrap();

        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes());
        comm.extend_from_slice(&3u32.to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&ext80(22050));
        let mut ssnd = Vec::new();
        ssnd.extend_from_slice(&0u32.to_be_bytes());
        ssnd.extend_from_slice(&0u32.to_be_bytes());
        ssnd.extend_from_slice(&data);
        let mut body = Vec::new();
        body.extend_from_slice(&chunk(b"SSND", &ssnd));
        body.extend_from_slice(&chunk(b"COMM", &comm));
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"FORM");
        bytes.extend_from_slice(&((4 + body.len()) as u32).to_be_bytes());
        bytes.extend_from_slice(b"AIFF");
        bytes.extend_from_slice(&body);

        let got = decode_aiff(&bytes).unwrap();
        assert_eq!(got.channels, expected.channels);
        assert_eq!(got.sample_rate, expected.sample_rate);
        assert_eq!(got.samples, expected.samples);
    }

    #[test]
    fn aiff_refuses_damaged_or_unreadable_files() {
        assert!(decode_aiff(b"not an aiff file").is_err());
        let pcm = [0u8; 4];
        let mut bytes = aiff(false, 1, 2, 16, 22050, None, &pcm, &[]);
        // Zero channels and zero rate are refused like the WAV path.
        let zero_rate = aiff(false, 1, 2, 16, 0, None, &pcm, &[]);
        assert!(decode_aiff(&zero_rate).is_err());
        let unknown = aiff(true, 1, 2, 16, 22050, Some(b"alot"), &pcm, &[]);
        assert!(matches!(
            decode_aiff(&unknown),
            Err(AudioError::Unsupported(_))
        ));
        // Missing SSND chunk.
        bytes.truncate(12 + 8 + 18);
        assert!(decode_aiff(&bytes).is_err());
    }

    #[test]
    fn aiff_rate_uses_ffmpeg_integer_rounding_and_32_bit_truncation() {
        let ext = |exp: u16, mant: u64| {
            let mut b = [0u8; 10];
            b[..2].copy_from_slice(&exp.to_be_bytes());
            b[2..].copy_from_slice(&mant.to_be_bytes());
            b
        };
        // 2.5 rounds half up to 3.
        assert_eq!(
            extended80_to_u32(&ext(16384, 0xa000_0000_0000_0000)),
            Some(3)
        );
        // 1.5 wraps in ffmpeg's 64-bit round-half-up add, becoming 0 and refused.
        assert_eq!(extended80_to_u32(&ext(16383, 0xc000_0000_0000_0000)), None);
        // Below 1.0 the exponent is below ffmpeg's minimum.
        assert_eq!(extended80_to_u32(&ext(16382, 0x8000_0000_0000_0000)), None);
        // 2^31 does not fit a positive 32-bit rate; 2^32 + 2^17 truncates to 2^17.
        assert_eq!(extended80_to_u32(&ext(16414, 0x8000_0000_0000_0000)), None);
        assert_eq!(
            extended80_to_u32(&ext(16415, 0x8001_0000_0000_0000)),
            Some(131072)
        );
    }

    #[test]
    fn aiff_fixed_width_tags_and_zero_bits_match_ffmpeg() {
        // Declared width 0 selects ffmpeg's PCM_S8: one signed byte per sample, /128.
        let bytes = aiff(false, 1, 3, 0, 8000, None, &[0x03, 0xe8, 0x30], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, vec![3.0 / 128.0, -24.0 / 128.0, 48.0 / 128.0]);
        // AIFC sowt is fixed 16-bit LE; in24/in32 are fixed 24/32-bit BE, whatever COMM says.
        let sowt: Vec<u8> = [1000i16, -2000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        for bits in [0u16, 8, 24] {
            let bytes = aiff(true, 1, 2, bits, 8000, Some(b"sowt"), &sowt, &[]);
            assert_eq!(
                decode_aiff(&bytes).unwrap().samples,
                vec![1000.0 / 32768.0, -2000.0 / 32768.0]
            );
        }
        let in24 = [0x12u8, 0x34, 0x56, 0xab, 0xcd, 0xef];
        let bytes = aiff(true, 1, 2, 8, 8000, Some(b"in24"), &in24, &[]);
        assert_eq!(
            decode_aiff(&bytes).unwrap().samples,
            vec![0x123456 as f32 / 8388608.0, -0x543211 as f32 / 8388608.0]
        );
        let in32: Vec<u8> = [12345678i32, -87654321]
            .iter()
            .flat_map(|s| s.to_be_bytes())
            .collect();
        let bytes = aiff(true, 1, 2, 0, 8000, Some(b"in32"), &in32, &[]);
        assert_eq!(
            decode_aiff(&bytes).unwrap().samples,
            vec![12345678.0 / 2147483648.0, -87654321.0 / 2147483648.0]
        );
        // Compression tags are case-insensitive like ffmpeg's codec table.
        let bytes = aiff(true, 1, 2, 0, 8000, Some(b"SOWT"), &sowt, &[]);
        assert_eq!(
            decode_aiff(&bytes).unwrap().samples,
            vec![1000.0 / 32768.0, -2000.0 / 32768.0]
        );
    }

    #[test]
    fn aiff_form_size_missing_data_and_short_frames_match_ffmpeg() {
        let pcm = [0u8; 4];
        let bytes = aiff(false, 1, 2, 16, 8000, None, &pcm, &[]);
        // FORM size below 4 is refused by ffmpeg's probe.
        let mut bad = bytes.clone();
        bad[4..8].copy_from_slice(&0u32.to_be_bytes());
        assert!(decode_aiff(&bad).is_err());
        // COMM with an exact FORM size and no SSND decodes zero frames.
        let mut comm_only = bytes.clone();
        comm_only.truncate(12 + 8 + 18);
        comm_only[4..8].copy_from_slice(&(4u32 + 8 + 18).to_be_bytes());
        assert_eq!(decode_aiff(&comm_only).unwrap().frames(), 0);
        // SSND offset past its data end also decodes zero frames.
        let mut offset = bytes.clone();
        offset[12 + 26 + 8..12 + 26 + 12].copy_from_slice(&99u32.to_be_bytes());
        assert_eq!(decode_aiff(&offset).unwrap().frames(), 0);
        // A single stray byte (shorter than a frame) is a decode error.
        let short = aiff(false, 1, 1, 16, 8000, None, &[0u8], &[]);
        assert!(decode_aiff(&short).is_err());
        // An AIFC COMM with no room for a compression tag behaves as plain bits-based AIFF.
        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes());
        comm.extend_from_slice(&2u32.to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&ext80(8000));
        let mut ssnd = Vec::new();
        ssnd.extend_from_slice(&0u32.to_be_bytes());
        ssnd.extend_from_slice(&0u32.to_be_bytes());
        ssnd.extend_from_slice(&[0x03, 0xe8, 0xf8, 0x30]);
        let mut body = Vec::new();
        body.extend_from_slice(b"AIFC");
        body.extend_from_slice(&chunk(b"COMM", &comm));
        body.extend_from_slice(&chunk(b"SSND", &ssnd));
        let mut aifc = Vec::new();
        aifc.extend_from_slice(b"FORM");
        aifc.extend_from_slice(&((4 + body.len()) as u32).to_be_bytes());
        aifc.extend_from_slice(&body);
        assert_eq!(
            decode_aiff(&aifc).unwrap().samples,
            vec![1000.0 / 32768.0, -2000.0 / 32768.0]
        );
    }

    #[test]
    fn aiff_ssnd_pad_end_overrun_past_eof_with_form_pending_is_refused_like_ffmpeg() {
        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes());
        comm.extend_from_slice(&2u32.to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&ext80(8000));
        let comm = chunk(b"COMM", &comm);
        let pcm = [0x03u8, 0xe8, 0xf8, 0x30];
        let data_len = pcm.len();
        let make = |form_size: u32, declared_extra: u32, physical_pad: usize| -> Vec<u8> {
            let mut ssnd = b"SSND".to_vec();
            ssnd.extend_from_slice(&((8 + data_len as u32) + declared_extra).to_be_bytes());
            ssnd.extend_from_slice(&[0u8; 8]);
            ssnd.extend_from_slice(&pcm);
            ssnd.extend_from_slice(&vec![0u8; physical_pad]);
            let mut body = b"AIFF".to_vec();
            body.extend_from_slice(&comm);
            body.extend_from_slice(&ssnd);
            let mut out = b"FORM".to_vec();
            let size = if form_size == 0 {
                body.len() as u32
            } else {
                form_size
            };
            out.extend_from_slice(&size.to_be_bytes());
            out.extend_from_slice(&body);
            out
        };
        // FORM still claims more chunks while the SSND's padded end passes EOF, whether the
        // declared size is even or odd: ffmpeg's avio_skip leaves eof_reached set, the generic
        // odd-size pad skip does not clear it, and the next get_tag returns EIO.
        assert!(decode_aiff(&make(0x7fff_ffff, 2, 0)).is_err());
        assert!(decode_aiff(&make(0x7fff_ffff, 1, 0)).is_err());
        // The printed byte is part of the declared odd chunk, but the pad byte is still absent.
        assert!(decode_aiff(&make(0x7fff_ffff, 1, 1)).is_err());
        assert!(decode_aiff(&make(0x7fff_ffff, 3, 3)).is_err());
        // The physical bytes cover the declared data and the odd-size pad byte: it decodes.
        assert_eq!(decode_aiff(&make(0x7fff_ffff, 1, 2)).unwrap().frames(), 2);
        assert_eq!(decode_aiff(&make(0x7fff_ffff, 3, 4)).unwrap().frames(), 3);
        // An SSND that ends exactly at EOF reaches the zero-tag got_sound path.
        assert_eq!(decode_aiff(&make(0x7fff_ffff, 0, 0)).unwrap().frames(), 2);
        // A FORM size that ends the walk before another get_tag is read succeeds.
        assert_eq!(decode_aiff(&make(0, 2, 0)).unwrap().frames(), 2);
    }

    #[test]
    fn aiff_ima4_decodes_like_ffmpeg() {
        // First two 34-byte packets of ffmpeg's own `adpcm_ima_qt` AIFC output
        // (a 0.5 s 8 kHz mono noise at 4 bits); the second header's predictor is within
        // 0x7f of the running predictor at the same step index, so ffmpeg keeps the running
        // state instead of resetting to the header (-640): sample 64 is 3224, not 3139.
        let mono68: [u8; 68] = [
            0x00, 0x00, 0x77, 0xff, 0xf7, 0x8e, 0x97, 0xc4, 0x93, 0x4b, 0x4a, 0x02, 0x2a, 0x00,
            0x0e, 0x12, 0x09, 0x22, 0x0a, 0xc9, 0x93, 0xc2, 0xf1, 0xa9, 0x58, 0xd3, 0x3a, 0x91,
            0x08, 0x01, 0x3d, 0xe3, 0xb2, 0x0a, 0xfd, 0xbe, 0xb5, 0x40, 0x28, 0xb0, 0x3b, 0x48,
            0xaa, 0x59, 0x81, 0x81, 0x49, 0x22, 0x0a, 0x01, 0x0f, 0x5b, 0xcb, 0xa2, 0x88, 0x50,
            0xa8, 0xb9, 0x3a, 0xc2, 0x31, 0x86, 0x3c, 0x38, 0x9b, 0x22, 0xbd, 0x25,
        ];
        let exp = |v: i16| v as f32 / 32768.0;
        let bytes = aiff(true, 1, 128, 4, 8000, Some(b"ima4"), &mono68, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 128));
        // Reference values from ffmpeg 6.1.1's `adpcm_ima_qt` decode of these packets.
        for (i, v) in [
            (0usize, 11i16),
            (1, 41),
            (62, -933),
            (63, -555),
            (64, 3224),
            (65, -298),
            (127, 5596),
        ] {
            assert_eq!(a.samples[i], exp(v), "sample {i}");
        }
        // A trailing short packet is dropped (64 complete frames), as ffmpeg does.
        let mut partial = mono68[..34].to_vec();
        partial.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        let bytes = aiff(true, 1, 64, 4, 8000, Some(b"ima4"), &partial, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 64);
        assert_eq!(a.samples[63], exp(-555));
        // A mid-stream packet with step index 127 is dropped; ffmpeg still decodes later
        // packets, whose header now differs from the invalid stored index and resets the
        // predictor to -640, so sample 64 is 3139.
        let mut bad_mid = mono68[..34].to_vec();
        bad_mid.extend_from_slice(&{
            let mut p = vec![0u8; 34];
            p[0..2].copy_from_slice(&127u16.to_be_bytes());
            p
        });
        bad_mid.extend_from_slice(&mono68[34..68]);
        let bytes = aiff(true, 1, 128, 4, 8000, Some(b"ima4"), &bad_mid, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 128);
        assert_eq!(a.samples[63], exp(-555));
        assert_eq!(a.samples[64], exp(3139));
        assert_eq!(a.samples[127], exp(5511));
        // Stereo packets hold ch0's 34 bytes then ch1's 34 bytes per packet.
        let mut stereo = mono68[..34].to_vec();
        stereo.extend_from_slice(&[0xfd, 0xbe, 0xb5]);
        stereo.resize(68, 0);
        let bytes = aiff(true, 2, 64, 4, 8000, Some(b"ima4"), &stereo, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 64);
        assert_eq!(
            &a.samples[..8],
            [11i16, 3139, 41, -383, -22, 74, -158, 489]
                .iter()
                .map(|&v| exp(v))
                .collect::<Vec<_>>()
                .as_slice()
        );
        // No complete packet in non-empty data is unreadable; empty SSND is zero frames.
        let bytes = aiff(true, 1, 0, 4, 8000, Some(b"ima4"), &[0u8; 12], &[]);
        assert!(decode_aiff(&bytes).is_err());
        let bytes = aiff(true, 1, 0, 4, 8000, Some(b"ima4"), &[], &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().frames(), 0);
    }

    #[test]
    fn aiff_adp4_decodes_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's `adpcm_ima_ws` decode of AIFC ADP4 files.
        let exp = |v: i16| v as f32 / 32768.0;
        // Mono: one byte per group gives two frames (low nibble, then high nibble);
        // state carries across bytes and uses ffmpeg's (2*delta+1)*step >> 3.
        let bytes = aiff(true, 1, 2, 4, 8000, Some(b"ADP4"), &[0x11, 0x22], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 4));
        assert_eq!(a.samples, [2, 4, 8, 12].map(exp));
        let bytes = aiff(true, 1, 4, 4, 8000, Some(b"aDp4"), &[0x14, 0x00], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [7, 10, 11, 11].map(exp));
        // Stereo: a group holds one byte per channel; low nibbles make frame 0 and high
        // nibbles frame 1, interleaved per channel.
        let bytes = aiff(
            true,
            2,
            4,
            4,
            8000,
            Some(b"adp4"),
            &[0x11, 0x22, 0x33, 0x44],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (2, 4));
        assert_eq!(a.samples, [2, 4, 4, 8, 10, 15, 16, 25].map(exp));
        // A trailing half group (one stereo byte) becomes one zero frame like ffmpeg.
        let bytes = aiff(true, 2, 3, 4, 8000, Some(b"ADP4"), &[0x11, 0x22, 0x33], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 3);
        assert_eq!(a.samples, [2, 4, 4, 8, 0, 0].map(exp));
        // Empty SSND decodes zero frames; ffmpeg's ADPCM decoder refuses more than 2 channels.
        let bytes = aiff(true, 1, 0, 4, 8000, Some(b"ADP4"), &[], &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().frames(), 0);
        let bytes = aiff(true, 3, 1, 4, 8000, Some(b"ADP4"), &[0x11, 0x22, 0x33], &[]);
        assert!(decode_aiff(&bytes).is_err());
    }

    #[test]
    fn aiff_cbd2_and_sdx2_decode_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's `dpcm` decode of AIFC CBD2/SDX2 files:
        // an even byte resets the channel's predictor, then the signed delta is added.
        let exp = |v: i16| v as f32 / 32768.0;
        let raw = [0x80, 0x81, 0x00, 0x01, 0x7f, 0xff];
        let bytes = aiff(true, 1, 6, 8, 8000, Some(b"SDX2"), &raw, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (1, 6));
        assert_eq!(a.samples, [-32768, -32768, 0, 2, 32260, 32258].map(exp));
        let bytes = aiff(true, 1, 6, 8, 8000, Some(b"cbd2"), &raw, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [-32768, -32768, 0, 0, 32005, 32005].map(exp));
        // Stereo bytes alternate channels; a trailing odd byte is dropped.
        let bytes = aiff(
            true,
            2,
            2,
            8,
            8000,
            Some(b"SDX2"),
            &[0x80, 0x81, 0x00, 0x01],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (2, 2));
        assert_eq!(a.samples, [-32768, -32258, 0, -32256].map(exp));
        let bytes = aiff(
            true,
            2,
            2,
            8,
            8000,
            Some(b"CBD2"),
            &[0x80, 0x81, 0x00, 0x01],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [-32768, -32005, 0, -32005].map(exp));
        let bytes = aiff(true, 2, 1, 8, 8000, Some(b"SDX2"), &[0x80, 0x81, 0x00], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.frames(), a.samples), (1, vec![exp(-32768), exp(-32258)]));
        // A stereo payload of one byte drops to an empty packet, which ffmpeg rejects.
        let bytes = aiff(true, 2, 1, 8, 8000, Some(b"SDX2"), &[0x80], &[]);
        assert!(decode_aiff(&bytes).is_err());
        // Empty SSND is zero frames; ffmpeg refuses more than 2 channels.
        let bytes = aiff(true, 1, 0, 8, 8000, Some(b"SDX2"), &[], &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().frames(), 0);
        let bytes = aiff(true, 3, 1, 8, 8000, Some(b"CBD2"), &[0x80, 0x81, 0x00], &[]);
        assert!(decode_aiff(&bytes).is_err());
    }

    #[test]
    fn aiff_g722_decodes_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's `g722` decode of AIFC G722 files (default
        // 8-bit codewords). The decoder forces mono regardless of the COMM channel count.
        let exp = |v: i16| v as f32 / 32768.0;
        let raw: Vec<u8> = (0..16u8)
            .map(|i| i.wrapping_mul(37).wrapping_add(11))
            .collect();
        let expected = [
            -1, 0, 0, -1, -1, 1, -1, -3, 0, 6, -6, -28, -13, 4, 14, -13, -18, -17, 14, 7, -33,
            -105, -40, 76, 61, -103, -92, -3, 73, 2, -86, -169,
        ]
        .map(exp);
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"G722"), &raw, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 32));
        assert_eq!(a.samples, expected);
        // Stereo (and 3-channel) COMM still decodes mono with the same samples.
        for channels in [2u16, 3] {
            let bytes = aiff(true, channels, 0, 16, 8000, Some(b"g722"), &raw, &[]);
            let a = decode_aiff(&bytes).unwrap();
            assert_eq!((a.channels, a.frames()), (1, 32));
            assert_eq!(a.samples, expected);
        }
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"G722"), &[0x01], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [0, 0].map(exp));
        // Empty SSND is zero frames, still mono.
        let bytes = aiff(true, 2, 0, 16, 16000, Some(b"G722"), &[], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 16000, 0));
    }

    #[test]
    fn aiff_g726_decodes_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's `g726le` decode of AIFC `G726` (5-bit, 40 kbit/s,
        // little-endian bitstream); the tag maps to the LE decoder regardless of case.
        let exp = |v: i16| v as f32 / 32768.0;
        let raw16: Vec<u8> = (0..16u8)
            .map(|i| i.wrapping_mul(37).wrapping_add(11))
            .collect();
        let expected16 = [
            104, 0, 120, 104, 40, 0, -4, -124, 20, 236, -60, -28, -492, -300, -32, 648, 4, -960,
            528, 2452, 3932, -2620, 1540, 764, -2720,
        ];
        for tag in [b"G726", b"g726"] {
            let bytes = aiff(true, 1, 0, 16, 8000, Some(tag), &raw16, &[]);
            let a = decode_aiff(&bytes).unwrap();
            assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 25));
            assert_eq!(a.samples, expected16.map(exp));
        }
        // 4200 bytes crosses ffmpeg's 4096-byte packet: each packet drops the bits left over
        // below one 5-bit code, while predictor state persists.
        let raw4200: Vec<u8> = (0..4200usize)
            .map(|i| (i.wrapping_mul(37).wrapping_add(11) & 0xff) as u8)
            .collect();
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"G726"), &raw4200, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 6719);
        let got: Vec<i16> = a.samples.iter().map(|&s| (s * 32768.0) as i16).collect();
        assert_eq!(got[0], 104);
        assert_eq!(got[6551], -22584);
        assert_eq!(got[6552], 15916);
        assert_eq!(got[6553], -23856);
        assert_eq!(got[6718], -28340);
        // More than one channel is refused like ffmpeg's decoder init.
        let bytes = aiff(true, 2, 0, 16, 8000, Some(b"G726"), &raw16, &[]);
        assert!(decode_aiff(&bytes).is_err());
        // Empty SSND is zero frames, mono.
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"G726"), &[], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 0));
    }

    #[test]
    fn aiff_gsm_decodes_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's 13 kbit/s `gsm` decode of AIFC `GSM `
        // (33-byte blocks of 160 samples, MSB-first, decoder forces mono regardless of COMM).
        let exp = |v: i16| v as f32 / 32768.0;
        let raw33: Vec<u8> = (0..33usize)
            .map(|i| (i.wrapping_mul(37).wrapping_add(11) & 0xff) as u8)
            .collect();
        let expected: [i16; 160] = [
            0, 0, 0, -1232, -872, -520, 616, 552, 352, -744, -672, -320, 344, 288, -16, 144, -16,
            64, -448, -368, -176, 624, 536, 176, -848, -656, -240, 592, 512, 0, 1248, 80, -144,
            1256, -632, -248, 784, -552, 208, 176, -648, 208, 256, -1632, 16, 272, -2832, 1360,
            -248, -976, 2984, -1872, 1240, 1296, -2768, 2936, -1000, -1000, 1592, -2224, 952, 2256,
            -656, 904, 2240, -1584, 472, -1304, -3360, 2168, -2056, 168, 3016, -3056, 1904, -72,
            -2872, 2088, -1680, 360, 2240, -1112, 776, -2360, -1544, 40, -2024, 1416, 80, -2968,
            1184, -1312, 2336, 2328, -2048, -1296, -2064, -920, -952, 608, 488, 3632, 2744, -1584,
            1352, -3368, -2024, -840, -2656, 2952, -1368, 1192, 1840, -248, 1840, -2528, 408, -624,
            -880, -976, -2376, 1776, -328, -1840, 760, -2416, -1680, 1048, -1800, 2608, 1808,
            -1568, 8184, -1312, -1880, 4520, -7408, 2464, 2120, -4744, 6680, -6944, -2088, 4240,
            -6760, 3320, 48, -9168, 1872, -1512, -3920, 6152, -1600, -4840, 6184, -4904, 16, 7408,
            -7768, 2624,
        ];
        for tag in [b"GSM ", b"gsm "] {
            let bytes = aiff(true, 1, 0, 16, 8000, Some(tag), &raw33, &[]);
            let a = decode_aiff(&bytes).unwrap();
            assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 160));
            assert_eq!(a.samples, expected.map(exp));
        }
        // The decoder forces mono regardless of the COMM channel count (rate kept).
        for channels in [2u16, 3] {
            let bytes = aiff(true, channels, 0, 16, 16000, Some(b"GsM "), &raw33, &[]);
            let a = decode_aiff(&bytes).unwrap();
            assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 16000, 160));
            assert_eq!(a.samples, expected.map(exp));
        }
        // Two complete blocks carry state across the block boundary; a trailing 1-byte partial
        // packet is dropped like ffmpeg's short-packet error.
        let raw67: Vec<u8> = (0..67usize)
            .map(|i| (i.wrapping_mul(37).wrapping_add(11) & 0xff) as u8)
            .collect();
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"GSM "), &raw67, &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.frames(), 320);
        let got: Vec<i16> = a.samples.iter().map(|&s| (s * 32768.0) as i16).collect();
        assert_eq!(&got[..160], &expected);
        let second: [(usize, i16); 14] = [
            (160, 11096),
            (161, 600),
            (162, -2784),
            (176, -27528),
            (192, -32768),
            (208, 32760),
            (224, 32760),
            (240, -32768),
            (256, 32760),
            (272, -20248),
            (288, 6656),
            (304, -5864),
            (317, -10808),
            (319, -960),
        ];
        for (i, v) in second {
            assert_eq!(got[i], v, "sample {i}");
        }
        // A payload shorter than one 33-byte packet is unreadable like ffmpeg's "Packet is too
        // small"; empty SSND is zero frames, still mono.
        for len in [1usize, 10, 32] {
            let bytes = aiff(true, 1, 0, 16, 8000, Some(b"GSM "), &raw33[..len], &[]);
            assert!(decode_aiff(&bytes).is_err());
        }
        let bytes = aiff(true, 2, 0, 16, 8000, Some(b"GSM "), &[], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 0));
    }

    #[test]
    #[allow(clippy::excessive_precision)]
    fn aiff_qcelp_decodes_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's `qcelp` decode (float output) of AIFC `Qclp`:
        // 160 mono samples per 35-byte full-rate packet (17-byte half-rate after COMM + `wave`
        // with byte 24 == 'H'). Two clean full-rate frames exercise state across packets.
        let full: Vec<u8> = [
            "044aebe859c9b3dd383e29e9861868ab759e685b4860b1bdd16bceec8dc0523f5c02ca",
            "044b5362550d79e5c6401a7e94adafb9f7cd1f3399de817adffc824b1da7541b8c3d19",
        ]
        .concat()
        .as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect();
        let full_expected: [(usize, f32); 20] = [
            (0, 0.0003069660742767155),
            (1, -0.00021147835650481284),
            (2, -0.0007341162418015301),
            (10, -0.000352429662598297),
            (40, -0.01346376072615385),
            (41, -0.0023237084969878197),
            (80, 0.015448261052370071),
            (120, -0.0025792706292122602),
            (159, 0.023654896765947342),
            (160, 0.08121298998594284),
            (161, -0.11206767708063126),
            (162, 0.06155949458479881),
            (175, -0.03999731317162514),
            (176, 0.0581863708794117),
            (192, 0.033268049359321594),
            (200, 0.037090983241796494),
            (224, 0.17937976121902466),
            (255, -0.016951551660895348),
            (300, -0.07052203267812729),
            (319, 0.03637217357754707),
        ];
        for tag in [b"Qclp", b"qclp", b"QClp"] {
            for channels in [1u16, 2, 4] {
                let bytes = aiff(true, channels, 0, 16, 22050, Some(tag), &full, &[]);
                let a = decode_aiff(&bytes).unwrap();
                assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 22050, 320));
                for (i, v) in full_expected {
                    assert_eq!(a.samples[i], v, "sample {i}");
                }
            }
        }
        // Half rate selected by a `wave` chunk after COMM.
        let half: Vec<u8> = [
            "03c5d71484f8cf9bf4b76f47904730804b",
            "03c5d71484f8cf9bf4b76f47904730804b",
        ]
        .concat()
        .as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect();
        let mut wave = vec![0u8; 25];
        wave[24] = b'H';
        let mut before = Vec::new();
        before.extend_from_slice(b"wave");
        before.extend_from_slice(&25u32.to_be_bytes());
        before.extend_from_slice(&wave);
        before.push(0);
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"Qclp"), &half, &before);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 320));
        for (i, v) in [
            (0usize, 0.0f32),
            (10, -0.0034261485561728477),
            (40, -0.011325356550514698),
            (80, -0.012240470387041569),
            (120, -0.13659025728702545),
            (159, 0.05410020425915718),
            (160, 0.11463776230812073),
            (161, -0.42705613374710083),
            (162, 0.6467229723930359),
            (176, -0.22796744108200073),
            (224, 1.2729734182357788),
            (255, -0.4895839989185333),
            (300, -0.20492084324359894),
            (319, -0.1967460960149765),
        ] {
            assert_eq!(a.samples[i], v, "half sample {i}");
        }
        // A `wave` chunk before COMM is ignored by ffmpeg's aiffdec (codec not QCELP yet):
        // the half payload then decodes as one 35-byte packet (160 samples).
        let mut body = b"AIFC".to_vec();
        let mut push_chunk = |id: &[u8; 4], data: &[u8]| {
            body.extend_from_slice(id);
            body.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(data);
            if data.len() & 1 != 0 {
                body.push(0);
            }
        };
        push_chunk(b"FVER", &0xA2805140u32.to_be_bytes());
        push_chunk(b"wave", &wave);
        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes());
        comm.extend_from_slice(&0u32.to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&ext80(8000));
        comm.extend_from_slice(b"Qclp");
        push_chunk(b"COMM", &comm);
        let mut ssnd = vec![0u8; 8];
        ssnd.extend_from_slice(&half);
        push_chunk(b"SSND", &ssnd);
        let mut bytes = b"FORM".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&body);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 160));
        // A trailing partial packet still decodes as one 160-sample frame; empty is zero.
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"Qclp"), &full[..45], &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().frames(), 320);
        let bytes = aiff(true, 3, 0, 16, 8000, Some(b"Qclp"), &[], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (1, 0));
    }

    #[test]
    fn aiff_mac3_and_mac6_decode_like_ffmpeg() {
        // Expected samples are ffmpeg 6.1.1's `mace3`/`mace6` decode of AIFC files.
        let exp = |v: i16| v as f32 / 32768.0;
        // MACE3 mono: every byte is 3 samples (l=0 uses 3 bits, l=1 2 bits, l=2 3 bits),
        // state persists across bytes.
        let bytes = aiff(true, 1, 6, 16, 8000, Some(b"MAC3"), &[0x11, 0x22], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 6));
        assert_eq!(a.samples, [0, -1, -1, 0, 257, 257].map(exp));
        let bytes = aiff(true, 1, 6, 16, 8000, Some(b"mac3"), &[0x14, 0x00], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [-258, -515, -258, -258, -1, -1].map(exp));
        // MACE3 stereo: two bytes per channel per group, interleaved by frame.
        let bytes = aiff(
            true,
            2,
            6,
            16,
            8000,
            Some(b"Mac3"),
            &[0x11, 0x22, 0x33, 0x44],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (2, 6));
        assert_eq!(
            a.samples,
            [0, 257, -1, -1, -1, 0, 0, -515, 257, -258, 257, 514].map(exp)
        );
        // MACE6 mono: every byte is 3 codes, each interpolated to 2 samples.
        let bytes = aiff(true, 1, 12, 16, 8000, Some(b"MAC6"), &[0x11, 0x22], &[]);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (1, 12));
        assert_eq!(a.samples, [0, 0, -1, -1, -1, -1, 0, 0, 0, 0, 0, 0].map(exp));
        // MACE6 stereo: one byte per channel per group.
        let bytes = aiff(
            true,
            2,
            12,
            16,
            8000,
            Some(b"mac6"),
            &[0x11, 0x22, 0x33, 0x44],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.frames()), (2, 12));
        assert_eq!(
            a.samples,
            [0, 0, 0, 0, -1, 0, -1, 0, -1, 0, -1, 0, 0, 0, 0, 0, 0, 0, -1, 0, -1, 0, 0, -1]
                .map(exp)
        );
        // A trailing partial group is dropped, as ffmpeg does; a final payload that drops
        // to zero is refused. Empty SSND is zero frames; >2 channels is refused.
        let bytes = aiff(
            true,
            1,
            6,
            16,
            8000,
            Some(b"MAC3"),
            &[0xff, 0x80, 0x7f],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [-1, -1, -1, -1, 0, -258].map(exp));
        let bytes = aiff(
            true,
            1,
            18,
            16,
            8000,
            Some(b"MAC6"),
            &[0xff, 0x80, 0x7f],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(
            a.samples,
            [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 0, 0, 0, 257, 0, 0, -1].map(exp)
        );
        let bytes = aiff(
            true,
            2,
            12,
            16,
            8000,
            Some(b"MAC6"),
            &[0x11, 0x22, 0x33],
            &[],
        );
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!(a.samples, [0, 0, 0, 0, -1, 0, -1, 0, -1, 0, -1, 0].map(exp));
        let bytes = aiff(true, 1, 1, 16, 8000, Some(b"MAC3"), &[0x11], &[]);
        assert!(decode_aiff(&bytes).is_err());
        let bytes = aiff(
            true,
            2,
            3,
            16,
            8000,
            Some(b"MAC3"),
            &[0x11, 0x22, 0x33],
            &[],
        );
        assert!(decode_aiff(&bytes).is_err());
        let bytes = aiff(true, 2, 1, 16, 8000, Some(b"MAC6"), &[0x11], &[]);
        assert!(decode_aiff(&bytes).is_err());
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"MAC3"), &[], &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().frames(), 0);
        let bytes = aiff(true, 2, 0, 16, 8000, Some(b"MAC6"), &[], &[]);
        assert_eq!(decode_aiff(&bytes).unwrap().frames(), 0);
        let bytes = aiff(true, 3, 9, 16, 8000, Some(b"MAC3"), &[0x11; 6], &[]);
        assert!(decode_aiff(&bytes).is_err());
    }

    #[test]
    fn aiff_odd_comm_skips_one_byte_too_many_like_ffmpeg() {
        // ffmpeg 6.1.1 rounds an odd COMM size up in get_aiff_header (skipping the rounded
        // remainder) and then the chunk loop skips the odd pad byte again, so the walk lands
        // one byte past the next chunk and an SSND after an odd COMM yields 0 frames.
        let pcm: [i16; 4] = [1000, -2000, 3000, -4000];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes());
        comm.extend_from_slice(&4u32.to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&ext80(8000));
        let ssnd_body = [0u8; 8].iter().chain(&data).copied().collect::<Vec<u8>>();
        let ssnd = chunk(b"SSND", &ssnd_body);
        let raw = |id: &[u8; 4], size: u32, body: &[u8], pad: bool| -> Vec<u8> {
            let mut c = Vec::new();
            c.extend_from_slice(id);
            c.extend_from_slice(&size.to_be_bytes());
            c.extend_from_slice(body);
            if pad {
                c.push(0);
            }
            c
        };
        let form = |chunks: &[Vec<u8>]| -> Vec<u8> {
            let mut body = b"AIFF".to_vec();
            for c in chunks {
                body.extend_from_slice(c);
            }
            let mut out = b"FORM".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            out.extend_from_slice(&body);
            out
        };
        for size in [16u32, 17, 19, 20, 21, 22, 23, 24, 25, 26] {
            let mut body = comm.clone();
            if size as usize > body.len() {
                body.resize(size as usize, 0);
            } else {
                body.truncate(size as usize);
            }
            let c = raw(b"COMM", size, &body, size % 2 == 1);
            let bytes = form(&[c, ssnd.clone()]);
            let got = decode_aiff(&bytes);
            if size < 18 && size % 2 == 0 {
                // A 16-byte COMM is invalid in ffmpeg (even size below the 18-byte minimum).
                assert!(got.is_err(), "size {size}");
            } else if size % 2 == 1 || size < 18 {
                // Odd COMM (17 also rounds up to 18 and is accepted): walk misaligns, 0 frames.
                assert_eq!(
                    got.expect("odd COMM still parses").frames(),
                    0,
                    "size {size}"
                );
            } else {
                assert_eq!(got.expect("even COMM decodes").frames(), 4, "size {size}");
            }
        }
        // An unpadded odd COMM also misaligns and yields 0 frames.
        let unpadded = form(&[
            raw(
                b"COMM",
                19,
                &comm.clone()[..18]
                    .iter()
                    .copied()
                    .chain([0])
                    .collect::<Vec<u8>>(),
                false,
            ),
            ssnd.clone(),
        ]);
        assert_eq!(decode_aiff(&unpadded).unwrap().frames(), 0);
        // SSND before an odd COMM still decodes: COMM after SSND ends the walk before the
        // extra pad skip would matter.
        let before = form(&[
            ssnd,
            raw(
                b"COMM",
                19,
                &comm.iter().copied().chain([0]).collect::<Vec<u8>>(),
                true,
            ),
        ]);
        assert_eq!(decode_aiff(&before).unwrap().frames(), 4);
    }

    #[test]
    fn aiff_fver_wave_chan_and_zero_tag_follow_ffmpeg_walk() {
        let comm = chunk(b"COMM", &{
            let mut c = Vec::new();
            c.extend_from_slice(&1u16.to_be_bytes());
            c.extend_from_slice(&4u32.to_be_bytes());
            c.extend_from_slice(&16u16.to_be_bytes());
            c.extend_from_slice(&ext80(8000));
            c
        });
        let pcm: [i16; 4] = [1000, -2000, 3000, -4000];
        let d16: Vec<u8> = pcm.iter().flat_map(|s| s.to_be_bytes()).collect();
        let mk_ssnd = |data: &[u8]| -> Vec<u8> {
            let mut body = Vec::new();
            body.extend_from_slice(&0u32.to_be_bytes());
            body.extend_from_slice(&0u32.to_be_bytes());
            body.extend_from_slice(data);
            chunk(b"SSND", &body)
        };
        let ssnd = mk_ssnd(&d16);
        let mk = |chunks: &[Vec<u8>]| -> Vec<u8> {
            let mut body = b"AIFF".to_vec();
            for c in chunks {
                body.extend_from_slice(c);
            }
            let mut out = b"FORM".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            out.extend_from_slice(&body);
            out
        };
        let version = 0xA2805140u32;
        // FVER consumes only its version dword; the declared remainder is not skipped, so a
        // junk body after the version breaks the walk (unless it resyncs to a valid chunk).
        let bad_fver = mk(&[
            chunk(b"FVER", &[version.to_be_bytes(), [0; 4]].concat()),
            comm.clone(),
            ssnd.clone(),
        ]);
        assert!(decode_aiff(&bad_fver).is_err());
        let resync_fver = mk(&[
            chunk(
                b"FVER",
                &[version.to_be_bytes(), *b"JUNK", 0u32.to_be_bytes()].concat(),
            ),
            comm.clone(),
            ssnd.clone(),
        ]);
        assert_eq!(decode_aiff(&resync_fver).unwrap().frames(), 4);
        // A zero tag between two SSND chunks stops the walk at the first sound chunk.
        let tag0 = mk(&[
            comm.clone(),
            mk_ssnd(&d16[..4]),
            chunk(&[0, 0, 0, 0], b"xy"),
            mk_ssnd(&d16[4..]),
        ]);
        let a = decode_aiff(&tag0).unwrap();
        assert_eq!(a.frames(), 2);
        assert_eq!(a.samples, vec![1000.0 / 32768.0, -2000.0 / 32768.0]);
        // A wave chunk larger than 1 GiB is refused before it is read.
        let wave = mk(&[
            comm.clone(),
            b"wave"
                .iter()
                .chain(&0x4000_0001u32.to_be_bytes())
                .copied()
                .collect::<Vec<_>>(),
            ssnd.clone(),
        ]);
        assert!(decode_aiff(&wave).is_err());
        // CHAN needs the 12-byte layout header; malformed ones are rejected, a valid empty
        // descriptor header is accepted.
        for body in [&b"\x00\x00"[..], &b"\x01\x02\x03"[..], &[0u8; 8][..]] {
            let mut c = body.to_vec();
            let mut raw = b"CHAN".to_vec();
            raw.extend_from_slice(&(c.len() as u32).to_be_bytes());
            raw.append(&mut c);
            if !body.len().is_multiple_of(2) {
                raw.push(0);
            }
            assert!(decode_aiff(&mk(&[comm.clone(), raw, ssnd.clone()])).is_err());
        }
        let chan_ok = chunk(b"CHAN", &[0u8; 12]);
        assert_eq!(
            decode_aiff(&mk(&[comm, chan_ok, ssnd])).unwrap().frames(),
            4
        );
    }

    #[test]
    fn aiff_qdmc_decodes_like_ffmpeg() {
        // ffmpeg 6.1.1's qdmc decode of this compact 8000 Hz mono AIFC file (2 x 128-byte
        // frames, fft 64, bitrate 2000): 2 frames x 2048 samples. Values are the int16
        // output at selected sample indices; the oracle tolerance is <= 4 LSB.
        let frame: Vec<u8> = [
            "514d43016321d2a2429224092185245d52615111b1902045009234142055480bf4aba849",
            "43d5a449cba26f6c460733a646ad2b6a84a5597c8d9dd1bde92c4cf424c6086d8ad6c38c",
            "5ae3dd983235ca0100000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000",
        ]
        .concat()
        .as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect();
        assert_eq!(frame.len(), 128);
        let wave_qdmc = |ch: u32, rate: u32, bitrate: u32, fft: u32, checksum: u32, ba: u32| {
            let mut e = Vec::new();
            e.extend_from_slice(b"frmaQDMC");
            e.extend_from_slice(&36u32.to_be_bytes());
            e.extend_from_slice(b"QDCA");
            e.extend_from_slice(&0u32.to_be_bytes());
            e.extend_from_slice(&ch.to_be_bytes());
            e.extend_from_slice(&rate.to_be_bytes());
            e.extend_from_slice(&bitrate.to_be_bytes());
            e.extend_from_slice(&0u32.to_be_bytes());
            e.extend_from_slice(&fft.to_be_bytes());
            e.extend_from_slice(&checksum.to_be_bytes());
            e.extend_from_slice(&ba.to_be_bytes());
            assert_eq!(e.len(), 48);
            e
        };
        let wave = wave_qdmc(1, 8000, 2000, 64, 128, 128);
        let before = chunk(b"wave", &wave);
        let audio = [&frame[..], &frame[..]].concat();
        let bytes = aiff(true, 1, 0, 16, 8000, Some(b"QDMC"), &audio, &before);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 4096));
        let lsb = |v: f32| (v * 32768.0).round() as i32;
        for (i, expected) in [
            (0usize, 0i32),
            (50, 880),
            (100, -114),
            (300, 2632),
            (500, -6600),
            (800, -10457),
            (1000, 7206),
            (1500, 13910),
            (2000, -3019),
            (2047, 32767),
            (2048, 12637),
            (2100, 17605),
            (2500, 409),
            (3000, 14927),
            (3500, 9982),
            (4000, 13635),
            (4095, 6145),
        ] {
            assert!(
                (lsb(a.samples[i]) - expected).abs() <= 4,
                "sample {i}: {} vs {expected}",
                lsb(a.samples[i])
            );
        }
        // Extradata channels/rate override COMM (as ffmpeg's qdmc init does).
        let bytes = aiff(true, 2, 0, 16, 44100, Some(b"QDMC"), &audio, &before);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 4096));
        // Missing or too-short wave, zero block_align, bad channels/FFT are refused.
        assert!(decode_aiff(&aiff(true, 1, 0, 16, 8000, Some(b"QDMC"), &audio, &[])).is_err());
        let short = chunk(b"wave", &wave[..44]);
        assert!(decode_aiff(&aiff(true, 1, 0, 16, 8000, Some(b"QDMC"), &audio, &short)).is_err());
        for bad in [
            wave_qdmc(1, 8000, 2000, 64, 128, 0),
            wave_qdmc(3, 8000, 2000, 64, 128, 128),
            wave_qdmc(1, 8000, 2000, 200, 128, 128),
        ] {
            let before = chunk(b"wave", &bad);
            assert!(decode_aiff(&aiff(true, 1, 0, 16, 8000, Some(b"QDMC"), &[], &before)).is_err());
        }
        // A frame error on the first frame is an error; after a decoded frame ffmpeg ends
        // the stream and keeps the frames it already produced.
        let mut bad_label = frame.clone();
        bad_label[0] = b'X';
        let mut bad_sum = frame.clone();
        bad_sum[4] ^= 1;
        assert!(decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            8000,
            Some(b"QDMC"),
            &bad_label,
            &before
        ))
        .is_err());
        assert!(decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            8000,
            Some(b"QDMC"),
            &bad_sum,
            &before
        ))
        .is_err());
        assert!(decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            8000,
            Some(b"QDMC"),
            &frame[..127],
            &before
        ))
        .is_err());
        let partial = [&frame[..], &frame[..20]].concat();
        let a = decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            8000,
            Some(b"QDMC"),
            &partial,
            &before,
        ))
        .unwrap();
        assert_eq!(a.frames(), 2048);
        let late_bad = [&frame[..], &bad_label[..]].concat();
        let a = decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            8000,
            Some(b"QDMC"),
            &late_bad,
            &before,
        ))
        .unwrap();
        assert_eq!(a.frames(), 2048);
        // Empty SSND with valid extradata decodes as zero frames; block_align above 4096
        // fails the demuxer in ffmpeg and yields no audio.
        let a = decode_aiff(&aiff(true, 1, 0, 16, 8000, Some(b"QDMC"), &[], &before)).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 8000, 0));
        let big = wave_qdmc(1, 8000, 2000, 64, 128, 4097);
        let before_big = chunk(b"wave", &big);
        let a = decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            8000,
            Some(b"QDMC"),
            &frame,
            &before_big,
        ))
        .unwrap();
        assert_eq!(a.frames(), 0);
    }

    #[test]
    fn aiff_qdm2_decodes_like_ffmpeg() {
        // ffmpeg 6.1.1's qdm2 decode of a 512-byte structured packet (fft 256, mono,
        // group size 512, bitrate 128000): 512 int16 samples, max amplitude 22149.
        // Values are ffmpeg's int16 output at every 32nd sample; tolerance <= 4 LSB.
        let frame: Vec<u8> = [
            "027fce570914781cf138e271c4e388c7118f231e473c8e781c018a0155781c01",
            "0000c84c66329399cc64263399c94c66329399cc64263399c94c66329399cc64",
            "263399c94c66f5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff557",
            "7ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5",
            "577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577f",
            "f5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff557",
            "7ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5",
            "577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577f",
            "f5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff557",
            "7ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5",
            "577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577ff5577f",
            "f5577ff5577ff5577ff5577ff5577ff5577f0000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
        ]
        .concat()
        .as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect();
        assert_eq!(frame.len(), 512);
        let wave_qdm2 = |ch: u32, rate: u32, bitrate: u32, gs: u32, fft: u32, ck: u32, ba: u32| {
            let mut e = Vec::new();
            e.extend_from_slice(b"frmaQDM2");
            e.extend_from_slice(&36u32.to_be_bytes());
            e.extend_from_slice(b"QDCA");
            e.extend_from_slice(&0u32.to_be_bytes());
            e.extend_from_slice(&ch.to_be_bytes());
            e.extend_from_slice(&rate.to_be_bytes());
            e.extend_from_slice(&bitrate.to_be_bytes());
            e.extend_from_slice(&gs.to_be_bytes());
            e.extend_from_slice(&fft.to_be_bytes());
            e.extend_from_slice(&ck.to_be_bytes());
            e.extend_from_slice(&ba.to_be_bytes());
            assert_eq!(e.len(), 48);
            e
        };
        let wave = wave_qdm2(1, 44100, 128000, 512, 256, 512, 512);
        let before = chunk(b"wave", &wave);
        let bytes = aiff(true, 1, 0, 16, 44100, Some(b"QDM2"), &frame, &before);
        let a = decode_aiff(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 44100, 512));
        let lsb = |v: f32| (v * 32768.0).round() as i32;
        for (i, expected) in [
            (0usize, 0i32),
            (32, -1786),
            (64, -3509),
            (96, 19305),
            (128, -12816),
            (160, 12279),
            (192, -4948),
            (224, -4793),
            (256, -1201),
            (288, -752),
            (320, 1433),
            (352, 2538),
            (384, 8945),
            (416, -727),
            (448, 1493),
            (480, -8967),
        ] {
            assert!(
                (lsb(a.samples[i]) - expected).abs() <= 4,
                "sample {i}: {} vs {expected}",
                lsb(a.samples[i])
            );
        }
        // Refusals match ffmpeg: missing wave, channels 3, bad FFT, checksum 1.
        assert!(decode_aiff(&aiff(true, 1, 0, 16, 44100, Some(b"QDM2"), &frame, &[])).is_err());
        let ch3 = wave_qdm2(3, 44100, 128000, 1024, 256, 512, 512);
        assert!(decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            44100,
            Some(b"QDM2"),
            &frame,
            &chunk(b"wave", &ch3)
        ))
        .is_err());
        // Wave sample_rate 0 or > i32::MAX is refused (ffmpeg accepts 1..=i32::MAX only).
        for bad_rate in [0u32, 0x8000_0000, 0xffff_ffff] {
            let w = wave_qdm2(1, bad_rate, 128000, 512, 256, 512, 512);
            assert!(decode_aiff(&aiff(
                true,
                1,
                0,
                16,
                44100,
                Some(b"QDM2"),
                &frame,
                &chunk(b"wave", &w)
            ))
            .is_err());
        }
        // block_align > checksum_size: each block_align packet decodes only
        // floor(block_align / checksum_size) frames; the trailing bytes are ignored and
        // the next packet starts at the block_align boundary.
        let wide = wave_qdm2(1, 44100, 128000, 512, 256, 512, 768);
        let mut one_block = frame.clone();
        one_block.resize(768, 0);
        let mut audio_two_blocks = one_block.clone();
        audio_two_blocks.extend_from_slice(&one_block);
        let a = decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            44100,
            Some(b"QDM2"),
            &audio_two_blocks,
            &chunk(b"wave", &wide),
        ))
        .unwrap();
        assert_eq!(a.frames(), 1024);
        // block_align < checksum_size: every demux packet is too short, refused.
        let narrow = wave_qdm2(1, 44100, 128000, 512, 256, 512, 64);
        assert!(decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            44100,
            Some(b"QDM2"),
            &frame[..128],
            &chunk(b"wave", &narrow)
        ))
        .is_err());
        let bad_fft = wave_qdm2(1, 44100, 128000, 1024, 100, 512, 512);
        assert!(decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            44100,
            Some(b"QDM2"),
            &frame,
            &chunk(b"wave", &bad_fft)
        ))
        .is_err());
        // Empty SSND is zero frames; trailing partial packet after a frame keeps the frame.
        let a = decode_aiff(&aiff(true, 1, 0, 16, 44100, Some(b"QDM2"), &[], &before)).unwrap();
        assert_eq!((a.channels, a.sample_rate, a.frames()), (1, 44100, 0));
        let partial = [&frame[..], &frame[..10]].concat();
        let a = decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            44100,
            Some(b"QDM2"),
            &partial,
            &before,
        ))
        .unwrap();
        assert_eq!(a.frames(), 512);
        let only_partial = decode_aiff(&aiff(
            true,
            1,
            0,
            16,
            44100,
            Some(b"QDM2"),
            &frame[..10],
            &before,
        ));
        assert!(only_partial.is_err());
    }

    #[test]
    fn aiff_qdm2_truncated_wave_extradata_is_refused_like_ffmpeg() {
        // ffmpeg 6.1.1: "Failed to read extradata of size 48" when the file ends inside
        // the QDM2 wave chunk (it used to panic here slicing past EOF).
        let wave = chunk(b"wave", &[0u8; 48]);
        let mut bytes = aiff(true, 1, 0, 16, 44100, Some(b"QDM2"), &[], &wave);
        let wave_at = bytes
            .windows(4)
            .position(|w| w == b"wave")
            .expect("wave chunk");
        bytes.truncate(wave_at + 8 + 20);
        assert!(decode_aiff(&bytes).is_err());
    }

    #[test]
    fn id3_prefixed_aiff_decodes_like_ffmpeg() {
        let data = aiff(false, 1, 4, 16, 8000, None, &[0, 1, 0, 2, 0, 3, 0, 4], &[]);
        let expected = decode_aiff(&data).expect("plain aiff");
        let mut tagged = b"ID3\x03\x00\x00\x00\x00\x00\x04".to_vec();
        tagged.extend_from_slice(&[0u8; 4]);
        tagged.extend_from_slice(&data);
        let got = decode_aiff(&tagged).expect("id3-prefixed aiff");
        assert_eq!(got.samples, expected.samples);
        assert_eq!((got.channels, got.sample_rate), (1, 8000));
    }
}

#[cfg(test)]
mod w64_tests {
    use super::*;

    fn id3_tag(size: usize) -> Vec<u8> {
        let mut t = b"ID3".to_vec();
        t.extend_from_slice(&[3, 0, 0]);
        t.extend_from_slice(&[
            ((size >> 21) & 0x7f) as u8,
            ((size >> 14) & 0x7f) as u8,
            ((size >> 7) & 0x7f) as u8,
            (size & 0x7f) as u8,
        ]);
        t.extend(vec![0u8; size]);
        t
    }

    fn w64_chunk(id: &[u8; 16], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(id);
        out.extend_from_slice(&((24 + body.len()) as u64).to_le_bytes());
        out.extend_from_slice(body);
        while !out.len().is_multiple_of(8) {
            out.push(0);
        }
        out
    }

    fn w64_fmt(channels: u16, rate: u32, bits: u16) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&1u16.to_le_bytes()); // PCM
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits / 8)).to_le_bytes());
        fmt.extend_from_slice(&(channels * (bits / 8)).to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        fmt
    }

    fn w64_file(fmt: &[u8], data: &[u8]) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&w64_chunk(&W64_FMT, fmt));
        body.extend_from_slice(&w64_chunk(&W64_DATA, data));
        let mut out = Vec::new();
        out.extend_from_slice(&W64_RIFF);
        out.extend_from_slice(&((40 + body.len()) as u64).to_le_bytes());
        out.extend_from_slice(&W64_WAVE);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn w64_pcm_decodes_the_same_as_wav() {
        let pcm: [i16; 4] = [0, 16384, -16384, -32768];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let bytes = w64_file(&w64_fmt(1, 22050, 16), &data);
        let a = decode_w64(&bytes).unwrap();
        assert_eq!((a.channels, a.sample_rate), (1, 22050));
        assert_eq!(
            a.samples,
            pcm.iter().map(|&s| s as f32 / 32768.0).collect::<Vec<_>>()
        );
    }

    #[test]
    fn w64_g711_ignores_declared_bits_and_block_align_like_ffmpeg() {
        // ffmpeg's w64 path selects G.711 from the tag alone: all 12 bytes decode as samples.
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&6u16.to_le_bytes()); // A-law
        fmt.extend_from_slice(&1u16.to_le_bytes());
        fmt.extend_from_slice(&8000u32.to_le_bytes());
        fmt.extend_from_slice(&16000u32.to_le_bytes());
        fmt.extend_from_slice(&2u16.to_le_bytes()); // block_align disagrees
        fmt.extend_from_slice(&16u16.to_le_bytes()); // bits disagrees
        let data: Vec<u8> = (0u8..12).collect();
        let bytes = w64_file(&fmt, &data);
        let a = decode_w64(&bytes).expect("G.711 W64 decodes regardless of declared bits");
        assert_eq!((a.channels, a.sample_rate), (1, 8000));
        let want: Vec<f32> = data
            .iter()
            .map(|&b| alaw_to_i16(b) as f32 / 32768.0)
            .collect();
        assert_eq!(a.samples, want);
    }

    #[test]
    fn w64_rejects_a_top_level_size_below_72_like_ffmpeg() {
        // ffmpeg 6.1.1 rejects a Wave64 whose header riff size is under 72 bytes
        // (16+8+16+8+16+8); larger values, even past EOF, are accepted and ignored.
        let pcm: [i16; 4] = [0, 16384, -16384, -32768];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let full = w64_file(&w64_fmt(1, 22050, 16), &data);
        for size in [0u64, 40, 71] {
            let mut bytes = full.clone();
            bytes[16..24].copy_from_slice(&size.to_le_bytes());
            assert!(
                decode_w64(&bytes).is_err(),
                "riff size {size} must be refused"
            );
        }
        for size in [72u64, full.len() as u64, 1_000_000_000] {
            let mut bytes = full.clone();
            bytes[16..24].copy_from_slice(&size.to_le_bytes());
            let a = decode_w64(&bytes).expect("riff size at or above 72 is accepted");
            assert_eq!(a.frames(), 4, "riff size {size}");
        }
    }

    #[test]
    fn w64_cut_inside_the_fmt_chunk_is_refused_not_panicked() {
        // A Wave64 cut after the fmt guid but before its body used to slice past EOF and
        // panic (`range start index 64 out of range for slice of length 60`). ffmpeg 6.1.1
        // refuses these prefixes too (exit 183/187, sample rate 0 / EOF).
        let pcm: [i16; 4] = [0, 16384, -16384, -32768];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let full = w64_file(&w64_fmt(1, 22050, 16), &data);
        // The fmt chunk starts at 40: guid 40..56, size 56..64, body 64..80.
        for cut in 40..=80 {
            assert!(
                decode_w64(&full[..cut]).is_err(),
                "cut at {cut} must be refused"
            );
        }
        for cut in 0..full.len() {
            let _ = decode_w64(&full[..cut]);
        }
        assert_eq!(decode_w64(&full).unwrap().frames(), 4);
    }

    #[test]
    fn id3_prefixed_wav_decodes_from_bytes_and_disk_like_untagged() {
        let pcm: [i16; 8] = [0, 1024, 2048, 3072, -1024, -2048, -3072, -4096];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut plain = Vec::new();
        plain.extend_from_slice(b"RIFF");
        plain.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        plain.extend_from_slice(b"WAVEfmt ");
        plain.extend_from_slice(&16u32.to_le_bytes());
        plain.extend_from_slice(&w64_fmt(1, 22050, 16));
        plain.extend_from_slice(b"data");
        plain.extend_from_slice(&(data.len() as u32).to_le_bytes());
        plain.extend_from_slice(&data);
        let expected = decode_wav(std::io::Cursor::new(plain.clone())).unwrap();
        let mut tagged = id3_tag(64);
        tagged.extend_from_slice(&plain);
        let from_bytes = read_audio_bytes(tagged.clone(), "wav").expect("tagged WAV bytes");
        assert_eq!(from_bytes.samples, expected.samples);
        let path =
            std::env::temp_dir().join(format!("gk-audio-id3-wav-{}.wav", std::process::id()));
        std::fs::write(&path, &tagged).unwrap();
        let from_disk = read_wav(&path).expect("tagged WAV from disk");
        let _ = std::fs::remove_file(&path);
        assert_eq!(from_disk.samples, expected.samples);
    }

    #[test]
    fn id3_prefixed_w64_decodes_from_bytes_and_disk_like_untagged() {
        let pcm: [i16; 4] = [0, 16384, -16384, -32768];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let plain = w64_file(&w64_fmt(1, 22050, 16), &data);
        let expected = decode_w64(&plain).unwrap();
        let mut tagged = id3_tag(64);
        tagged.extend_from_slice(&plain);
        let from_bytes = decode_w64(&tagged).expect("tagged W64 bytes");
        assert_eq!(from_bytes.samples, expected.samples);
        let path =
            std::env::temp_dir().join(format!("gk-audio-id3-w64-{}.w64", std::process::id()));
        std::fs::write(&path, &tagged).unwrap();
        let from_disk = read_w64(&path).expect("tagged W64 from disk");
        let _ = std::fs::remove_file(&path);
        assert_eq!(from_disk.samples, expected.samples);
    }

    #[test]
    fn w64_refuses_damaged_files_and_keeps_whole_frames_of_cut_data() {
        let fmt = w64_fmt(1, 22050, 16);
        let pcm: [i16; 5] = [1, 2, 3, 4, 5];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut cut = w64_file(&fmt, &data);
        cut.truncate(cut.len() - 9); // three whole frames and one byte left
        assert_eq!(decode_w64(&cut).unwrap().frames(), 3);
        assert!(decode_w64(b"not a w64 file").is_err());
        let mut missing_data = w64_file(&fmt, &data);
        missing_data.truncate(40 + w64_chunk(&W64_FMT, &fmt).len());
        assert!(decode_w64(&missing_data).is_err());
    }

    fn w64_raw_chunk(id: &[u8; 16], declared: u64, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(id);
        out.extend_from_slice(&declared.to_le_bytes());
        out.extend_from_slice(body);
        while !out.len().is_multiple_of(8) {
            out.push(0);
        }
        out
    }

    fn w64_join(riff_size: u64, chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = chunks.iter().flatten().copied().collect();
        let mut out = Vec::new();
        out.extend_from_slice(&W64_RIFF);
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(&W64_WAVE);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn w64_small_chunk_after_data_resumes_at_later_data_like_ffmpeg() {
        let fmt = w64_fmt(1, 22050, 16);
        let mut junk = *b"junk____________";
        junk[4..].copy_from_slice(&W64_FMT[4..]);
        let a: [i16; 4] = [10, 20, 30, 40];
        let b: [i16; 2] = [50, 60];
        let c: [i16; 6] = [70, 80, 90, 100, 110, 120];
        let bytes_of = |v: &[i16]| -> Vec<u8> { v.iter().flat_map(|s| s.to_le_bytes()).collect() };
        let fmt_chunk = w64_chunk(&W64_FMT, &fmt);

        // fmt, data A, junk(size 24 empty), data C -> ffmpeg emits A then C.
        let mut chunks = vec![
            fmt_chunk.clone(),
            w64_chunk(&W64_DATA, &bytes_of(&a)),
            w64_raw_chunk(&junk, 24, &[]),
            w64_chunk(&W64_DATA, &bytes_of(&c)),
        ];
        let body_len: usize = chunks.iter().map(Vec::len).sum();
        let file = w64_join(40 + body_len as u64, &chunks);
        let got: Vec<i16> = decode_w64(&file)
            .unwrap()
            .samples
            .iter()
            .map(|&s| (s * 32768.0).round() as i16)
            .collect();
        assert_eq!(got, [10, 20, 30, 40, 70, 80, 90, 100, 110, 120]);

        // fmt, data A, junk(size 23 empty), data B -> ffmpeg emits A then B.
        chunks = vec![
            fmt_chunk,
            w64_chunk(&W64_DATA, &bytes_of(&a)),
            w64_raw_chunk(&junk, 23, &[]),
            w64_chunk(&W64_DATA, &bytes_of(&b)),
        ];
        let body_len: usize = chunks.iter().map(Vec::len).sum();
        let file = w64_join(40 + body_len as u64, &chunks);
        let got: Vec<i16> = decode_w64(&file)
            .unwrap()
            .samples
            .iter()
            .map(|&s| (s * 32768.0).round() as i16)
            .collect();
        assert_eq!(got, [10, 20, 30, 40, 50, 60]);
    }

    #[test]
    fn w64_24bit_with_block_align_4_is_pcm_not_audition_float_like_ffmpeg() {
        let mut fmt = w64_fmt(1, 8000, 24);
        fmt[12..14].copy_from_slice(&4u16.to_le_bytes());
        let data = vec![0u8; 32];
        let file = w64_file(&fmt, &data);
        let a = decode_w64(&file).unwrap();
        assert_eq!((a.channels, a.sample_rate), (1, 8000));
        assert_eq!(
            a.samples.len(),
            10,
            "24-bit PCM in 32 bytes is ten 3-byte samples"
        );
    }

    #[test]
    fn w64_duplicate_fmt_keeps_the_last_chunk_like_ffmpeg() {
        let data: Vec<u8> = [0u8, 64, 0, 192].to_vec();
        let build = |first: Vec<u8>, second: Vec<u8>| {
            let chunks = [
                w64_chunk(&W64_FMT, &first),
                w64_chunk(&W64_FMT, &second),
                w64_chunk(&W64_DATA, &data),
            ];
            let body_len: usize = chunks.iter().map(Vec::len).sum();
            w64_join(40 + body_len as u64, &chunks)
        };
        // 16-bit first, 8-bit last: the 4-byte data yields four 8-bit samples.
        let last8 = build(w64_fmt(1, 22050, 16), w64_fmt(1, 22050, 8));
        assert_eq!(decode_w64(&last8).unwrap().samples.len(), 4);
        // 8-bit first, 16-bit last: the 4-byte data yields two 16-bit samples.
        let last16 = build(w64_fmt(1, 22050, 8), w64_fmt(1, 22050, 16));
        assert_eq!(decode_w64(&last16).unwrap().samples.len(), 2);
    }

    #[test]
    fn w64_odd_fmt_body_misaligns_the_walk_like_ffmpeg() {
        let fmt = w64_fmt(1, 22050, 16);
        let pcm: [i16; 4] = [10, 20, 30, 40];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        for n in [15usize, 17] {
            let mut body = fmt.clone();
            body.resize(n, 0);
            let fmt_chunk = w64_raw_chunk(&W64_FMT, (24 + n) as u64, &body);
            let file = w64_join(
                40 + (fmt_chunk.len() + w64_chunk(&W64_DATA, &data).len()) as u64,
                &[fmt_chunk, w64_chunk(&W64_DATA, &data)],
            );
            assert!(decode_w64(&file).is_err(), "fmt body {n} must be refused");
        }
    }

    #[test]
    fn w64_fmt_body_size_uses_the_low_32_bits_and_never_allocates_it_like_ffmpeg() {
        let fmt = w64_fmt(1, 22050, 16);
        let pcm: [i16; 4] = [10, 20, 30, 40];
        let data: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        // ffmpeg passes `size - 24` as an int: high bits are dropped, so this reads as a
        // 16-byte fmt body and decodes the intact fmt chunk, as ffmpeg 6.1.1 does.
        let high = w64_raw_chunk(&W64_FMT, (1u64 << 32) + 24 + fmt.len() as u64, &fmt);
        let file = w64_join(
            40 + (high.len() + w64_chunk(&W64_DATA, &data).len()) as u64,
            &[high, w64_chunk(&W64_DATA, &data)],
        );
        assert_eq!(decode_w64(&file).unwrap().frames(), 4);
        // A huge declared body whose low word is also large is refused, not allocated
        // (0xd6_0000_0028 asked for ~919 GB before this check).
        let huge = w64_raw_chunk(&W64_FMT, 0xd6_0000_0400, &fmt);
        let refused = w64_join(
            40 + (huge.len() + w64_chunk(&W64_DATA, &data).len()) as u64,
            &[huge, w64_chunk(&W64_DATA, &data)],
        );
        assert!(decode_w64(&refused).is_err());
        // Low word below 24 becomes a negative int size and rejects.
        let negative = w64_raw_chunk(&W64_FMT, (1u64 << 32) + 24, &fmt);
        let refused = w64_join(
            40 + (negative.len() + w64_chunk(&W64_DATA, &data).len()) as u64,
            &[negative, w64_chunk(&W64_DATA, &data)],
        );
        assert!(decode_w64(&refused).is_err());
    }
}

#[cfg(test)]
mod trailing_tag_tests {
    use super::*;

    fn id3v2_tag(payload: &[u8]) -> Vec<u8> {
        let n = payload.len();
        let mut t = b"ID3\x03\x00\x00".to_vec();
        t.extend_from_slice(&[
            ((n >> 21) & 0x7f) as u8,
            ((n >> 14) & 0x7f) as u8,
            ((n >> 7) & 0x7f) as u8,
            (n & 0x7f) as u8,
        ]);
        t.extend_from_slice(payload);
        t
    }

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/reference/decode")
                .join(name),
        )
        .expect("read fixture")
    }

    #[test]
    fn flac_ignores_trailing_tags_and_junk_like_ffmpeg() {
        let base = fixture("F1.flac");
        let expected = read_flac_bytes(&base).expect("base flac");
        let mut variants: Vec<Vec<u8>> = Vec::new();
        // ID3v1 (128 bytes at the end).
        let mut v = base.clone();
        v.extend_from_slice(b"TAG");
        v.extend_from_slice(&[b'X'; 125]);
        variants.push(v);
        // APEv2 footer with a header (size counts items and footer, not the header).
        let mut ape = base.clone();
        ape.extend_from_slice(b"APETAGEX");
        ape.extend_from_slice(&2000u32.to_le_bytes());
        ape.extend_from_slice(&32u32.to_le_bytes());
        ape.extend_from_slice(&0u32.to_le_bytes());
        ape.extend_from_slice(&0u32.to_le_bytes()); // flags: footer only, no header
        ape.extend_from_slice(&[0u8; 8]);
        variants.push(ape);
        // ID3v2.4 tag appended with its footer.
        let mut v = base.clone();
        v.extend_from_slice(&id3v2_tag(b"abcd")[..10]);
        v.extend_from_slice(b"abcd");
        v.extend_from_slice(b"3DI\x04\x00\x00\x00\x00\x00\x04");
        variants.push(v);
        // Arbitrary trailing junk with no tag structure.
        let mut v = base.clone();
        v.extend_from_slice(b"GARBAGE_TRAILING");
        v.extend((0..=255u8).collect::<Vec<_>>());
        v.extend((0..=255u8).collect::<Vec<_>>());
        variants.push(v);
        for (i, v) in variants.into_iter().enumerate() {
            let got = read_flac_bytes(&v).unwrap_or_else(|e| panic!("variant {i}: {e}"));
            assert_eq!(got.samples, expected.samples, "variant {i}");
            assert_eq!(
                (got.channels, got.sample_rate),
                (expected.channels, expected.sample_rate)
            );
        }
    }

    fn read_flac_bytes(data: &[u8]) -> Result<Audio, AudioError> {
        read_audio_bytes(data.to_vec(), "flac")
    }

    #[test]
    fn flac_cut_inside_a_frame_decodes_complete_frames_like_ffmpeg() {
        let base = fixture("F1.flac");
        let full = read_flac_bytes(&base).expect("base flac");
        for (cut, frames) in [(base.len() - 1, 69120usize), (base.len() / 2, 25344usize)] {
            let got = read_flac_bytes(&base[..cut]).unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), frames, "cut {cut}");
            assert_eq!(got.channels, full.channels);
            assert_eq!(got.sample_rate, full.sample_rate);
            assert_eq!(
                got.samples,
                full.samples[..frames * full.channels as usize],
                "cut {cut} samples"
            );
        }
    }

    fn flac_first_frame(data: &[u8]) -> usize {
        (0..data.len())
            .find(|&p| {
                flac_frame_info(data, p).is_some_and(|i| {
                    i.sample_rate.is_some() && i.bits.is_some() && (1..=8).contains(&i.channels)
                })
            })
            .expect("first FLAC frame header")
    }

    #[test]
    fn flac_raw_frames_ignore_trailing_junk_and_truncation_like_ffmpeg() {
        let base = fixture("F1.flac");
        let full = read_flac_bytes(&base).expect("base flac");
        assert_eq!(full.frames(), 70560);
        let first = flac_first_frame(&base);
        assert_eq!(first, 8288);
        let raw = &base[first..];
        let raw_full = read_flac_bytes(raw).expect("raw frames");
        assert_eq!(raw_full.frames(), full.frames());
        assert_eq!(raw_full.samples, full.samples);
        // Trailing junk or tags after the last complete frame: ffmpeg keeps every 1440-sample
        // frame; gk used to drop the final one when symphonia extended it into the junk.
        let mut id3v1 = b"TAG".to_vec();
        id3v1.extend_from_slice(&[b'X'; 125]);
        for (name, suffix) in [
            ("one byte", b"X".to_vec()),
            ("100 bytes", vec![b'X'; 100]),
            ("ID3v1", id3v1),
        ] {
            let mut v = raw.to_vec();
            v.extend_from_slice(&suffix);
            let got = read_flac_bytes(&v).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(got.frames(), full.frames(), "{name}");
            assert_eq!(got.samples, full.samples, "{name}");
        }
        // A cut after complete raw frames (24 frames = 34560 samples) decodes those frames, not
        // 24 minus the one the demuxer dropped.
        let cut = &base[..22928];
        let got = read_flac_bytes(&cut[first..]).expect("raw cut");
        assert_eq!(got.frames(), 34560);
        assert_eq!(got.samples, full.samples[..34560 * got.channels as usize]);
        // A cut inside the first frame has no complete frame: ffmpeg fails (invalid residual)
        // and gk must not report a valid empty stream.
        for (name, data) in [
            ("magic cut in first frame", base[..first + 300].to_vec()),
            ("raw cut in first frame", base[first..first + 300].to_vec()),
        ] {
            let err = read_flac_bytes(&data)
                .err()
                .unwrap_or_else(|| panic!("{name}: decoded as valid audio"));
            assert!(
                err.plain().contains("not a readable .flac file"),
                "{name}: unexpected error: {err}"
            );
        }
        // A valid FLAC with metadata and no complete frame decodes as an empty stream like
        // ffmpeg, whatever STREAMINFO's total samples says. ffmpeg starts a frame (and then
        // fails) only with at least 10 bytes of a parseable frame header after the metadata;
        // fewer than 10 bytes decode as empty.
        let empty = flac_synthetic_header(16, 22050, 1, 16);
        let got = read_flac_bytes(&empty).expect("empty FLAC");
        assert_eq!((got.frames(), got.channels, got.sample_rate), (0, 1, 22050));
        let mut id3v1 = b"TAG".to_vec();
        id3v1.extend_from_slice(&[b'X'; 125]);
        let mut meta_cases = vec![
            ("metadata only", base[..first].to_vec()),
            ("metadata plus junk byte", [&base[..first], b"X"].concat()),
            (
                "metadata plus 100 junk bytes",
                [&base[..first], &[b'X'; 100]].concat(),
            ),
            (
                "metadata plus ID3v1",
                [&base[..first], id3v1.as_slice()].concat(),
            ),
            (
                "metadata plus ID3v2 header",
                [&base[..first], b"ID3\x03\x00\x00\x00\x00\x00\x00"].concat(),
            ),
            ("metadata plus 1 frame byte", base[..first + 1].to_vec()),
            (
                "zero metadata plus junk",
                [flac_synthetic_header(16, 22050, 1, 16).as_slice(), b"X"].concat(),
            ),
        ];
        // A parseable first-frame header with no complete frame still fails.
        let cut_err = read_flac_bytes(&base[..first + 300])
            .err()
            .unwrap_or_else(|| panic!("cut first frame decoded as valid audio"));
        assert!(
            cut_err.plain().contains("not a readable .flac file"),
            "{cut_err}"
        );
        // The first 9 bytes include a complete 6-byte frame header but stay under ffmpeg's
        // 10-byte minimum, so they decode empty too.
        meta_cases.push(("metadata plus 6 frame bytes", base[..first + 6].to_vec()));
        meta_cases.push(("metadata plus 9 frame bytes", base[..first + 9].to_vec()));
        for (name, data) in meta_cases {
            let got = read_flac_bytes(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(
                (got.frames(), got.channels, got.sample_rate),
                (0, full.channels, full.sample_rate),
                "{name}"
            );
        }
    }

    #[test]
    fn flac_raw_frames_without_a_magic_decode_like_ffmpeg() {
        let base = fixture("F1.flac");
        let full = read_flac_bytes(&base).expect("base flac");
        assert_eq!(full.frames(), 70560);
        // ffmpeg ignores a wrong magic and decodes the frames after the metadata.
        let mut bad_magic = base.clone();
        bad_magic[..4].copy_from_slice(b"fLaX");
        // A cut that drops the magic and metadata header still carries metadata bytes before
        // the first frame; ffmpeg finds the first frame sync and decodes the same audio.
        for (name, data) in [
            ("bad magic", bad_magic),
            ("metadata tail", base[45..].to_vec()),
        ] {
            let got = read_flac_bytes(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(got.frames(), full.frames(), "{name}");
            assert_eq!(
                (got.channels, got.sample_rate),
                (full.channels, full.sample_rate)
            );
            assert_eq!(got.samples, full.samples, "{name}");
        }
    }

    #[test]
    fn flac_second_streaminfo_and_zero_max_blocksize_are_refused_like_ffmpeg() {
        let base = fixture("F1.flac");
        // base layout: STREAMINFO (4..42), comment (42..92), padding (92.. first frame 8288).
        let first = flac_first_frame(&base);
        assert_eq!(first, 8288);
        // Valid baseline still decodes.
        let full = read_flac_bytes(&base).expect("base");
        assert_eq!(full.frames(), 70560);
        // A second STREAMINFO block (last) after the original metadata: ffmpeg refuses the file
        // at open instead of decoding the frames after it.
        let mut extra = Vec::new();
        extra.extend_from_slice(b"fLaC");
        extra.extend_from_slice(&base[4..92]);
        extra.extend_from_slice(&[0x80, 0x00, 0x00, 34]);
        extra.extend_from_slice(&base[8..42]);
        extra.extend_from_slice(&base[first..]);
        let err = read_flac_bytes(&extra).expect_err("second STREAMINFO decoded as audio");
        assert!(err.plain().contains("second STREAMINFO"), "{err}");
        // STREAMINFO max_blocksize = 0: ffmpeg refuses the decoder at open.
        let mut zero_max = base.clone();
        zero_max[10..12].copy_from_slice(&0u16.to_be_bytes());
        let err = read_flac_bytes(&zero_max).expect_err("zero max_blocksize decoded as audio");
        assert!(err.plain().contains("max_blocksize 0"), "{err}");
    }

    #[test]
    fn flac_streaminfo_sample_size_mismatch_refused_like_ffmpeg() {
        let base = fixture("F1.flac");
        // STREAMINFO body at 8..42; packed rate/ch/bits/total at body offset 10 (bytes 18..26).
        let mut bad = base.clone();
        let mut packed = u64::from_be_bytes(bad[18..26].try_into().unwrap());
        packed = (packed & !(0x1F << 36)) | ((24u64 - 1) << 36);
        bad[18..26].copy_from_slice(&packed.to_be_bytes());
        let err = read_flac_bytes(&bad).expect_err("mismatched sample size decoded as audio");
        assert!(err.plain().contains("sample size 24"), "{err}");
        // Matching sample sizes still decode.
        assert_eq!(read_flac_bytes(&base).expect("base").frames(), 70560);
    }

    #[test]
    fn flac_broken_metadata_chain_with_frames_decodes_empty_like_ffmpeg() {
        let base = fixture("F1.flac");
        let full = read_flac_bytes(&base).expect("base");
        assert_eq!(full.frames(), 70560);
        // Padding block with its last flag cleared: the metadata walk reads the first frame
        // bytes as a metadata header whose declared size runs past EOF.
        let mut missing_last = Vec::new();
        missing_last.extend_from_slice(b"fLaC");
        missing_last.extend_from_slice(&base[4..92]);
        missing_last.push(0x01);
        missing_last.extend_from_slice(&base[93..]);
        // Padding block declaring 100000 bytes (header at 92..96), keeping its last flag.
        let mut pad_huge = base.clone();
        pad_huge[93..96].copy_from_slice(&[0x01, 0x86, 0xa0]);
        for (name, data) in [
            ("missing last flag", missing_last),
            ("pad size huge", pad_huge),
        ] {
            let got = read_flac_bytes(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(got.frames(), 0, "{name}");
            assert_eq!(
                (got.channels, got.sample_rate),
                (full.channels, full.sample_rate),
                "{name}"
            );
        }
    }

    #[test]
    fn flac_streaminfo_max_blocksize_drops_oversized_frames_like_ffmpeg() {
        let base = fixture("F1.flac");
        let full = read_flac_bytes(&base).expect("base");
        assert_eq!(full.frames(), 70560);
        // F1 has thirty 2304-sample frames and a final 1440-sample frame. STREAMINFO body
        // offsets 0..2 min_blocksize, 2..4 max_blocksize (bytes 10..12).
        // max 1440 < 2304: ffmpeg rejects the 2304-sample frames ("blocksize 2304 > 1440")
        // and hands the decoder only the final 1440-sample frame.
        let mut capped = base.clone();
        capped[8..10].copy_from_slice(&8192u16.to_be_bytes());
        capped[10..12].copy_from_slice(&1440u16.to_be_bytes());
        let got = read_flac_bytes(&capped).expect("capped flac");
        assert_eq!(got.frames(), 1440);
        assert_eq!(
            (got.channels, got.sample_rate),
            (full.channels, full.sample_rate)
        );
        let tail = &full.samples[full.samples.len() - 1440 * full.channels as usize..];
        assert_eq!(got.samples, tail);
        // A max equal to the frame size keeps every frame.
        let mut ok = base.clone();
        ok[10..12].copy_from_slice(&2304u16.to_be_bytes());
        let got = read_flac_bytes(&ok).expect("max 2304");
        assert_eq!(got.frames(), 70560);
        assert_eq!(got.samples, full.samples);
        // A max below the shortest frame (1440) leaves nothing to decode, and ffmpeg fails.
        let mut none = base.clone();
        none[10..12].copy_from_slice(&1439u16.to_be_bytes());
        let err = read_flac_bytes(&none).expect_err("all frames over max decoded as audio");
        assert!(err.plain().contains("max_blocksize 1439"), "{err}");
        // max_blocksize 1..=15 is refused at decoder open like ffmpeg (minimum 16).
        let mut tiny = base.clone();
        tiny[10..12].copy_from_slice(&15u16.to_be_bytes());
        let err = read_flac_bytes(&tiny).expect_err("max_blocksize 15 decoded as audio");
        assert!(err.plain().contains("max_blocksize 15"), "{err}");
    }

    #[test]
    fn flac_frame_walk_ignores_early_crc16_zero_in_payload() {
        fn crc8(bytes: &[u8]) -> u8 {
            let mut crc = 0u8;
            for &b in bytes {
                crc ^= b;
                for _ in 0..8 {
                    crc = if crc & 0x80 != 0 {
                        (crc << 1) ^ 0x07
                    } else {
                        crc << 1
                    };
                }
            }
            crc
        }
        // 16-sample mono 16-bit fixed-blocksize VERBATIM frame at 44100 Hz (blocksize code 6,
        // sample-rate code 9 in the header, 16 as the extra blocksize byte).
        fn frame(number: u8, samples: &[i16; 16]) -> Vec<u8> {
            let mut f = vec![0xFF, 0xF8, 0x69, 0x08, number, 15];
            f.push(crc8(&f));
            f.push(0x02);
            for &s in samples {
                f.extend_from_slice(&s.to_be_bytes());
            }
            let mut crc = 0u16;
            for &b in &f {
                crc = flac_crc16(crc, b);
            }
            f.extend_from_slice(&crc.to_be_bytes());
            f
        }
        // The CRC-16 hits zero about once per 64 KiB of payload. Find a first sample value whose
        // frame reaches zero before its footer; the walker must keep scanning to the real end.
        let mut samples = [0i16; 16];
        let mut early = None;
        for v in 0u16..=u16::MAX {
            samples[0] = v as i16;
            let f = frame(0, &samples);
            let mut crc = 0u16;
            for (j, &b) in f.iter().enumerate() {
                crc = flac_crc16(crc, b);
                if crc == 0 && j >= 6 && j + 1 < f.len() - 1 {
                    early = Some((v as i16, j + 1));
                    break;
                }
            }
            if early.is_some() {
                break;
            }
        }
        let (first_sample, early_end) = early.expect("no early CRC-16 zero found");
        samples[0] = first_sample;
        let f1 = frame(0, &samples);
        assert!(flac_frame_header_len(&f1, early_end).is_none());
        let f2 = frame(1, &[100; 16]);
        let raw = [f1.as_slice(), f2.as_slice()].concat();
        assert_eq!(flac_frames_last_end(&raw, 0), Some(raw.len()));
        let got = read_flac_bytes(&raw).expect("raw frames with an early CRC zero");
        assert_eq!(
            (got.frames(), got.channels, got.sample_rate),
            (32, 1, 44100)
        );
        // Trailing junk after the last frame still leaves both frames intact.
        let raw_len = raw.len();
        let mut junked = raw;
        junked.extend_from_slice(b"junk");
        assert_eq!(flac_frames_last_end(&junked, 0), Some(raw_len));
        let got = read_flac_bytes(&junked).expect("raw frames plus trailing junk");
        assert_eq!(got.frames(), 32);
    }

    #[test]
    fn ogg_truncated_page_decodes_complete_pages_and_rejects_junk_prefix_like_ffmpeg() {
        let base = fixture("F1.ogg");
        let full = read_audio_bytes(base.clone(), "ogg").expect("base ogg");
        // One byte cut: the final EOS page is incomplete; complete pages decode (66432 frames).
        let got = read_audio_bytes(base[..base.len() - 1].to_vec(), "ogg").expect("cut ogg");
        assert_eq!(got.frames(), 66432);
        assert_eq!(got.samples, full.samples[..66432 * got.channels as usize]);
        // Cut after the first complete audio page (graph page 2 ends at byte 5321): 21888 frames.
        let got = read_audio_bytes(base[..5321].to_vec(), "ogg").expect("one audio page");
        assert_eq!(got.frames(), 21888);
        assert_eq!(got.samples, full.samples[..21888 * got.channels as usize]);
        // Cut inside the first audio page: ffmpeg sees only headers and fails; so does gk.
        assert!(read_audio_bytes(base[..base.len() / 2].to_vec(), "ogg").is_err());
        // Opus cut one byte: its only audio page is incomplete, so no audio remains (error).
        let opus = fixture("opus_trim.ogg");
        assert!(read_audio_bytes(opus[..opus.len() - 1].to_vec(), "ogg").is_err());
        // Junk before the first Ogg page is rejected (ffmpeg rejects it), ID3v2 is accepted.
        let mut junk = b"JUNKJUNK".to_vec();
        junk.extend_from_slice(&base);
        assert!(read_audio_bytes(junk, "ogg").is_err());
        let mut tagged = id3v2_tag(&[0u8; 4]);
        tagged.extend_from_slice(&base);
        let tagged_audio = read_audio_bytes(tagged, "ogg").expect("tagged ogg");
        assert_eq!(tagged_audio.frames(), full.frames());
        assert_eq!(tagged_audio.samples.len(), full.samples.len());
    }

    #[test]
    fn aac_truncated_adts_decodes_complete_frames_like_ffmpeg() {
        let base = fixture("F1.aac");
        let full = read_audio_bytes(base.clone(), "aac").expect("base aac");
        // One byte cut: the final ADTS frame is incomplete; complete frames decode (70656).
        for (cut, frames) in [(base.len() - 1, 70656usize), (base.len() / 2, 34816usize)] {
            let got = read_audio_bytes(base[..cut].to_vec(), "aac")
                .unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), frames, "cut {cut}");
            assert_eq!(got.channels, full.channels);
            assert_eq!(got.sample_rate, full.sample_rate);
            assert_eq!(
                got.samples,
                full.samples[..frames * full.channels as usize],
                "cut {cut} samples"
            );
        }
        // Trailing junk after the last frame stays ignored, as ffmpeg does.
        let mut junk = base.clone();
        junk.extend_from_slice(b"GARBAGE_TRAILING");
        assert_eq!(
            read_audio_bytes(junk, "aac").expect("junk aac").frames(),
            full.frames()
        );
    }

    #[test]
    fn aac_single_complete_frame_plus_cut_next_frame_decodes_like_ffmpeg() {
        let base = fixture("F1.aac");
        let full = read_audio_bytes(base.clone(), "aac").expect("base aac");
        let (start, end) = adts_first_frame(&base).expect("first frame");
        assert!(start < end);
        for cut in [end, end + 20, base.len().min(end + 100)] {
            if cut > base.len() {
                continue;
            }
            let got = read_audio_bytes(base[..cut].to_vec(), "aac")
                .unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), 1024, "cut {cut}");
            assert_eq!(got.channels, full.channels, "cut {cut}");
            assert_eq!(got.sample_rate, full.sample_rate, "cut {cut}");
            assert_eq!(
                got.samples,
                full.samples[..1024 * full.channels as usize],
                "cut {cut} samples"
            );
        }
        // The exact single frame also decodes (ffmpeg keeps it; Symphonia's probe needs two).
        let got = read_audio_bytes(base[..end].to_vec(), "aac").expect("exact single frame");
        assert_eq!(got.frames(), 1024);
        assert_eq!(got.samples, full.samples[..1024 * full.channels as usize]);
    }

    #[test]
    fn m4a_truncated_moov_tail_decodes_complete_metadata_like_ffmpeg() {
        let base = fixture("F1.m4a");
        let full = read_audio_bytes(base.clone(), "m4a").expect("base m4a");
        for cut in [base.len() - 1, base.len() - 16] {
            let got = read_audio_bytes(base[..cut].to_vec(), "m4a")
                .unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), full.frames(), "cut {cut}");
            assert_eq!(got.samples, full.samples, "cut {cut} samples");
            assert_eq!(
                (got.channels, got.sample_rate),
                (full.channels, full.sample_rate)
            );
        }
        let alac = fixture("alac.m4a");
        let full_alac = read_audio_bytes(alac.clone(), "m4a").expect("base alac");
        let cut = read_audio_bytes(alac[..alac.len() - 1].to_vec(), "m4a").expect("cut alac");
        assert_eq!(cut.samples, full_alac.samples);
        // Cutting before the moov atom starts loses the metadata: ffmpeg fails too.
        assert!(read_audio_bytes(base[..base.len() / 2].to_vec(), "m4a").is_err());
    }

    #[test]
    fn m4a_cut_inside_trak_trailing_box_keeps_track_like_ffmpeg() {
        // F1.m4a: moov at 30680..31723 holds mvhd, trak 30796..31625 and udta 31625..31723.
        // trak's stbl ends with stco ..31571, sgpd ..31597 and sbgp ..31625. A cut from the end
        // of stco through the end of trak still lets ffmpeg decode the whole 70656-frame track.
        let base = fixture("F1.m4a");
        let full = read_audio_bytes(base.clone(), "m4a").expect("base m4a");
        assert_eq!(full.frames(), 70656);
        for cut in [31571, 31580, 31605, 31621, 31624, 31625] {
            let got = read_audio_bytes(base[..cut].to_vec(), "m4a")
                .unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), full.frames(), "cut {cut}");
            assert_eq!(got.samples, full.samples, "cut {cut}");
            assert_eq!(
                (got.channels, got.sample_rate),
                (full.channels, full.sample_rate),
                "cut {cut}"
            );
        }
    }

    #[test]
    fn m4a_top_level_size_zero_extends_to_eof_like_ffmpeg() {
        let base = fixture("F1.m4a");
        let full = read_audio_bytes(base.clone(), "m4a").expect("base m4a");
        // F1.m4a ends with moov at byte 30680. A box size of 0 runs to EOF (ISO BMFF), which
        // ffmpeg accepts; symphonia refuses the declared size without rewriting it.
        let mut zero_moov = base.clone();
        assert_eq!(&zero_moov[30684..30688], b"moov");
        zero_moov[30680..30684].copy_from_slice(&0u32.to_be_bytes());
        let got = read_audio_bytes(zero_moov, "m4a").expect("zero-size moov");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
        // A zero-size mdat before moov runs through the rest of the file, so moov is lost:
        // ffmpeg fails the same way.
        let mdat = base.windows(4).position(|w| w == b"mdat").expect("mdat") - 4;
        let mut zero_mdat = base.clone();
        zero_mdat[mdat..mdat + 4].copy_from_slice(&0u32.to_be_bytes());
        assert!(read_audio_bytes(zero_mdat, "m4a").is_err());
    }

    #[test]
    fn m4a_nested_size_zero_and_oversized_boxes_decode_like_ffmpeg() {
        let base = fixture("F1.m4a");
        let full = read_audio_bytes(base.clone(), "m4a").expect("base m4a");
        // F1.m4a boxes: trak 30796..31625, edts 30896..30932, elst 30904..30932,
        // mdia 30932..31625. A nested size of 0 or one past its parent makes ffmpeg clamp
        // the box to its parent end and keep reading the swallowed boxes as siblings;
        // symphonia refuses both shapes.
        for (name, start) in [
            ("trak", 30796),
            ("edts", 30896),
            ("mdia", 30932),
            ("elst", 30904),
        ] {
            for (label, size) in [("zero", 0u32), ("huge", u32::MAX)] {
                let mut shaped = base.clone();
                shaped[start..start + 4].copy_from_slice(&size.to_be_bytes());
                let got = read_audio_bytes(shaped, "m4a")
                    .unwrap_or_else(|e| panic!("{name} {label}: {e}"));
                assert_eq!(got.frames(), full.frames(), "{name} {label}");
                assert_eq!(got.samples, full.samples, "{name} {label}");
                assert_eq!(
                    (got.channels, got.sample_rate),
                    (full.channels, full.sample_rate),
                    "{name} {label}"
                );
            }
        }
    }

    #[test]
    fn m4a_size4_and_8_and_odd_elst_versions_decode_like_ffmpeg() {
        let base = fixture("F1.m4a");
        let full = read_audio_bytes(base.clone(), "m4a").expect("base m4a");
        // ffmpeg's flat reader ignores a size-4/8 `elst` (no edit list) but keeps applying a
        // sibling `elst` when `edts` itself is size 8, parses the trailing `mdia` children as
        // siblings when `mdia` is size 8, and treats any `elst` version other than 1 as 32-bit.
        let decode = |shaped: Vec<u8>| read_audio_bytes(shaped, "m4a").expect("decode");
        for (start, expected) in [(30896usize, full.frames()), (30932, full.frames())] {
            let mut shaped = base.clone();
            shaped[start..start + 4].copy_from_slice(&8u32.to_be_bytes());
            assert_eq!(decode(shaped).frames(), expected, "size 8 at {start}");
        }
        // A malformed `elst` drops the edit list; F1 has 71680 decoded frames without it.
        for size in [4u8, 8] {
            let shaped = {
                let mut s = base.clone();
                s[30904..30908].copy_from_slice(&u32::from(size).to_be_bytes());
                s
            };
            assert_eq!(decode(shaped).frames(), 71680, "elst size {size}");
        }
        for version in [2u8, 255] {
            let mut shaped = base.clone();
            shaped[30912] = version;
            assert_eq!(
                decode(shaped).frames(),
                full.frames(),
                "elst version {version}"
            );
        }
    }

    #[test]
    fn mp3_truncated_frame_pads_like_ffmpeg() {
        let base = fixture("F1.mp3");
        let full = read_audio_bytes(base.clone(), "mp3").expect("base mp3");
        assert_eq!(full.frames(), 70560);
        // ffmpeg decodes the final partial MPEG frame by zero-padding its missing bytes, so a
        // cut file has one more frame than the complete frames before the cut.
        for (cut, frames) in [
            (base.len() - 1, 70560usize),
            (base.len() / 2, 34607),
            (4096, 4079),
            (39529, 53039),
        ] {
            let got = read_audio_bytes(base[..cut].to_vec(), "mp3")
                .unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), frames, "cut {cut}");
            assert_eq!(
                (got.channels, got.sample_rate),
                (full.channels, full.sample_rate)
            );
            // Complete packets before the partial one decode identically to the whole file.
            let complete = frames - 576;
            assert_eq!(
                got.samples[..complete],
                full.samples[..complete],
                "cut {cut} complete frames"
            );
        }
        // The one-byte cut only loses bytes after the final frame's audio data.
        let cut = read_audio_bytes(base[..base.len() - 1].to_vec(), "mp3").expect("cut 1");
        assert_eq!(cut.samples, full.samples);
        // Trailing junk after the last frame is not padded into a bogus frame.
        let mut junk = base.clone();
        junk.extend_from_slice(b"JUNKJUNK");
        let with_junk = read_audio_bytes(junk, "mp3").expect("junk mp3");
        assert_eq!(with_junk.frames(), full.frames());
        assert_eq!(with_junk.samples, full.samples);
        // ffmpeg skips F1's first Xing/Info frame and then needs a readable header for the
        // frame after the next one: cuts through the second frame (500..882 bytes) are
        // rejected, as they are by ffmpeg's probe, while a 4-byte third-frame header is enough.
        for cut in [500usize, 879, 882] {
            let err = read_audio_bytes(base[..cut].to_vec(), "mp3")
                .expect_err("short cut without the third header must fail like ffmpeg");
            assert!(
                err.plain().contains("not a readable .mp3 file"),
                "cut {cut}: {err}"
            );
        }
        let third_header = read_audio_bytes(base[..883].to_vec(), "mp3").expect("third header");
        assert_eq!(
            (
                third_header.samples.len(),
                third_header.channels,
                third_header.sample_rate
            ),
            (47, 1, 22050)
        );
        // Without a VBR tag frame, two complete frames are accepted (the second header is
        // the one ffmpeg checks); a single frame is not.
        let raw_two = read_audio_bytes(base[462..1297].to_vec(), "mp3").expect("two raw frames");
        assert_eq!(raw_two.frames(), 1152);
        assert!(read_audio_bytes(base[462..879].to_vec(), "mp3").is_err());
    }

    #[test]
    fn mp3_junk_between_frames_is_skipped_cleanly() {
        let base = fixture("F1.mp3");
        let full = read_audio_bytes(base.clone(), "mp3").expect("base mp3");
        assert_eq!(full.frames(), 70560);
        // F1's first MPEG frame is the Xing/Info frame at 45..462; frames after it end at
        // 879 and 1297. Junk between complete frames is skipped and every frame still
        // decodes, matching the clean file sample for sample. This is a deliberate
        // divergence from ffmpeg 6.1.1, whose demuxer resync loses one frame after junk
        // on a corrupt stream (docs/rust-port.md, "junk between MPEG frames").
        for at in [879usize, 1297] {
            let mut data = base[..at].to_vec();
            data.extend_from_slice(b"JUNKJUNK");
            data.extend_from_slice(&base[at..]);
            let got = read_audio_bytes(data, "mp3").unwrap_or_else(|e| panic!("junk at {at}: {e}"));
            assert_eq!(got.frames(), full.frames(), "junk at {at}");
            assert_eq!(got.samples, full.samples, "junk at {at}");
        }
    }

    #[test]
    fn mp3_id3_tags_and_junk_prefix_follow_ffmpeg_header_rules() {
        let base = fixture("F1.mp3");
        let full = read_audio_bytes(base.clone(), "mp3").expect("base mp3");
        assert_eq!(full.frames(), 70560);
        let audio = &base[45..];
        let id3 = |size: usize, payload: &[u8]| {
            let mut t = b"ID3\x04\x00\x00".to_vec();
            t.extend_from_slice(&[
                ((size >> 21) & 0x7f) as u8,
                ((size >> 14) & 0x7f) as u8,
                ((size >> 7) & 0x7f) as u8,
                (size & 0x7f) as u8,
            ]);
            t.extend_from_slice(payload);
            t
        };
        // Junk before the first frame makes ffmpeg resync and decode untrimmed (no LAME
        // delay/padding trim): 72000 = 70560 + 1440; gk must not trim either.
        let mut junk = b"JUNK".to_vec();
        junk.extend_from_slice(audio);
        let got = read_audio_bytes(junk, "mp3").expect("junk prefix");
        assert_eq!(got.frames(), 72000);
        assert_eq!(
            (got.channels, got.sample_rate),
            (full.channels, full.sample_rate)
        );
        // A tag whose declared size lands mid-audio: ffmpeg skips the declared bytes and
        // decodes the rest untrimmed (65664 frames). gk skips the same bytes.
        let mut skipped = id3(5000, &[]);
        skipped.extend_from_slice(audio);
        let got = read_audio_bytes(skipped, "mp3").expect("declared tag into audio");
        assert_eq!(got.frames(), 65664);
        // Junk between a valid tag and the first frame: same untrimmed decode (72000).
        let mut after_junk = id3(4, &[0; 4]);
        after_junk.extend_from_slice(b"abcd");
        after_junk.extend_from_slice(audio);
        let got = read_audio_bytes(after_junk, "mp3").expect("junk after tag");
        assert_eq!(got.frames(), 72000);
        // A tag declaring a size past EOF leaves no audio, as ffmpeg's failed seek rejects it.
        for size in [base.len() + 50, 0x0fff_ffff] {
            let mut past = id3(size, &[]);
            past.extend_from_slice(audio);
            let err = read_audio_bytes(past, "mp3").expect_err("oversize tag must be refused");
            assert!(
                err.plain().contains("not a readable .mp3 file"),
                "size {size}: {err}"
            );
        }
        // The 0x10 footer flag adds 10 bytes to the skip only on ID3v2.4 (v2.3 has no
        // footer): v2.3 with the flag leaves the appended footer as junk before the frames
        // (untrimmed 72000), while v2.4 skips it exactly (trimmed 70560). A v2.4 footer
        // flag with no footer skips 10 bytes into the audio (72000), like ffmpeg.
        let footer = b"3DI\x04\x00\x10\x00\x00\x00\x04";
        let tag = |ver: u8, flags: u8| {
            let mut t = b"ID3\x04\x00\x00".to_vec();
            t[3] = ver;
            t[5] = flags;
            t.extend_from_slice(&[0, 0, 0, 4]);
            t.extend_from_slice(&[0; 4]);
            t
        };
        let mut v3_footer = tag(3, 0x10);
        v3_footer.extend_from_slice(footer);
        v3_footer.extend_from_slice(audio);
        assert_eq!(
            read_audio_bytes(v3_footer, "mp3")
                .expect("v3 footer junk")
                .frames(),
            72000
        );
        let mut v4_footer = tag(4, 0x10);
        v4_footer.extend_from_slice(footer);
        v4_footer.extend_from_slice(audio);
        assert_eq!(
            read_audio_bytes(v4_footer, "mp3")
                .expect("v4 footer")
                .frames(),
            70560
        );
        let mut v3_no_footer = tag(3, 0x10);
        v3_no_footer.extend_from_slice(audio);
        assert_eq!(
            read_audio_bytes(v3_no_footer, "mp3")
                .expect("v3 no footer")
                .frames(),
            70560
        );
        let mut v4_no_footer = tag(4, 0x10);
        v4_no_footer.extend_from_slice(audio);
        assert_eq!(
            read_audio_bytes(v4_no_footer, "mp3")
                .expect("v4 no footer")
                .frames(),
            72000
        );
    }

    #[test]
    fn webm_unknown_size_segment_decodes_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        assert_eq!(full.frames(), 153600);
        let seg = base
            .windows(4)
            .position(|w| w == [0x18, 0x53, 0x80, 0x67])
            .expect("segment id");
        // An EBML unknown-size Segment (all size bits 1, 8-byte VINT) runs to EOF. A live or
        // streaming WebM is written this way; ffmpeg 6.1.1 decodes F1.webm with this header.
        let mut data = base[..seg + 4].to_vec();
        data.extend_from_slice(&[0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        data.extend_from_slice(&base[seg + 4 + 8..]);
        let got = read_audio_bytes(data, "webm").expect("unknown-size segment");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
    }

    #[test]
    fn webm_unknown_size_ebml_header_decodes_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        assert_eq!(base[4], 0x9f, "one-byte known EBML header size");
        // An EBML header with the unknown-size VINT (all ones) runs until the level-0 Segment;
        // ffmpeg 6.1.1 decodes F1.webm with it identically, while symphonia rejects it unless
        // the size is rewritten to the bytes before the Segment.
        let mut data = base.clone();
        data[4] = 0xff;
        let got = read_audio_bytes(data, "webm").expect("unknown-size EBML header");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
    }

    #[test]
    fn webm_unknown_size_ebml_header_grows_size_past_two_bytes() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        let seg = base
            .windows(4)
            .position(|w| w == [0x18, 0x53, 0x80, 0x67])
            .expect("segment id");
        // A 20000-byte Void between the EBML header children and the Segment makes the
        // rewritten header size exceed the 2-byte VINT limit (16382), so it needs 3 bytes.
        let mut data = base[..seg].to_vec();
        data.extend_from_slice(&[0xec, 0x20, 0x4e, 0x20]);
        data.extend(std::iter::repeat_n(0u8, 20_000));
        data.extend_from_slice(&base[seg..]);
        data[4] = 0xff;
        let got = read_audio_bytes(data, "webm").expect("wide unknown-size EBML header");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
    }

    #[test]
    fn webm_early_ebml_header_size_decodes_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        assert_eq!(base[4], 0x9f, "31-byte EBML header");
        // A header size that ends on a clean child boundary, before the DocType (0, 16) or after
        // it (23, 27), leaves trailing header children at level 0; ffmpeg 6.1.1 decodes the same
        // blocks, while symphonia refuses until the header size reaches the Segment.
        for (name, size_byte) in [
            ("size 0", 0x80u8),
            ("size 16", 0x90),
            ("size 23", 0x97),
            ("size 27", 0x9b),
        ] {
            let mut data = base.clone();
            data[4] = size_byte;
            let got = read_audio_bytes(data, "webm").unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(got.frames(), full.frames(), "{name}");
            assert_eq!(got.samples, full.samples, "{name}");
        }
        // A size that cuts a child (20, 24, 28, 30) or runs into the Segment (32) is still refused.
        for size_byte in [0x94u8, 0x98, 0x9c, 0x9e, 0xa0] {
            let mut data = base.clone();
            data[4] = size_byte;
            assert!(read_audio_bytes(data, "webm").is_err(), "{size_byte:#x}");
        }
    }

    #[test]
    fn webm_missing_ebml_doctype_decodes_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        const DOCTYPE: [u8; 7] = [0x42, 0x82, 0x84, b'w', b'e', b'b', b'm'];
        assert_eq!(&base[0x15..0x1c], &DOCTYPE, "base header DocType");
        let mut nodt = base[..0x15].to_vec();
        nodt.extend_from_slice(&base[0x1c..]);
        // Remove the DocType child so the header holds 24 bytes instead of 31. ffmpeg logs the
        // missing DocType and decodes the same blocks; gk widens a clean header and injects one.
        for size_byte in [0x80u8, 0x84, 0x88, 0x8c, 0x90, 0x94, 0x98] {
            let mut data = nodt.clone();
            data[4] = size_byte;
            let got = read_audio_bytes(data, "webm")
                .unwrap_or_else(|e| panic!("missing DocType size {size_byte:#x}: {e}"));
            assert_eq!(got.frames(), full.frames(), "{size_byte:#x}");
            assert_eq!(got.samples, full.samples, "{size_byte:#x}");
        }
        let mut unknown = nodt.clone();
        unknown[4] = 0xff;
        let got = read_audio_bytes(unknown, "webm").expect("unknown-size header, no DocType");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
        // Sizes that cut a child (2..22) or run into the Segment (28) still stay refused.
        for size_byte in [0x82u8, 0x86, 0x8a, 0x8e, 0x92, 0x96, 0x9c] {
            let mut data = nodt.clone();
            data[4] = size_byte;
            assert!(read_audio_bytes(data, "webm").is_err(), "{size_byte:#x}");
        }
    }

    #[test]
    fn webm_unknown_ebml_doctype_is_ignored_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        assert_eq!(
            &base[0x15..0x1c],
            &[0x42, 0x82, 0x84, b'w', b'e', b'b', b'm']
        );
        // ffmpeg 6.1.1 logs "Unknown EBML doctype" and decodes the same blocks; symphonia
        // refuses any DocType other than exactly "webm" or "matroska". gk rewrites it to "webm".
        for payload in [&b""[..], b"WebM", b"matroskaX", b"a much longer doctype"] {
            let mut data = base.clone();
            let encoded: Vec<u8> = [0x42, 0x82, 0x80 | payload.len() as u8]
                .into_iter()
                .chain(payload.iter().copied())
                .collect();
            data.splice(0x15..0x1c, encoded);
            data[4] = 0x80 | (27 + payload.len() as u8);
            let got = read_audio_bytes(data, "webm")
                .unwrap_or_else(|e| panic!("DocType {:?}: {e}", String::from_utf8_lossy(payload)));
            assert_eq!(got.frames(), full.frames());
            assert_eq!(got.samples, full.samples);
        }
        // A valid "matroska" DocType is left alone (and accepted by both).
        let mut matroska = base.clone();
        let payload = b"matroska";
        let encoded: Vec<u8> = [0x42, 0x82, 0x80 | payload.len() as u8]
            .into_iter()
            .chain(payload.iter().copied())
            .collect();
        matroska.splice(0x15..0x1c, encoded);
        matroska[4] = 0x80 | (27 + payload.len() as u8);
        let got = read_audio_bytes(matroska, "webm").expect("matroska DocType");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
    }

    #[test]
    fn webm_ebml_header_fields_match_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        // Byte offsets of the value in the seven one-byte EBML header children:
        // EBMLVersion, EBMLReadVersion, MaxIdLength, MaxSizeLength, DocTypeVersion,
        // DocTypeReadVersion (the DocType child spans 0x15..0x1c).
        let set = |offset: usize, value: u8| {
            let mut data = base.clone();
            data[offset] = value;
            data
        };
        // ffmpeg accepts these where symphonia rejects them; gk rewrites the header fields.
        for data in [
            set(0x08, 0), // EBMLVersion 0 (symphonia wants >= 1)
            set(0x0c, 0), // EBMLReadVersion 0 (symphonia wants 1)
            set(0x10, 0), // MaxIdLength 0 (symphonia wants >= 4)
            set(0x10, 3), // MaxIdLength 3
            set(0x14, 0), // MaxSizeLength 0 (symphonia wants >= 1)
            set(0x1f, 0), // DocTypeVersion 0 (symphonia wants >= 2)
            set(0x1f, 1), // DocTypeVersion 1
            set(0x23, 0), // DocTypeReadVersion 0 (symphonia wants 1..=4)
        ] {
            let got = read_audio_bytes(data, "webm").expect("accepted header field");
            assert_eq!(got.frames(), full.frames());
            assert_eq!(got.samples, full.samples);
        }
        // DocTypeVersion 1 with DocTypeReadVersion 2: ffmpeg ignores the ordering, symphonia
        // requires DocTypeVersion >= DocTypeReadVersion.
        let mut dtver1 = set(0x1f, 1);
        dtver1[0x23] = 2;
        let got = read_audio_bytes(dtver1, "webm").expect("dtver 1 readver 2");
        assert_eq!(got.samples, full.samples);
        // A missing DocTypeVersion is accepted by ffmpeg; gk injects one.
        let mut missing = base.clone();
        missing.drain(0x1c..0x20);
        missing[4] = 0x80 | 27;
        let got = read_audio_bytes(missing, "webm").expect("missing DocTypeVersion");
        assert_eq!(got.samples, full.samples);
        // Last child wins, as in ffmpeg: DocTypeVersion 4 then 1 still decodes.
        let mut last_wins = base.clone();
        last_wins.splice(0x1c..0x20, [0x42, 0x87, 0x81, 4, 0x42, 0x87, 0x81, 1]);
        last_wins[4] = 0x80 | 35;
        let got = read_audio_bytes(last_wins, "webm").expect("last DocTypeVersion wins");
        assert_eq!(got.samples, full.samples);
        // Above ffmpeg's header limits, refused by both.
        for data in [
            set(0x0c, 2), // EBMLReadVersion > 1
            set(0x10, 5), // MaxIdLength > 4
            set(0x14, 9), // MaxSizeLength > 8
            set(0x23, 4), // DocTypeReadVersion > 3
        ] {
            assert!(read_audio_bytes(data, "webm").is_err());
        }
        // A later invalid MaxIdLength after a valid one is refused (last wins).
        let mut bad_last = base.clone();
        bad_last.splice(0x0d..0x11, [0x42, 0xf2, 0x81, 4, 0x42, 0xf2, 0x81, 5]);
        bad_last[4] = 0x80 | 35;
        assert!(read_audio_bytes(bad_last, "webm").is_err());
    }

    #[test]
    fn webm_cluster_without_timestamp_defaults_to_zero_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        let cluster_at = base
            .windows(4)
            .position(|w| w == [0x1f, 0x43, 0xb6, 0x75])
            .expect("cluster id");
        let (_, _, id_len) = ebml_vint(&base[cluster_at..], true).expect("cluster id vint");
        let (cluster_size, _, size_len) =
            ebml_vint(&base[cluster_at + id_len..], false).expect("cluster size");
        let body = cluster_at + id_len + size_len;
        // The base cluster's first child is Timestamp (0xE7, 0 ms = 0); drop it and
        // shrink the cluster size so the Cluster has no Timestamp at all.
        let (ts_id, _, ts_id_len) = ebml_vint(&base[body..], true).expect("timestamp id");
        assert_eq!(ts_id, 0xe7);
        let (ts_size, _, ts_size_len) =
            ebml_vint(&base[body + ts_id_len..], false).expect("timestamp size");
        let ts_end = body + ts_id_len + ts_size_len + ts_size as usize;
        let mut data = base[..cluster_at].to_vec();
        let encoded = ebml_size_bytes(cluster_size - (ts_end - body) as u64, size_len)
            .expect("cluster size fits");
        data.extend_from_slice(&base[cluster_at..cluster_at + id_len]);
        data.extend_from_slice(&encoded);
        data.extend_from_slice(&base[ts_end..]);
        // The base cluster's Timestamp is 0; ffmpeg defaults a missing one to 0 and decodes
        // the same audio, where symphonia previously emitted no samples at all.
        let got = read_audio_bytes(data, "webm").expect("cluster without timestamp");
        assert_eq!(got.frames(), full.frames());
        assert_eq!(got.samples, full.samples);
    }

    #[test]
    fn webm_missing_timestamp_grows_narrow_cluster_size_vint() {
        let base = fixture("F1.webm");
        let cluster_at = base
            .windows(4)
            .position(|w| w == [0x1f, 0x43, 0xb6, 0x75])
            .expect("cluster id");
        // One Opus block of silence (track 1, relative timestamp 0), padded with a Void so a
        // 1-byte Cluster size VINT holds bodies of 123..126 bytes. Adding the 3-byte Timestamp
        // pushes 124..126 past the 1-byte limit (all-ones is the unknown-size marker), so the
        // rewritten Cluster size must widen to 2 bytes like ffmpeg's reader accepts.
        let block = [0xA3, 0x87, 0x81, 0x00, 0x00, 0x00, 0xF8, 0xFF, 0xFE];
        let mut expected = None;
        for body_len in 123..=126usize {
            let pad = body_len - block.len();
            let mut body = block.to_vec();
            body.push(0xEC);
            body.push(0x80 | (pad - 2) as u8);
            body.resize(body_len, 0);
            let mut data = base[..cluster_at].to_vec();
            data.extend_from_slice(&[0x1f, 0x43, 0xb6, 0x75, 0x80 | body_len as u8]);
            data.extend_from_slice(&body);
            let got =
                read_audio_bytes(data, "webm").unwrap_or_else(|e| panic!("body {body_len}: {e}"));
            match &expected {
                Some(samples) => assert_eq!(&got.samples, samples, "body {body_len}"),
                None => {
                    // 960 decoded samples minus the 312-sample Opus pre-skip.
                    assert_eq!(got.frames(), 648);
                    expected = Some(got.samples.clone());
                }
            }
        }
    }

    #[test]
    fn webm_truncated_segment_decodes_complete_blocks_like_ffmpeg() {
        let base = fixture("F1.webm");
        let full = read_audio_bytes(base.clone(), "webm").expect("base webm");
        assert_eq!(full.frames(), 153600);
        let channels = full.channels as usize;
        // ffmpeg decodes the complete blocks up to the cut: 960 samples per Opus block.
        for (cut, frames) in [
            (base.len() - 1, 153600usize),
            (base.len() - 16, 153600),
            (base.len() / 2, 76488),
            (4096, 11208),
        ] {
            let got = read_audio_bytes(base[..cut].to_vec(), "webm")
                .unwrap_or_else(|e| panic!("cut {cut}: {e}"));
            assert_eq!(got.frames(), frames, "cut {cut}");
            assert_eq!(
                (got.channels, got.sample_rate),
                (full.channels, full.sample_rate)
            );
            assert_eq!(
                got.samples,
                full.samples[..frames * channels],
                "cut {cut} samples"
            );
        }
        // Bytes after the Segment (zero padding or junk) are ignored, as ffmpeg does.
        for extra in [vec![0u8; 256], b"GARBAGE_TRAILING".to_vec()] {
            let mut data = base.clone();
            data.extend_from_slice(&extra);
            let got = read_audio_bytes(data, "webm").expect("trailing bytes");
            assert_eq!(got.frames(), full.frames());
            assert_eq!(got.samples, full.samples);
        }
    }

    #[test]
    fn webm_discard_padding_follows_ffmpeg_block_rules() {
        let base = fixture("F1.webm");
        let at = base
            .windows(3)
            .position(|w| w == [0x75, 0xa2, 0x84])
            .expect("DiscardPadding element");
        let patch = |ns: i32| {
            let mut data = base.clone();
            data[at + 3..at + 7].copy_from_slice(&ns.to_be_bytes());
            read_audio_bytes(data, "webm").expect("patched webm")
        };
        // The last Opus block is 20 ms (960 samples at 48 kHz).
        let zero = patch(0);
        assert_eq!(zero.frames(), 154248);
        assert_eq!(patch(20_000_000).frames(), 154248 - 960);
        // A positive padding larger than the block is ignored by ffmpeg.
        assert_eq!(patch(21_000_000).frames(), 154248);
        // A negative padding trims from the block's start, clamped to the block.
        let neg = patch(-10_000_000);
        assert_eq!(neg.frames(), 154248 - 480);
        assert_eq!(neg.samples[..153288], zero.samples[..153288]);
        assert_eq!(neg.samples[153288..], zero.samples[153768..]);
        let clamped = patch(-50_000_000);
        assert_eq!(clamped.frames(), 154248 - 960);
        assert_eq!(clamped.samples, zero.samples[..153288]);
        // Conversion rounds to the nearest sample (half away from zero), like ffmpeg's
        // av_rescale_q: 10417 ns at 48 kHz is 0.500016 samples, 10416 ns is 0.499968.
        assert_eq!(patch(10_417).frames(), 154248 - 1);
        assert_eq!(patch(-10_417).frames(), 154248 - 1);
        assert_eq!(patch(10_416).frames(), 154248);
        assert_eq!(patch(-10_416).frames(), 154248);
        // TOC frame sizes and counts: 10 ms one frame, 20 ms two frames, 60 ms one frame.
        assert_eq!(opus_packet_samples(&[0xd0]), 480);
        assert_eq!(opus_packet_samples(&[0xd9]), 1920);
        assert_eq!(opus_packet_samples(&[0x18]), 2880);
        assert_eq!(opus_packet_samples(&[0xf8]), 960);
        assert_eq!(opus_packet_samples(&[0xfb, 0x03]), 3 * 960);
        assert_eq!(opus_packet_samples(&[]), 0);
    }

    #[test]
    fn webm_ignores_a_leading_id3v2_tag() {
        let base = fixture("F1.webm");
        let expected = read_audio_bytes(base.clone(), "webm").expect("base webm");
        let mut tagged = id3v2_tag(&[0u8; 64]);
        tagged.extend_from_slice(&base);
        let got = read_audio_bytes(tagged, "webm").expect("tagged webm");
        assert_eq!(got.samples, expected.samples);
        assert_eq!(
            (got.channels, got.sample_rate),
            (expected.channels, expected.sample_rate)
        );
    }

    #[test]
    fn webm_refuses_junk_before_ebml_header_like_ffmpeg() {
        let base = fixture("F1.webm");
        // ffmpeg 6.1.1 skips a leading ID3v2 tag but refuses any other bytes before the EBML
        // header; gk used to walk the junk as top-level elements and decode it.
        for junk in [b"J".as_slice(), b"JUNK", b"JUNKJUNKJUNK", &[0u8; 4]] {
            let mut data = junk.to_vec();
            data.extend_from_slice(&base);
            let err = read_audio_bytes(data, "webm").expect_err("junk prefix must be refused");
            assert!(
                err.to_string().contains("must start with the EBML header"),
                "junk {junk:?}: {err}"
            );
        }
        // A second EBML header in place of the declared header size is refused too.
        let mut doubled = base[..4].to_vec();
        doubled.extend_from_slice(&base);
        assert!(read_audio_bytes(doubled, "webm").is_err());
    }

    #[test]
    fn ogg_bos_flags_are_ignored_like_ffmpeg() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.ogg");
        let data = std::fs::read(&path).expect("read F1.ogg");
        let base = read_audio_bytes(data.clone(), "ogg").expect("base");
        let pages = ogg_page_spans(&data);
        assert_eq!(pages.len(), 6);
        // Page 0 without BOS and page 1 marked BOS: ffmpeg decodes the whole stream.
        let mut patched = data.clone();
        for (i, &(start, end)) in pages.iter().enumerate() {
            let old = patched[start + 5];
            let new = if i == 1 { old | 0x02 } else { old & !0x02 };
            if new != old {
                patched[start + 5] = new;
                ogg_set_crc(&mut patched[start..end]);
            }
        }
        let got = read_audio_bytes(patched, "ogg").expect("BOS flags ignored");
        assert_eq!(got.samples, base.samples);
        // No BOS flag anywhere also decodes like ffmpeg.
        let mut nobos = data.clone();
        for &(start, end) in &pages {
            if nobos[start + 5] & 0x02 != 0 {
                nobos[start + 5] &= !0x02;
                ogg_set_crc(&mut nobos[start..end]);
            }
        }
        let got = read_audio_bytes(nobos, "ogg").expect("no BOS");
        assert_eq!(got.samples, base.samples);
    }

    #[test]
    fn ogg_zero_segment_trailing_page_is_ignored_like_ffmpeg() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.ogg");
        let mut data = std::fs::read(&path).expect("read F1.ogg");
        let base = read_audio_bytes(data.clone(), "ogg").expect("base");
        let serial = data[14..18].to_vec();
        let mut page = vec![0u8; 27];
        page[..4].copy_from_slice(b"OggS");
        page[14..18].copy_from_slice(&serial);
        page[18..22].copy_from_slice(&99u32.to_le_bytes());
        ogg_set_crc(&mut page);
        data.extend_from_slice(&page);
        let got = read_audio_bytes(data, "ogg").expect("zero-segment trailing page");
        assert_eq!(got.samples, base.samples);
    }

    #[test]
    fn ogg_vorbis_comment_and_setup_prefixes_are_checked_like_ffmpeg() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/reference/decode/F1.ogg");
        let data = std::fs::read(&path).expect("read F1.ogg");
        let pages = ogg_page_spans(&data);
        let (p1s, p1e) = pages[1];
        let segs = data[p1s + 26] as usize;
        let body = p1s + 27 + segs;
        // Comment packet type byte 0x02 instead of 0x03: ffmpeg refuses the file at open.
        let mut bad_type = data.clone();
        bad_type[body] = 0x02;
        ogg_set_crc(&mut bad_type[p1s..p1e]);
        let err = read_audio_bytes(bad_type, "ogg").expect_err("wrong comment type");
        assert!(err.to_string().contains("comment header"), "{err}");
        // Empty comment packet (lacing entry 0): ffmpeg refuses at open.
        let comment_len = data[p1s + 27];
        assert_eq!(comment_len, 64);
        let mut empty = Vec::with_capacity(data.len() - comment_len as usize);
        empty.extend_from_slice(&data[..p1s]);
        let mut hdr = data[p1s..p1s + 27 + segs].to_vec();
        hdr[27] = 0; // first packet (comment) has zero length
        empty.extend_from_slice(&hdr);
        empty.extend_from_slice(&data[body + comment_len as usize..p1e]);
        let page_len = empty.len() - p1s;
        ogg_set_crc(&mut empty[p1s..p1s + page_len]);
        empty.extend_from_slice(&data[p1e..]);
        let err = read_audio_bytes(empty, "ogg").expect_err("empty comment");
        assert!(err.to_string().contains("comment header"), "{err}");
        // Setup and comment packets swapped: the second packet is not a comment header.
        let setup_len = p1seglen(&data, p1s, segs, 1);
        let mut swapped = data.clone();
        let p1body = &data[body..p1e];
        let setup = &p1body[comment_len as usize..comment_len as usize + setup_len];
        let comment = &p1body[..comment_len as usize];
        let mut newbody = setup.to_vec();
        newbody.extend_from_slice(comment);
        swapped.splice(body..p1e, newbody);
        let new_end = body + setup_len + comment_len as usize;
        ogg_set_crc(&mut swapped[p1s..new_end]);
        let err = read_audio_bytes(swapped, "ogg").expect_err("swapped headers");
        assert!(err.to_string().contains("comment header"), "{err}");
    }

    #[test]
    fn ogg_opus_tags_payload_is_ignored_like_ffmpeg() {
        let data = fixture("opus_trim.ogg");
        let base = read_audio_bytes(data.clone(), "ogg").expect("base opus");
        let pages = ogg_page_spans(&data);
        let (tags_start, tags_end) = pages[1];
        assert_eq!(data[tags_start + 26], 1);
        let body = tags_start + 28;
        // Absurd vendor length: ffmpeg ignores the Vorbis comment payload after OpusTags.
        let mut huge = data.clone();
        huge[body + 8..body + 12].copy_from_slice(&[0xff; 4]);
        ogg_set_crc(&mut huge[tags_start..tags_end]);
        let got = read_audio_bytes(huge, "ogg").expect("huge vendor length");
        assert_eq!(got.samples, base.samples);
        // Changed vendor-length byte (0x58) still starts with OpusTags: accepted.
        let mut changed = data.clone();
        changed[body + 8] = 0x58;
        ogg_set_crc(&mut changed[tags_start..tags_end]);
        let got = read_audio_bytes(changed, "ogg").expect("changed vendor length");
        assert_eq!(got.samples, base.samples);
        // Truncated tags packets (10 bytes, and exactly the 8-byte signature) are grown to a
        // minimal valid comment header. ffmpeg accepts both and decodes the same audio.
        let shrink = |keep: usize| {
            let mut out = data[..tags_start].to_vec();
            let mut page = data[tags_start..tags_end].to_vec();
            page.truncate(28 + keep);
            page[27] = keep as u8;
            ogg_set_crc(&mut page);
            out.extend_from_slice(&page);
            out.extend_from_slice(&data[tags_end..]);
            out
        };
        for keep in [10usize, 8] {
            let got = read_audio_bytes(shrink(keep), "ogg")
                .unwrap_or_else(|e| panic!("tags len {keep}: {e}"));
            assert_eq!(got.samples, base.samples, "tags len {keep}");
        }
        // Missing signature is still refused, as ffmpeg refuses the file.
        let mut bad = data.clone();
        bad[body..body + 8].copy_from_slice(b"OpusHeaX");
        ogg_set_crc(&mut bad[tags_start..tags_end]);
        assert!(read_audio_bytes(bad, "ogg").is_err());
    }

    #[test]
    fn ogg_duplicate_opus_tags_packets_are_dropped_like_ffmpeg() {
        let data = fixture("opus_trim.ogg");
        let base = read_audio_bytes(data.clone(), "ogg").expect("base opus");
        let pages = ogg_page_spans(&data);
        assert_eq!(pages.len(), 3);
        let (tags_start, tags_end) = pages[1];
        let tags_page = data[tags_start..tags_end].to_vec();
        let (audio_start, audio_end) = pages[2];
        let audio_header = &data[audio_start..audio_start + 27];
        let audio_nsegs = data[audio_start + 26] as usize;
        let audio_segs = &data[audio_start + 27..audio_start + 27 + audio_nsegs];
        let audio_body = &data[audio_start + 27 + audio_nsegs..audio_end];
        let tags_nsegs = data[tags_start + 26] as usize;
        let tags_segs = &data[tags_start + 27..tags_start + 27 + tags_nsegs];
        let tags_body = &data[tags_start + 27 + tags_nsegs..tags_end];
        let rebuild_page = |header: &[u8], flags: u8, seq: u32, segs: &[u8], body: &[u8]| {
            let mut page = Vec::with_capacity(27 + segs.len() + body.len());
            page.extend_from_slice(&header[..27]);
            page[5] = flags;
            page[18..22].copy_from_slice(&seq.to_le_bytes());
            page[22..26].fill(0);
            page[26] = segs.len() as u8;
            page.extend_from_slice(segs);
            page.extend_from_slice(body);
            ogg_set_crc(&mut page);
            page
        };
        // One and two duplicate OpusTags pages after the comment header: ffmpeg's decoder
        // rejects the extra packet and keeps the audio.
        for count in [1usize, 2] {
            let mut dup = data[..tags_end].to_vec();
            for _ in 0..count {
                dup.extend_from_slice(&tags_page);
            }
            dup.extend_from_slice(&data[tags_end..]);
            let got = read_audio_bytes(dup, "ogg")
                .unwrap_or_else(|e| panic!("{count} duplicate tags pages: {e}"));
            assert_eq!(got.samples, base.samples, "{count} duplicate tags pages");
        }
        // A duplicate OpusTags packet added at the end of the audio page is dropped and the
        // audio page's remaining packets survive.
        let nsegs = audio_segs.len();
        let mut segs = audio_segs.to_vec();
        segs.extend_from_slice(tags_segs);
        let mut body = audio_body.to_vec();
        body.extend_from_slice(tags_body);
        let mut with_tags_on_audio = data[..audio_start].to_vec();
        with_tags_on_audio.extend_from_slice(&rebuild_page(
            audio_header,
            audio_header[5],
            2,
            &segs,
            &body,
        ));
        let got = read_audio_bytes(with_tags_on_audio, "ogg").expect("tags after audio");
        assert_eq!(got.samples, base.samples);
        assert_eq!(segs.len(), nsegs + tags_segs.len());
        // A duplicate tags page carrying EOS before the audio page: ffmpeg ignores the flag
        // and still decodes the audio, so dropping the page must not end the stream there.
        let mut eos_dup = data[..tags_end].to_vec();
        eos_dup.extend_from_slice(&rebuild_page(
            &tags_page[..27],
            0x04,
            1,
            tags_segs,
            tags_body,
        ));
        eos_dup.extend_from_slice(&data[tags_end..]);
        let got = read_audio_bytes(eos_dup, "ogg").expect("EOS duplicate tags page");
        assert_eq!(got.samples, base.samples);
        // A duplicate tags page after the stream's EOS page is dropped.
        let mut after_eos = data.clone();
        after_eos.extend_from_slice(&rebuild_page(&tags_page[..27], 0, 3, tags_segs, tags_body));
        let got = read_audio_bytes(after_eos, "ogg").expect("tags page after EOS");
        assert_eq!(got.samples, base.samples);
        // A dropped duplicate tags page that is the stream's last page and carries EOS hands
        // the flag to the previous output page; that page's CRC must cover the new header.
        let audio_seq = u32::from_le_bytes(audio_header[18..22].try_into().unwrap());
        let mut eos_carry = data[..audio_start].to_vec();
        eos_carry.extend_from_slice(&rebuild_page(
            audio_header,
            audio_header[5] & !0x04,
            audio_seq,
            audio_segs,
            audio_body,
        ));
        eos_carry.extend_from_slice(&rebuild_page(
            &tags_page[..27],
            0x04,
            audio_seq + 1,
            tags_segs,
            tags_body,
        ));
        let got = read_audio_bytes(eos_carry, "ogg").expect("EOS-carry duplicate tags page");
        assert_eq!(got.samples, base.samples);
    }

    fn p1seglen(data: &[u8], page_start: usize, segs: usize, packet: usize) -> usize {
        let table = &data[page_start + 27..page_start + 27 + segs];
        let mut idx = 0usize;
        let mut len = 0usize;
        for &seg in table {
            if idx == packet {
                len += seg as usize;
            }
            if seg < 255 {
                if idx == packet {
                    return len;
                }
                idx += 1;
                len = 0;
            }
        }
        len
    }
}

#[cfg(test)]
mod source_sample_cap_tests {
    use super::*;

    /// A minimal 8-bit mono PCM WAV whose header declares `declared` data bytes while the
    /// vector carries only `data_len` (0x80 is silence for unsigned 8-bit PCM).
    fn wav_8bit_mono(rate: u32, data_len: usize, declared: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(44 + data_len);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36u32.saturating_add(declared)).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes()); // byte rate
        out.extend_from_slice(&1u16.to_le_bytes()); // block align
        out.extend_from_slice(&8u16.to_le_bytes()); // bits per sample
        out.extend_from_slice(b"data");
        out.extend_from_slice(&declared.to_le_bytes());
        out.resize(44 + data_len, 0x80);
        out
    }

    #[test]
    fn source_cap_boundary_wav_8000hz_mono_8bit() {
        const RATE: u32 = 8000;
        let cap = MAX_SOURCE_SAMPLES;
        assert_eq!(cap, 67_108_864);
        let exact = wav_8bit_mono(RATE, cap, cap as u32);
        let audio = decode_wav(std::io::Cursor::new(exact)).expect("exactly the cap decodes");
        assert_eq!(audio.samples.len(), cap);
        assert_eq!((audio.channels, audio.sample_rate), (1, RATE));
        drop(audio);

        let over = wav_8bit_mono(RATE, cap + 1, (cap + 1) as u32);
        let err = decode_wav(std::io::Cursor::new(over)).expect_err("one past the cap is refused");
        let msg = err.plain();
        assert!(msg.contains(&cap.to_string()), "{msg}");
        assert!(msg.contains(&(cap + 1).to_string()), "{msg}");
        assert!(msg.contains("1 channel"), "{msg}");
    }

    #[test]
    fn cut_wav_with_oversize_data_claim_decodes_the_frames_present() {
        // The header claims past the cap, but the file carries only 16 samples: the cap is
        // checked against the data actually available, not the header's claim.
        let declared = (MAX_SOURCE_SAMPLES + 100) as u32;
        let wav = wav_8bit_mono(8000, 16, declared);
        let audio = read_audio_bytes(wav, "wav").expect("a cut WAV decodes the frames present");
        assert_eq!(audio.frames(), 16);
        assert_eq!(audio.channels, 1);
    }

    /// A mono 8000 Hz WAV with the given format tag/block align/bits and raw data (the
    /// size field matches the bytes actually present).
    fn wav_mono_with_data(tag: u16, block_align: u16, bits: u16, data: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::with_capacity(44 + data.len());
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36u32 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&(8000u32 * block_align as u32).to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn oversize_adpcm_expansion_is_refused_before_allocating_samples() {
        let cap = MAX_SOURCE_SAMPLES;
        let block_align = 1024usize;
        let spb = 2 * (block_align - 4) + 1;
        let blocks = cap / spb + 1;
        let total = blocks * spb;
        assert!(total > cap);
        let data = vec![0u8; blocks * block_align];
        let wav = wav_mono_with_data(0x0011, block_align as u16, 4, data);
        let err = read_audio_bytes(wav, "wav").expect_err("IMA ADPCM past the cap is refused");
        let msg = err.plain();
        assert!(msg.contains(&total.to_string()), "{msg}");
        assert!(msg.contains("1 channel"), "{msg}");
    }

    #[test]
    fn oversize_ms_adpcm_expansion_is_refused_before_allocating_samples() {
        let cap = MAX_SOURCE_SAMPLES;
        let block_align = 1024usize;
        let frames_per_block = (block_align - 6) * 2;
        let blocks = cap / frames_per_block + 1;
        let total = blocks * frames_per_block;
        assert!(total > cap);
        let data = vec![0u8; blocks * block_align];
        let wav = wav_mono_with_data(0x0002, block_align as u16, 4, data);
        let err = read_audio_bytes(wav, "wav").expect_err("MS ADPCM past the cap is refused");
        let msg = err.plain();
        assert!(msg.contains(&total.to_string()), "{msg}");
        assert!(msg.contains("1 channel"), "{msg}");
    }

    #[test]
    fn oversize_plain_pcm_is_refused_by_rebuild_before_copying_the_data_chunk() {
        // WAVE_FORMAT_EXTENSIBLE with valid bits 8 in a 16-bit container forces the rebuild
        // path; the decoded count (one interleaved sample per data byte) is cap + 1, so
        // rebuild_wav must refuse before copying the data chunk into its own buffer.
        let cap = MAX_SOURCE_SAMPLES;
        let data_len = cap + 1;
        let mut out = Vec::with_capacity(68 + data_len);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((60 + data_len) as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&0xFFFEu16.to_le_bytes()); // WAVE_FORMAT_EXTENSIBLE
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // block align
        out.extend_from_slice(&16u16.to_le_bytes()); // container bits
        out.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        out.extend_from_slice(&8u16.to_le_bytes()); // valid bits per sample = 8
        out.extend_from_slice(&4u32.to_le_bytes()); // channel mask
        out.extend_from_slice(&[
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38,
            0x9b, 0x71,
        ]);
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data_len as u32).to_le_bytes());
        out.resize(68 + data_len, 0x80);
        let err = rebuild_wav(&out).expect_err("plain PCM past the cap is refused");
        let msg = err.plain();
        assert!(msg.contains(&data_len.to_string()), "{msg}");
        assert!(msg.contains(&cap.to_string()), "{msg}");
        assert!(msg.contains("1 channel"), "{msg}");
        let err = read_audio_bytes(out, "wav").expect_err("the whole read is refused too");
        assert!(err.plain().contains(&data_len.to_string()));
    }

    #[test]
    fn oversize_g711_expansion_is_refused_before_allocating_pcm() {
        let cap = MAX_SOURCE_SAMPLES;
        let data = vec![0u8; cap + 1];
        let wav = wav_mono_with_data(7, 1, 8, data);
        let err = read_audio_bytes(wav, "wav").expect_err("G.711 past the cap is refused");
        let msg = err.plain();
        assert!(msg.contains(&(cap + 1).to_string()), "{msg}");
        assert!(msg.contains(&cap.to_string()), "{msg}");
        assert!(msg.contains("1 channel"), "{msg}");
    }

    #[test]
    fn oversize_w64_g711_is_refused_through_rebuild_w64() {
        let cap = MAX_SOURCE_SAMPLES;
        let data = vec![0u8; cap + 1];
        let mut bytes = Vec::with_capacity(40 + 24 + 16 + 24 + data.len());
        bytes.extend_from_slice(&W64_RIFF);
        bytes.extend_from_slice(&(40u64 + 24 + 16 + 24 + data.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&W64_WAVE);
        bytes.extend_from_slice(&W64_FMT);
        bytes.extend_from_slice(&40u64.to_le_bytes()); // 24-byte header + 16-byte fmt body
        bytes.extend_from_slice(&7u16.to_le_bytes()); // μ-law
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8u16.to_le_bytes());
        bytes.extend_from_slice(&W64_DATA);
        bytes.extend_from_slice(&(24u64 + data.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&data);
        let err = decode_w64(&bytes).expect_err("W64 G.711 past the cap is refused");
        let msg = err.plain();
        assert!(msg.contains(&(cap + 1).to_string()), "{msg}");
        assert!(msg.contains("1 channel"), "{msg}");
    }
}

#[cfg(test)]
mod sample_rate_limit_tests {
    use super::*;

    fn pcm16_wav(rate: u32) -> Vec<u8> {
        let data = [0u8; 4]; // two mono 16-bit frames
        let mut v = Vec::with_capacity(44 + data.len());
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // PCM
        v.extend_from_slice(&1u16.to_le_bytes()); // mono
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(&data);
        v
    }

    #[test]
    fn an_absurd_header_sample_rate_is_refused_instead_of_hanging_beat_tracking() {
        let err =
            read_audio_bytes(pcm16_wav(13_000_000), "wav").expect_err("13 MHz WAV must be refused");
        let msg = err.plain();
        assert!(msg.contains("13000000 Hz"), "{msg}");
        assert!(msg.contains(&MAX_SAMPLE_RATE.to_string()), "{msg}");
        assert!(decode_wav(std::io::Cursor::new(pcm16_wav(4_000_000))).is_err());
    }

    #[test]
    fn the_sample_rate_limit_is_inclusive_at_768_khz() {
        let ok = read_audio_bytes(pcm16_wav(MAX_SAMPLE_RATE), "wav").expect("768 kHz WAV decodes");
        assert_eq!(ok.sample_rate, MAX_SAMPLE_RATE);
        let err = read_audio_bytes(pcm16_wav(MAX_SAMPLE_RATE + 1), "wav")
            .expect_err("768001 Hz is refused");
        assert!(err.plain().contains("768001 Hz"), "{}", err.plain());
    }
}
