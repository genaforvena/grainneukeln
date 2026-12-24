//! QDesign Music Codec 1 (`QDMC`) decoder from ffmpeg 6.1.1 libavcodec/qdmc.c,
//! as the AIFF-C `wave` chunk feeds it. Output is interleaved int16 (mono or stereo).

#![allow(clippy::needless_range_loop)]

#[allow(clippy::excessive_precision)]
const AMPLITUDE_TAB: [f32; 64] = [
    1.18750000, 1.68359380, 2.37500000, 3.36718750, 4.75000000, 6.73437500, 9.50000000, 13.4687500,
    19.0000000, 26.9375000, 38.0000000, 53.8750000, 76.0000000, 107.750000, 152.000000, 215.500000,
    304.000000, 431.000000, 608.000000, 862.000000, 1216.00000, 1724.00000, 2432.00000, 3448.00000,
    4864.00000, 6896.00000, 9728.00000, 13792.0000, 19456.0000, 27584.0000, 38912.0000, 55168.0000,
    77824.0000, 110336.000, 155648.000, 220672.000, 311296.000, 441344.000, 622592.000, 882688.000,
    1245184.00, 1765376.00, 2490368.00, 3530752.00, 4980736.00, 7061504.00, 0.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
];

const QDMC_NODES: [u16; 112] = [
    0, 1, 2, 4, 6, 8, 12, 16, 24, 32, 48, 56, 64, 80, 96, 120, 144, 176, 208, 240,
    256, // 0..20
    0, 2, 4, 8, 16, 24, 32, 48, 56, 64, 80, 104, 128, 160, 208, 256, 0, 0, 0, 0, 0, // 21..41
    0, 2, 4, 8, 16, 32, 48, 64, 80, 112, 160, 208, 256, 0, 0, 0, 0, 0, 0, 0, 0, // 42..62
    0, 4, 8, 16, 32, 48, 64, 96, 144, 208, 256, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // 63..83
    0, 4, 16, 32, 64, 256, 0, 0, 0, 0, 0, 0, 0, 0, // 84..97
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // 98..111
];

const NOISE_BANDS_SIZE: [usize; 7] = [19, 14, 11, 9, 4, 2, 0];
const NOISE_BANDS_SELECTOR: [usize; 7] = [4, 3, 2, 1, 0, 0, 0];

const CODE_PREFIX: [u32; 65] = [
    0x0, 0x1, 0x2, 0x3, 0x4, 0x6, 0x8, 0xA, 0xC, 0x10, 0x14, 0x18, 0x1C, 0x24, 0x2C, 0x34, 0x3C,
    0x4C, 0x5C, 0x6C, 0x7C, 0x9C, 0xBC, 0xDC, 0xFC, 0x13C, 0x17C, 0x1BC, 0x1FC, 0x27C, 0x2FC,
    0x37C, 0x3FC, 0x4FC, 0x5FC, 0x6FC, 0x7FC, 0x9FC, 0xBFC, 0xDFC, 0xFFC, 0x13FC, 0x17FC, 0x1BFC,
    0x1FFC, 0x27FC, 0x2FFC, 0x37FC, 0x3FFC, 0x4FFC, 0x5FFC, 0x6FFC, 0x7FFC, 0x9FFC, 0xBFFC, 0xDFFC,
    0xFFFC, 0x13FFC, 0x17FFC, 0x1BFFC, 0x1FFFC, 0x27FFC, 0x2FFFC, 0x37FFC, 0x3FFFC,
];

// Pairs (first column, length). The decoded symbol is first_column - 1 (offset -1 in ffmpeg).
const HUFFTAB: [&[(u16, u8)]; 6] = [
    &[
        (1, 2),
        (10, 7),
        (26, 9),
        (22, 9),
        (24, 9),
        (14, 9),
        (8, 6),
        (6, 5),
        (7, 5),
        (9, 7),
        (30, 9),
        (32, 10),
        (13, 10),
        (20, 9),
        (28, 9),
        (12, 7),
        (15, 11),
        (36, 12),
        (0, 12),
        (34, 10),
        (18, 9),
        (11, 9),
        (16, 9),
        (5, 3),
        (2, 3),
        (4, 3),
        (3, 2),
    ],
    &[
        (1, 1),
        (2, 2),
        (3, 4),
        (8, 9),
        (9, 10),
        (0, 10),
        (13, 8),
        (7, 7),
        (6, 6),
        (17, 5),
        (4, 4),
        (5, 4),
    ],
    &[
        (18, 3),
        (16, 3),
        (22, 7),
        (8, 10),
        (4, 10),
        (3, 9),
        (2, 8),
        (23, 8),
        (10, 8),
        (11, 7),
        (21, 5),
        (20, 4),
        (1, 7),
        (7, 10),
        (5, 10),
        (9, 9),
        (6, 10),
        (25, 11),
        (26, 12),
        (27, 13),
        (0, 13),
        (24, 9),
        (12, 6),
        (13, 5),
        (14, 4),
        (19, 3),
        (15, 3),
        (17, 2),
    ],
    &[
        (2, 4),
        (14, 6),
        (26, 7),
        (31, 8),
        (32, 9),
        (35, 9),
        (7, 5),
        (10, 5),
        (22, 7),
        (27, 7),
        (19, 7),
        (20, 7),
        (4, 5),
        (13, 5),
        (17, 6),
        (15, 6),
        (8, 5),
        (5, 4),
        (28, 7),
        (33, 9),
        (36, 11),
        (38, 12),
        (42, 14),
        (45, 16),
        (44, 18),
        (0, 18),
        (46, 17),
        (43, 15),
        (40, 13),
        (37, 11),
        (39, 12),
        (41, 12),
        (34, 8),
        (16, 6),
        (11, 5),
        (9, 4),
        (1, 2),
        (3, 4),
        (30, 7),
        (29, 7),
        (23, 6),
        (24, 6),
        (18, 6),
        (6, 4),
        (12, 5),
        (21, 6),
        (25, 6),
    ],
    &[
        (1, 2),
        (3, 3),
        (4, 4),
        (5, 5),
        (6, 6),
        (7, 7),
        (8, 8),
        (0, 8),
        (2, 1),
    ],
    &[
        (2, 2),
        (1, 2),
        (3, 4),
        (7, 4),
        (6, 5),
        (5, 6),
        (0, 6),
        (4, 4),
        (8, 2),
    ],
];

const HUFF_BITS: [usize; 6] = [12, 10, 12, 12, 8, 6];

/// One flat VLC lookup table built with ffmpeg's `VLC_INIT_LE` semantics.
struct VlcTable {
    bits: usize,
    /// (len, symbol); len > 0 terminal, len < 0 subtable with this size, len == 0 invalid.
    entries: Vec<(i16, i32)>,
}

fn bitswap_32(x: u32) -> u32 {
    x.reverse_bits()
}

impl VlcTable {
    fn build(bits: usize, tab: &[(u16, u8)]) -> VlcTable {
        let mut codes: Vec<(u32, u8, i32)> = Vec::with_capacity(tab.len());
        let mut code: u64 = 0;
        for &(first, len) in tab {
            let sym = first as i32 - 1;
            codes.push((code as u32, len, sym));
            code += 1u64 << (32 - len);
        }
        let table_bits = bits;
        let mut out = VlcTable {
            bits: table_bits,
            entries: Vec::new(),
        };
        out.build_level(table_bits, &codes);
        out
    }

    /// Mirrors ffmpeg's build_table onto this flat table, returning the base index.
    fn build_level(&mut self, table_bits: usize, codes: &[(u32, u8, i32)]) -> usize {
        let table_size = 1usize << table_bits;
        let base = self.entries.len();
        self.entries.resize(base + table_size, (0, -1));
        let mut i = 0usize;
        while i < codes.len() {
            let (code, n, sym) = codes[i];
            let n = n as usize;
            if n <= table_bits {
                // bitswap of the left-aligned code has the first bit at bit 0; the low
                // table_bits of the index are the first bits of the stream.
                let mut j = (bitswap_32(code) as usize) & (table_size - 1);
                let inc = 1usize << n;
                let nb = 1usize << (table_bits - n);
                for _ in 0..nb {
                    self.entries[base + j] = (n as i16, sym);
                    j += inc;
                }
                i += 1;
            } else {
                // Subtable for all codes sharing the first table_bits bits.
                let prefix = code >> (32 - table_bits);
                let mut k = i;
                let mut sub_bits = n - table_bits;
                let mut sub_codes: Vec<(u32, u8, i32)> = Vec::new();
                while k < codes.len() {
                    let (c, ln, s) = codes[k];
                    let ln = ln as usize;
                    if ln <= table_bits || (c >> (32 - table_bits)) != prefix {
                        break;
                    }
                    let rest = ln - table_bits;
                    sub_bits = sub_bits.max(rest);
                    sub_codes.push((c << table_bits, (rest) as u8, s));
                    k += 1;
                }
                let sub_bits = sub_bits.min(table_bits);
                let root_idx = (bitswap_32(prefix) >> (32 - table_bits)) as usize;
                let sub_base = self.build_level(sub_bits, &sub_codes);
                self.entries[base + root_idx] = (-(sub_bits as i16), sub_base as i32);
                i = k;
            }
        }
        base
    }

    fn decode(&self, br: &mut BitReader, max_depth: usize) -> i32 {
        let mut index = br.peek_bits(self.bits) as usize & ((1usize << self.bits) - 1);
        let mut depth = 0usize;
        loop {
            let (len, sym) = self.entries[index];
            if len > 0 {
                br.skip_bits(len as usize);
                return sym;
            }
            if depth + 1 >= max_depth || len == 0 {
                // consume zero bits for an invalid entry at this depth (matches ffmpeg
                // SKIP_BITS with n == 0)
                br.skip_bits(0);
                return -1;
            }
            depth += 1;
            br.skip_bits(self.bits);
            let sub_bits = -len as usize;
            let sub_idx = br.peek_bits(sub_bits) as usize & ((1usize << sub_bits) - 1);
            index = sym as usize + sub_idx;
        }
    }
}

/// Little-endian bitstream (`BITSTREAM_READER_LE`): the first bit read is the LSB of a field,
/// and reads past the end see zero padding up to 8 bits past the end, as ffmpeg does.
struct BitReader<'a> {
    data: &'a [u8],
    size_bits: usize,
    pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            size_bits: data.len() * 8,
            pos: 0,
        }
    }

    fn bits_left(&self) -> i64 {
        self.size_bits as i64 - self.pos as i64
    }

    fn bit_at(&self, p: usize) -> u32 {
        if p < self.size_bits {
            ((self.data[p >> 3] >> (p & 7)) & 1) as u32
        } else {
            0
        }
    }

    fn advance(&mut self, n: usize) {
        let limit = self.size_bits + 8;
        self.pos = (self.pos + n).min(limit);
    }

    fn skip_bits(&mut self, n: usize) {
        self.advance(n);
    }

    /// `get_bits(gb, n)` for n <= 32: first stream bit is bit 0 of the result.
    fn get_bits(&mut self, n: usize) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut v = 0u32;
        for i in 0..n {
            v |= self.bit_at(self.pos) << i;
            self.advance(1);
        }
        v
    }

    /// `SHOW_UBITS(gb, n)`: peek the next n bits as a little-endian value without consuming.
    fn peek_bits(&self, n: usize) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut v = 0u32;
        for i in 0..n {
            v |= self.bit_at(self.pos + i) << i;
        }
        v
    }
}

struct Tone {
    mode: u8,
    phase: u8,
    offset: u8,
    freq: i16,
    amplitude: i16,
}

struct Qdmc {
    frame_bits: usize,
    frame_size: usize,
    subframe_size: usize,
    fft_len: usize,
    band_index: usize,
    nb_channels: usize,
    sample_rate: u32,
    checksum_size: usize,
    noise: [[[u8; 17]; 19]; 2],
    tones: [Vec<Tone>; 5],
    cur_tone: [usize; 5],
    alt_sin: [[f32; 31]; 5],
    fft_buffer: Vec<Vec<f32>>,
    noise2_buffer: Vec<f32>,
    noise_buffer: Vec<f32>,
    buffer: Vec<f32>,
    buffer_offset: usize,
    fft_offset: usize,
    rndval: u32,
    cmplx_in: Vec<(f32, f32)>,
    cmplx_out: [Vec<(f32, f32)>; 2],
    sin_table: [f32; 512],
}

fn make_sin_table() -> [f32; 512] {
    let mut t = [0.0f32; 512];
    let pi = std::f64::consts::PI;
    for (i, slot) in t.iter_mut().enumerate() {
        let x = (2.0f32 * i as f32) as f64 * pi * (0.001953125f32 as f64);
        *slot = x.sin() as f32;
    }
    t
}

fn inverse_fft(input: &[(f32, f32)], out: &mut [(f32, f32)]) {
    let n = input.len();
    let bits = n.trailing_zeros() as usize;
    for i in 0..n {
        let mut rev = 0usize;
        let mut x = i;
        for _ in 0..bits {
            rev = (rev << 1) | (x & 1);
            x >>= 1;
        }
        out[rev] = input[i];
    }
    let mut len = 2usize;
    while len <= n {
        let ang = 2.0 * std::f64::consts::PI / len as f64;
        let half = len / 2;
        let mut k = 0usize;
        while k < n {
            for j in 0..half {
                let theta = ang * j as f64;
                let wr = theta.cos() as f32;
                let wi = theta.sin() as f32;
                let (ur, ui) = out[k + j];
                let (vr, vi) = out[k + j + half];
                let tr = vr * wr - vi * wi;
                let ti = vr * wi + vi * wr;
                out[k + j] = (ur + tr, ui + ti);
                out[k + j + half] = (ur - tr, ui - ti);
            }
            k += len;
        }
        len <<= 1;
    }
}

pub(crate) struct QdmcOutput {
    pub samples: Vec<i16>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Qdmc {
    fn init(extradata: &[u8]) -> Result<Qdmc, &'static str> {
        if extradata.len() < 48 {
            return Err("extradata missing or truncated");
        }
        // Search for "frmaQDMC" while more than 8 bytes remain, then skip 8.
        let mut pos = 0usize;
        while extradata.len() - pos > 8 {
            if &extradata[pos..pos + 8] == b"frmaQDMC" {
                break;
            }
            pos += 1;
        }
        pos += 8;
        if pos + 36 > extradata.len() {
            return Err("not enough extradata");
        }
        let be32 = |at: usize| u32::from_be_bytes(extradata[at..at + 4].try_into().unwrap());
        let size = be32(pos) as usize;
        pos += 4;
        if size > extradata.len() - pos {
            return Err("extradata size too small");
        }
        if be32(pos) != u32::from_be_bytes(*b"QDCA") {
            return Err("invalid extradata, expecting QDCA");
        }
        pos += 4;
        pos += 4; // skip
        let nb_channels = be32(pos) as usize;
        pos += 4;
        if nb_channels == 0 || nb_channels > 2 {
            return Err("invalid number of channels");
        }
        let sample_rate = be32(pos);
        pos += 4;
        let bit_rate = be32(pos) as f64;
        pos += 4;
        pos += 4; // skip
        let fft_size = be32(pos);
        pos += 4;
        let checksum_size = be32(pos) as usize;
        if checksum_size >= 1usize << 28 {
            return Err("data block size too large");
        }
        let (x, frame_bits) = if sample_rate >= 32000 {
            (28000u64, 13usize)
        } else if sample_rate >= 16000 {
            (20000u64, 12usize)
        } else {
            (16000u64, 11usize)
        };
        let x = if nb_channels == 2 { 3 * x / 2 } else { x };
        let fft_order = if fft_size == 0 {
            1usize
        } else {
            (31 - fft_size.leading_zeros()) as usize + 1
        };
        let sel = (bit_rate * 3.0 / x as f64 + 0.5).floor() as i64;
        let sel = sel.clamp(0, 6) as usize;
        let band_index = NOISE_BANDS_SELECTOR[sel];
        if !(7..=9).contains(&fft_order) {
            return Err("Unknown FFT order");
        }
        if fft_size != 1u32 << (fft_order - 1) {
            return Err("FFT size not power of 2");
        }
        let frame_size = 1usize << frame_bits;
        let subframe_size = frame_size >> 5;
        let fft_len = 1usize << fft_order;

        let sin_table = make_sin_table();
        let mut alt_sin = [[0.0f32; 31]; 5];
        for g in (1..=5).rev() {
            for j in 0..((1usize << g) - 1) {
                alt_sin[5 - g][j] = sin_table[((j + 1) << (8 - g)) & 0x1FF];
            }
        }
        let mut s = Qdmc {
            frame_bits,
            frame_size,
            subframe_size,
            fft_len,
            band_index,
            nb_channels,
            sample_rate,
            checksum_size,
            noise: [[[0u8; 17]; 19]; 2],
            tones: Default::default(),
            cur_tone: [0; 5],
            alt_sin,
            fft_buffer: vec![vec![0.0f32; frame_size * 2]; 4],
            noise2_buffer: vec![0.0f32; subframe_size * 2],
            noise_buffer: vec![0.0f32; 8192],
            buffer: vec![0.0f32; 2 * 32768],
            buffer_offset: 0,
            fft_offset: 0,
            rndval: 0,
            cmplx_in: vec![(0.0, 0.0); 512],
            cmplx_out: [vec![(0.0, 0.0); 512], vec![(0.0, 0.0); 512]],
            sin_table,
        };
        s.make_noises();
        Ok(s)
    }

    fn make_noises(&mut self) {
        let bands = NOISE_BANDS_SIZE[self.band_index];
        for j in 0..bands {
            let n0 = QDMC_NODES[j + 21 * self.band_index] as usize;
            let n1 = QDMC_NODES[j + 21 * self.band_index + 1] as usize;
            let n2 = QDMC_NODES[j + 21 * self.band_index + 2] as usize;
            let base = 256 * j;
            for i in 0..(n1 - n0) {
                self.noise_buffer[base + i] = i as f32 / (n1 - n0) as f32;
            }
            let mut diff = (n2 - n1) as i32;
            for i in n1..n2 {
                self.noise_buffer[base + (n1 - n0) + (i - n1)] = diff as f32 / (n2 - n1) as f32;
                diff -= 1;
            }
        }
    }

    fn get_vlc(
        &self,
        tables: &[VlcTable; 6],
        br: &mut BitReader,
        index: usize,
        flag: bool,
    ) -> Option<i32> {
        if br.bits_left() < 1 {
            return None;
        }
        let mut v = tables[index].decode(br, 2);
        if v < 0 {
            let n = br.get_bits(3) as usize + 1;
            v = br.get_bits(n) as i32;
        }
        if flag {
            let vu = v as usize;
            if vu >= CODE_PREFIX.len() {
                return None;
            }
            v = (CODE_PREFIX[vu] + br.get_bits(vu >> 2)) as i32;
        }
        Some(v)
    }

    fn skip_label(&self, data: &[u8], br: &mut BitReader) -> bool {
        let label = br.get_bits(32);
        let checksum = br.get_bits(16) as u16;
        if label != u32::from_le_bytes(*b"QMC\x01") {
            return false;
        }
        let mut sum = 226u16;
        for i in 0..self.checksum_size.saturating_sub(6) {
            let b = data.get(6 + i).copied().unwrap_or(0);
            sum = sum.wrapping_add(b as u16);
        }
        sum == checksum
    }

    fn read_noise_data(&mut self, tables: &[VlcTable; 6], br: &mut BitReader) -> bool {
        for ch in 0..self.nb_channels {
            for band in 0..NOISE_BANDS_SIZE[self.band_index] {
                let mut v = match self.get_vlc(tables, br, 0, false) {
                    Some(v) => v,
                    None => return false,
                };
                if v & 1 != 0 {
                    v += 1;
                } else {
                    v = -v;
                }
                let mut lastval = v / 2;
                self.noise[ch][band][0] = (lastval - 1) as u8;
                let mut j = 0usize;
                while j < 15 {
                    let mut len = match self.get_vlc(tables, br, 1, true) {
                        Some(v) => v,
                        None => return false,
                    };
                    len += 1;
                    let v = match self.get_vlc(tables, br, 0, false) {
                        Some(v) => v,
                        None => return false,
                    };
                    let newval = if v & 1 != 0 {
                        lastval + (v + 1) / 2
                    } else {
                        lastval - v / 2
                    };
                    let idx0 = j + 1;
                    if len as usize + idx0 > 16 {
                        return false;
                    }
                    let mut idx = idx0;
                    let mut k = 1;
                    while idx <= j + len as usize {
                        self.noise[ch][band][idx] =
                            (lastval + k * (newval - lastval) / len - 1) as u8;
                        k += 1;
                        idx += 1;
                    }
                    lastval = newval;
                    j += len as usize;
                }
            }
        }
        true
    }

    fn add_tone(
        &mut self,
        group: usize,
        offset: i32,
        freq: i32,
        stereo_mode: i32,
        amplitude: i32,
        phase: i32,
    ) {
        if self.tones[group].len() >= 8192 {
            return;
        }
        self.tones[group].push(Tone {
            mode: stereo_mode as u8,
            phase: phase as u8,
            offset: offset as u8,
            freq: freq as i16,
            amplitude: amplitude as i16,
        });
    }

    fn read_wave_data(&mut self, tables: &[VlcTable; 6], br: &mut BitReader) -> bool {
        let mut stereo_mode = 0i32;
        for group in 0..5usize {
            let group_size = 1i32 << (self.frame_bits - group - 1);
            let group_bits = 4 - group as i32;
            let mut pos2 = 0i32;
            let mut off = 0i32;
            let mut i = 1i32;
            loop {
                let v = match self.get_vlc(tables, br, 3, true) {
                    Some(v) => v,
                    None => return false,
                };
                let mut freq = i + v;
                while freq >= group_size - 1 {
                    freq += 2 - group_size;
                    pos2 += group_size;
                    off += 1 << group_bits;
                }
                if pos2 >= self.frame_size as i32 {
                    break;
                }
                if self.nb_channels > 1 {
                    stereo_mode = br.get_bits(2) as i32;
                }
                let amp = match self.get_vlc(tables, br, 2, false) {
                    Some(v) => v,
                    None => return false,
                };
                let phase = br.get_bits(3) as i32;
                let mut amp2 = 0i32;
                let mut phase2 = 0i32;
                if stereo_mode > 1 {
                    amp2 = match self.get_vlc(tables, br, 4, false) {
                        Some(v) => v,
                        None => return false,
                    };
                    amp2 = amp - amp2;
                    phase2 = match self.get_vlc(tables, br, 5, false) {
                        Some(v) => v,
                        None => return false,
                    };
                    phase2 = phase - phase2;
                    if phase2 < 0 {
                        phase2 += 8;
                    }
                }
                if (freq >> group_bits) + 1 < self.subframe_size as i32 {
                    self.add_tone(group, off, freq, stereo_mode & 1, amp, phase);
                    if stereo_mode > 1 {
                        self.add_tone(group, off, freq, !stereo_mode & 1, amp2, phase2);
                    }
                }
                i = freq + 1;
            }
        }
        true
    }

    fn lin_calc(&mut self, amplitude: f32, node1: usize, node2: usize, index: usize) {
        let scale = 0.5f32 * amplitude;
        let mut subframe_size = self.subframe_size;
        if subframe_size >= node2 {
            subframe_size = node2;
        }
        let length = (subframe_size.wrapping_sub(node1)) & 0xFFFC;
        let base = 256 * index;
        let mut j = node1;
        let mut i = 0usize;
        while i < length {
            for x in 0..4 {
                self.noise2_buffer[j + x] += scale * self.noise_buffer[base + i + x];
            }
            i += 4;
            j += 4;
        }
        let mut k = length + node1;
        let mut off = length + base;
        let mut i = length;
        while i < subframe_size - node1 {
            self.noise2_buffer[k] += scale * self.noise_buffer[off];
            i += 1;
            k += 1;
            off += 1;
        }
    }

    fn add_noise(&mut self, ch: usize, current_subframe: usize) {
        for v in &mut self.noise2_buffer[..self.subframe_size] {
            *v = 0.0;
        }
        let base = self.fft_offset + self.subframe_size * current_subframe;
        let bands = NOISE_BANDS_SIZE[self.band_index];
        for i in 0..bands {
            let node1 = QDMC_NODES[i + 21 * self.band_index] as usize;
            if node1 > self.subframe_size - 1 {
                break;
            }
            let node2 = QDMC_NODES[21 * self.band_index + i + 2] as usize;
            let aindex = self.noise[ch][i][current_subframe / 2];
            let amplitude = if aindex > 0 {
                AMPLITUDE_TAB[(aindex & 0x3F) as usize]
            } else {
                0.0f32
            };
            self.lin_calc(amplitude, node1, node2, i);
        }
        for j in 2..self.subframe_size - 1 {
            self.rndval = 214013u32.wrapping_mul(self.rndval).wrapping_add(2531011);
            let rnd_im = (((self.rndval & 0x7FFF) as i32 - 16384) as f32)
                * 0.000030517578f32
                * self.noise2_buffer[j];
            self.rndval = 214013u32.wrapping_mul(self.rndval).wrapping_add(2531011);
            let rnd_re = (((self.rndval & 0x7FFF) as i32 - 16384) as f32)
                * 0.000030517578f32
                * self.noise2_buffer[j];
            let im_idx = base + j;
            let re_buf = 2 + ch;
            self.fft_buffer[ch][im_idx] += rnd_im;
            self.fft_buffer[re_buf][im_idx] += rnd_re;
            self.fft_buffer[ch][im_idx + 1] -= rnd_im;
            self.fft_buffer[re_buf][im_idx + 1] -= rnd_re;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_wave(
        &mut self,
        offset: i32,
        freqs: i32,
        group: usize,
        mut stereo_mode: i32,
        amp: i32,
        phase: i32,
    ) {
        if self.nb_channels == 1 {
            stereo_mode = 0;
        }
        let group_bits = 4 - group as i32;
        let pos = freqs >> (4 - group as i32);
        let amplitude = AMPLITUDE_TAB[(amp & 0x3F) as usize];
        let mut im_idx = self.fft_offset as i32 + self.subframe_size as i32 * offset + pos;
        let mut re_idx = im_idx;
        let base_pos = pos;
        let mut pindex = (phase << 6) - ((2 * (freqs >> (4 - group as i32)) + 1) << 7);
        let count = (1 << (group_bits + 1)) - 1;
        for j in 0..count {
            pindex = pindex.wrapping_add((2 * freqs + 1) << (7 - group_bits));
            let level = amplitude * self.alt_sin[group][j as usize];
            let im = level * self.sin_table[(pindex & 0x1FF) as usize];
            let re = level * self.sin_table[((pindex + 128) & 0x1FF) as usize];
            if im_idx >= 0
                && (im_idx as usize) + 1 < self.fft_buffer[0].len()
                && re_idx >= 0
                && (re_idx as usize) + 1 < self.fft_buffer[0].len()
            {
                let (chi, cre) = (stereo_mode as usize, 2 + stereo_mode as usize);
                self.fft_buffer[chi][im_idx as usize] += im;
                self.fft_buffer[chi][im_idx as usize + 1] -= im;
                self.fft_buffer[cre][re_idx as usize] += re;
                self.fft_buffer[cre][re_idx as usize + 1] -= re;
            }
            im_idx += self.subframe_size as i32;
            re_idx += self.subframe_size as i32;
            if im_idx >= 2 * self.frame_size as i32 {
                im_idx = base_pos;
                re_idx = base_pos;
            }
        }
    }

    fn add_wave0(&mut self, offset: i32, freqs: i32, mut stereo_mode: i32, amp: i32, phase: i32) {
        if self.nb_channels == 1 {
            stereo_mode = 0;
        }
        let level = AMPLITUDE_TAB[(amp & 0x3F) as usize];
        let im = level * self.sin_table[((phase << 6) & 0x1FF) as usize];
        let re = level * self.sin_table[(((phase << 6) + 128) & 0x1FF) as usize];
        let pos = self.fft_offset as i32 + freqs + self.subframe_size as i32 * offset;
        if pos >= 0 && (pos as usize) + 1 < self.fft_buffer[0].len() {
            let (chi, cre) = (stereo_mode as usize, 2 + stereo_mode as usize);
            let p = pos as usize;
            self.fft_buffer[chi][p] += im;
            self.fft_buffer[cre][p] += re;
            self.fft_buffer[chi][p + 1] -= im;
            self.fft_buffer[cre][p + 1] -= re;
        }
    }

    fn add_waves(&mut self, current_subframe: usize) {
        for g in 0..4usize {
            let mut w = self.cur_tone[g];
            while w < self.tones[g].len() {
                let (offset, freq, mode, amplitude, phase) = {
                    let t = &self.tones[g][w];
                    (
                        t.offset as i32,
                        t.freq as i32,
                        t.mode as i32,
                        t.amplitude as i32,
                        t.phase as i32,
                    )
                };
                if current_subframe < offset as usize {
                    break;
                }
                self.add_wave(offset, freq, g, mode, amplitude, phase);
                w += 1;
            }
            self.cur_tone[g] = w;
        }
        let mut w = self.cur_tone[4];
        while w < self.tones[4].len() {
            let (offset, freq, mode, amplitude, phase) = {
                let t = &self.tones[4][w];
                (
                    t.offset as i32,
                    t.freq as i32,
                    t.mode as i32,
                    t.amplitude as i32,
                    t.phase as i32,
                )
            };
            if current_subframe < offset as usize {
                break;
            }
            self.add_wave0(offset, freq, mode, amplitude, phase);
            w += 1;
        }
        self.cur_tone[4] = w;
    }

    fn flush(&mut self) {
        for b in &mut self.fft_buffer {
            for v in b.iter_mut() {
                *v = 0.0;
            }
        }
        for v in self.buffer.iter_mut() {
            *v = 0.0;
        }
        self.fft_offset = 0;
        self.buffer_offset = 0;
    }

    fn decode_frame(
        &mut self,
        data: &[u8],
        tables: &[VlcTable; 6],
        out: &mut Vec<i16>,
    ) -> Result<bool, crate::AudioError> {
        let mut br = BitReader::new(data);
        if !self.skip_label(data, &mut br) {
            return Ok(false);
        }
        self.fft_offset = self.frame_size - self.fft_offset;
        for g in 0..5 {
            self.tones[g].clear();
            self.cur_tone[g] = 0;
        }
        if !self.read_noise_data(tables, &mut br) {
            return Ok(false);
        }
        if !self.read_wave_data(tables, &mut br) {
            return Ok(false);
        }
        let channels = self.nb_channels;
        let sub = self.subframe_size;
        let frame_size = self.frame_size;
        let fft_len = self.fft_len;
        for n in 0..32usize {
            for ch in 0..channels {
                self.add_noise(ch, n);
            }
            self.add_waves(n);
            for ch in 0..channels {
                for i in 0..sub {
                    let idx = self.fft_offset + n * sub + i;
                    self.cmplx_in[i] = (self.fft_buffer[2 + ch][idx], self.fft_buffer[ch][idx]);
                    self.cmplx_in[sub + i] = (0.0, 0.0);
                }
                // Zero the rest of the FFT input when the transform is shorter than 2*sub.
                for i in 2 * sub..fft_len.min(512) {
                    self.cmplx_in[i] = (0.0, 0.0);
                }
                for i in 0..fft_len {
                    self.cmplx_out[ch][i] = (0.0, 0.0);
                }
                let input = self.cmplx_in[..fft_len].to_vec();
                inverse_fft(&input, &mut self.cmplx_out[ch][..fft_len]);
            }
            let out_start = channels * (self.buffer_offset + n * sub);
            let mut r = out_start;
            for i in 0..2 * sub {
                for ch in 0..channels {
                    self.buffer[r] += self.cmplx_out[ch][i].0;
                    r += 1;
                }
            }
            let emit = channels * (self.buffer_offset + n * sub);
            crate::ensure_source_room(out.len(), channels * sub, channels)?;
            for i in 0..channels * sub {
                let v = self.buffer[emit + i];
                let clipped = if v.is_nan() {
                    -32768.0f32
                } else {
                    v.clamp(-32768.0, 32767.0)
                };
                out.push(clipped as i16);
            }
            for ch in 0..channels {
                let start = self.fft_offset + n * sub;
                for i in 0..sub {
                    self.fft_buffer[ch][start + i] = 0.0;
                    self.fft_buffer[2 + ch][start + i] = 0.0;
                }
            }
            let zbase = channels * (n * sub + frame_size + self.buffer_offset);
            for i in 0..channels * sub {
                if zbase + i < self.buffer.len() {
                    self.buffer[zbase + i] = 0.0;
                }
            }
        }
        self.buffer_offset += frame_size;
        if self.buffer_offset >= 32768 - frame_size {
            let src = channels * self.buffer_offset;
            let dst: Vec<f32> = self.buffer[src..src + channels * frame_size].to_vec();
            self.buffer[..channels * frame_size].copy_from_slice(&dst);
            self.buffer_offset = 0;
        }
        Ok(true)
    }
}

/// Decode the SSND audio of an AIFC `QDMC` file. `extradata` is the `wave` chunk payload and
/// `block_align` its field at offset 44 (already validated by the AIFF reader).
pub(crate) fn decode_qdmc(
    audio: &[u8],
    extradata: &[u8],
    block_align: usize,
) -> Result<QdmcOutput, crate::AudioError> {
    let aiff_err =
        |msg: &'static str| crate::AudioError::Decode(format!("not a readable AIFF file: {msg}"));
    let qdmc = Qdmc::init(extradata).map_err(aiff_err)?;
    let channels = qdmc.nb_channels;
    let sample_rate = qdmc.sample_rate;
    let checksum_size = qdmc.checksum_size;
    let tables: [VlcTable; 6] = [
        VlcTable::build(HUFF_BITS[0], HUFFTAB[0]),
        VlcTable::build(HUFF_BITS[1], HUFFTAB[1]),
        VlcTable::build(HUFF_BITS[2], HUFFTAB[2]),
        VlcTable::build(HUFF_BITS[3], HUFFTAB[3]),
        VlcTable::build(HUFF_BITS[4], HUFFTAB[4]),
        VlcTable::build(HUFF_BITS[5], HUFFTAB[5]),
    ];
    let mut decoder = qdmc;
    let mut out_s16 = Vec::new();
    if audio.is_empty() {
        return Ok(QdmcOutput {
            samples: out_s16,
            channels: channels as u16,
            sample_rate,
        });
    }
    if block_align == 0 {
        return Err(aiff_err("invalid block_align"));
    }
    if block_align > 4096 {
        // aiff_read_packet computes (4096 / block_align) * block_align == 0 and fails
        // the demuxer; ffmpeg CLI reports no packets and exits 0 with no audio.
        return Ok(QdmcOutput {
            samples: out_s16,
            channels: channels as u16,
            sample_rate,
        });
    }
    let packet_size = (4096 / block_align) * block_align;
    let mut packet_at = 0usize;
    let mut decoded_any = false;
    while packet_at < audio.len() {
        let packet_end = (packet_at + packet_size).min(audio.len());
        let mut at = packet_at;
        while at < packet_end {
            if packet_end - at < checksum_size {
                // ffmpeg logs "Decoding error" and ends the stream; decoded frames before
                // the error still reach the output and ffmpeg exits 0. With no frame
                // decoded yet, ffmpeg exits with the error.
                if decoded_any {
                    return Ok(QdmcOutput {
                        samples: out_s16,
                        channels: channels as u16,
                        sample_rate,
                    });
                }
                decoder.flush();
                return Err(aiff_err("frame shorter than checksum_size"));
            }
            let frame = &audio[at..at + checksum_size];
            match decoder.decode_frame(frame, &tables, &mut out_s16) {
                Ok(true) => {}
                Ok(false) => {
                    if decoded_any {
                        return Ok(QdmcOutput {
                            samples: out_s16,
                            channels: channels as u16,
                            sample_rate,
                        });
                    }
                    decoder.flush();
                    return Err(aiff_err("invalid QDMC frame"));
                }
                Err(e) => return Err(e),
            }
            decoded_any = true;
            at += checksum_size;
        }
        packet_at = packet_end;
    }
    Ok(QdmcOutput {
        samples: out_s16,
        channels: channels as u16,
        sample_rate,
    })
}
