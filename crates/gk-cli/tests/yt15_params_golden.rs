//! Parity row 182 (YouTube grind batches, the yt15 part): `yt15_mix(i)` equals the oracle's golden for
//! all 15 mixes. The golden `tests/reference/yt15_params_golden.tsv` is the arithmetic and printf lines of
//! `scripts/grinds/yt15_grind.sh` run by bash and awk, with no feed cut and no main.py. Tolerance for ss and
//! s is 1e-9: awk prints six significant digits, so the golden is exact at that resolution.

use gk_cli::grind_presets::yt15_mix;

#[test]
fn yt15_mixes_match_the_shell_golden() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let text = std::fs::read_to_string(format!("{root}/tests/reference/yt15_params_golden.tsv"))
        .expect("golden is committed");
    let mut rows = 0;
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 6, "golden row shape: {line}");
        let i: i64 = f[0].parse().expect("i");
        let want_start: i64 = f[1].parse().expect("start_ms");
        let want_len: i64 = f[2].parse().expect("len_ms");
        let want_l: i64 = f[3].parse().expect("L");
        let want_ss: f64 = f[4].parse().expect("ss");
        let want_s: f64 = f[5].parse().expect("s");
        let got = yt15_mix(i);
        assert_eq!(got.start_ms, want_start, "mix {i} start_ms");
        assert_eq!(got.len_ms, want_len, "mix {i} len_ms");
        assert_eq!(got.l, want_l, "mix {i} L");
        assert!(
            (got.ss - want_ss).abs() < 1e-9,
            "mix {i} ss: {} vs {want_ss}",
            got.ss
        );
        assert!(
            (got.s - want_s).abs() < 1e-9,
            "mix {i} s: {} vs {want_s}",
            got.s
        );
        rows += 1;
    }
    assert_eq!(rows, 15, "golden has 15 mixes");
}
