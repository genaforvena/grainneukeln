//! H-row grind presets, ported from `scripts/grinds/sasha_vnov_grind.sh` (the `PARAMS` table,
//! which the Python `mesh-grind-params.py sasha-vnov-b 25` generated). Data only: each entry is a
//! label and an amc line, the same tokens the CLI takes as positional `commands...`. The slicing
//! (ffmpeg in the shell) and the inbox path are NOT ported here.

/// `(label, tokens)` for the 25 renders. The tokens are what follows `amc` on the shell's `main.py ... amc $margs` of `sasha-vnov-b`. The label is the shell script's first column.
pub const SASHA_VNOV_B: &[(&str, &str)] = &[
    (
        "lib",
        "m lib lib sim lk 8 l 541 ss 1.62 s 1.0 w 4 c 500,15000 sw 50 d 54 seed 12650",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 120 ss 1.04 s 1.04 w 8 c 100,8000 rv 0.15 d 58 seed 75411",
    ),
    (
        "q",
        "m q pat aksak9 rot 11 l 157 ss 1.45 s 1.2 w 2 c 500,15000 sw 33 rv 0.3 d 41 seed 95853",
    ),
    (
        "poly",
        "m poly pr 5;4 l 182 ss 1.72 s 1.16 w 2 sw 50 d 46 seed 90495",
    ),
    (
        "q",
        "m q pat bell6 rot 0 l 383 ss 1.53 s 1.18 w 4 c 1,250 sw 66 rv 0.15 d 47 seed 13919",
    ),
    (
        "poly",
        "m poly pr 2;4 l 420 ss 1.12 s 1.19 w 2 c 300,12000 rv 0.15 d 59 seed 17465",
    ),
    (
        "lib",
        "m lib lib con lk 8 l 186 ss 0.62 s 0.75 w 2 c 40,2000 sw 66 rv 0.3 d 55 seed 31619",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 170 ss 0.65 s 1.3 w 2 c 80,4000 rv 0.15 d 41 seed 75156",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 273 ss 0.9 s 0.94 w 4 c 200,6000 sw 50 rv 0.15 d 48 seed 77551",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 427 ss 0.93 s 1.27 w 2 c 500,15000 rv 0.3 d 59 seed 47508",
    ),
    (
        "q",
        "m q pat clave32 rot 4 l 240 ss 0.79 s 1.33 w 4 c 100,8000 d 49 seed 24204",
    ),
    (
        "q",
        "m q pat rumba32 rot 6 l 205 ss 1.49 s 1.13 w 8 c 80,4000 rv 0.15 d 57 seed 42777",
    ),
    (
        "q",
        "m q pat clave32 rot 6 l 260 ss 1.61 s 0.9 w 8 c 500,15000 d 56 seed 45483",
    ),
    (
        "poly",
        "m poly pr 3;4 l 545 ss 1.13 s 0.84 w 2 c 80,4000 sw 66 rv 0.3 d 54 seed 40479",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 551 ss 1.41 s 0.98 w 8 c 500,15000 rv 0.3 d 42 seed 78497",
    ),
    (
        "lib",
        "m lib lib con lk 4 l 476 ss 1.59 s 0.82 w 2 c 300,12000 sw 66 rv 0.3 d 59 seed 49817",
    ),
    (
        "q",
        "m q pat gnawa rot 3 l 179 ss 1.27 s 1.04 w 2 c 1,250 sw 66 d 42 seed 2314",
    ),
    (
        "lib",
        "m lib lib sim lk 10 l 107 ss 0.93 s 1.26 w 4 rv 0.3 d 51 seed 22393",
    ),
    (
        "lib",
        "m lib lib con lk 6 l 523 ss 0.93 s 1.22 w 4 c 200,6000 sw 50 rv 0.15 d 42 seed 86062",
    ),
    (
        "q",
        "m q pat clave32 rot 11 l 272 ss 1.29 s 0.76 w 2 c 500,15000 d 44 seed 21740",
    ),
    (
        "q",
        "m q pat aksak9 rot 4 l 377 ss 0.85 s 1.0 w 8 c 300,12000 d 41 seed 29977",
    ),
    (
        "q",
        "m q pat teental rot 1 l 508 ss 0.76 s 0.88 w 4 sw 66 d 56 seed 39766",
    ),
    (
        "lib",
        "m lib lib sim lk 4 l 270 ss 1.52 s 0.8 w 2 c 40,2000 sw 50 d 47 seed 3271",
    ),
    (
        "lib",
        "m lib lib sim lk 8 l 244 ss 1.18 s 1.15 w 8 sw 50 d 56 seed 23262",
    ),
    (
        "q",
        "m q pat rumba32 rot 0 l 131 ss 1.5 s 0.84 w 8 c 200,6000 sw 33 d 48 seed 98562",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape only. The amc grammar is still M1 (`parse_amc_line` rejects `d`, `lk`, `sim`, `lib`,
    /// `pat`, `pr` in the rows above), so these lines cannot run on the Rust CLI yet. The
    /// parity-matrix grammar rows gate that, not this table.
    #[test]
    fn sasha_vnov_table_is_the_25_python_rows_with_seeds() {
        assert_eq!(SASHA_VNOV_B.len(), 25);
        for (label, line) in SASHA_VNOV_B {
            assert!(matches!(*label, "lib" | "q" | "poly"), "{label}");
            assert!(line.split(' ').any(|t| t == "seed"), "{line} has no seed");
        }
    }
}
