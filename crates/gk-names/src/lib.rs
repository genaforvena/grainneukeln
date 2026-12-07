//! Output file-name clamp, ported from `cutter/sample_cut_tool.py` (`_clamp_file_name`).
//!
//! A render's stem can be longer than the filesystem allows (the params section is unbounded), so the
//! stem is clamped to `NAME_MAX` bytes. The head (the params an operator reads) is kept, the last 16
//! characters (the timestamp, which makes the name unique) are kept, and an 8-hex SHA-1 digest of the
//! FULL stem is spliced between them so two different long recipes get different names. SHA-1 is
//! implemented here so the crate has no dependency at all.

/// Filesystem name limit in bytes (ext4, xfs and tmpfs alike), as `NAME_MAX` in the Python.
pub const NAME_MAX: usize = 255;

/// Bound `stem` so that `stem + ext_bytes` fits in `NAME_MAX` bytes. Python `_clamp_file_name`.
pub fn clamp_file_name(stem: &str, ext_bytes: usize) -> String {
    if stem.len() + ext_bytes <= NAME_MAX {
        return stem.to_string();
    }
    let digest: String = sha1(stem.as_bytes())[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let char_count = stem.chars().count();
    let last16: String = stem.chars().skip(char_count.saturating_sub(16)).collect();
    let tail = format!("_{digest}{last16}");
    let budget = NAME_MAX - ext_bytes - tail.len();
    // Python: stem.encode()[:budget].decode("utf-8", "ignore") drops a split trailing sequence,
    // which is the same as cutting at the last character boundary at or before `budget`.
    let mut cut = budget.min(stem.len());
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{}", &stem[..cut], tail)
}

/// SHA-1 of `data` (FIPS 180-4). Used only for the name digest; not a security primitive here.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sha1_known_vectors() {
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // Multi-block input (more than 55 bytes after padding fits one block; this needs two).
        assert_eq!(
            hex(&sha1(&[b'a'; 1000])),
            "291e9a6c66994949b57ba5e650361e98fc36b1ba"
        );
    }

    #[test]
    fn short_stem_is_unchanged() {
        assert_eq!(
            clamp_file_name("a_b_c_2026_12_07_0241", 4),
            "a_b_c_2026_12_07_0241"
        );
    }

    #[test]
    fn stem_at_the_limit_is_unchanged() {
        let stem = "x".repeat(251);
        assert_eq!(clamp_file_name(&stem, 4), stem);
    }

    #[test]
    fn over_limit_keeps_head_digest_and_timestamp_tail() {
        let stem = "y".repeat(256);
        let out = clamp_file_name(&stem, 4);
        // budget = 255 - 4 - len("_b4521824" + 16 y) = 226 bytes of head.
        let expected = format!("{}_b4521824{}", "y".repeat(226), "y".repeat(16));
        assert_eq!(out, expected);
        assert_eq!(out.len(), 251);
    }

    #[test]
    fn multibyte_head_is_cut_on_a_character_boundary() {
        // Python: 113 'é' (226 bytes) then "_18fb35c9_2026_12_07_0241"; 226 is exactly the budget.
        let stem = format!("{}_2026_12_07_0241", "é".repeat(200));
        assert_eq!(
            clamp_file_name(&stem, 4),
            format!("{}_18fb35c9_2026_12_07_0241", "é".repeat(113))
        );
        // Python: a budget that splits a 2-byte 'é' keeps only the whole characters before it.
        let stem = format!("{}ab_2026_12_07_0241", "é".repeat(130));
        assert_eq!(
            clamp_file_name(&stem, 4),
            format!("{}_00acfce3_2026_12_07_0241", "é".repeat(113))
        );
    }

    #[test]
    fn long_params_keep_the_head_and_the_timestamp() {
        let stem = format!(
            "{}_st{}_seed7_2026_12_07_0241",
            "c".repeat(200),
            "z".repeat(40)
        );
        let out = clamp_file_name(&stem, 4);
        // Python gives 251 bytes, the same 200-'c' head, digest c36c28e1 and the timestamp tail.
        assert_eq!(out.len(), 251);
        assert!(out.starts_with(&"c".repeat(200)));
        assert!(out.ends_with("_c36c28e1_2026_12_07_0241"));
    }
}
