//! Oracle comparison: `r` (rewind, no clamp), `help`, `info` and the WAV toggles against
//! `tests/reference/cutter_ext_golden.json`, which `tests/reference/make_cutter_ext_reference.py` writes by
//! running Python `SampleCutter.run()` on the fixture (audio 1000 ms, begin 0, step 4, length 240.0,
//! file `fixture.wav`). Tolerance: exact stdout bytes and exact equality of every state field. Owned by
//! oracle; never edit the golden to match Rust.

use gk_cutter::{CutterState, Num};
use std::path::PathBuf;

fn check_num(name: &str, got: Num, want: &serde_json::Value, case: &str) {
    match got {
        Num::Int(i) => assert_eq!(
            want.as_i64(),
            Some(i),
            "{case}: {name} want {want}, got int {i}"
        ),
        Num::Float(f) => assert!(
            want.is_f64() && want.as_f64() == Some(f),
            "{case}: {name} want {want}, got float {f:?}"
        ),
    }
}

#[test]
fn rewind_help_info_wav_match_python_golden() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/reference/cutter_ext_golden.json");
    let text = std::fs::read_to_string(&path).expect("golden present");
    let cases: Vec<serde_json::Value> = serde_json::from_str(&text).expect("golden is JSON");
    assert_eq!(cases.len(), 15, "golden has 15 cases");

    for case in &cases {
        let label = case["input"].to_string();
        let mut s = CutterState::new(1000, 4, Num::Float(240.0));
        s.file_path = "fixture.wav".to_string();
        let mut out = String::new();
        for line in case["input"].as_array().expect("input list") {
            out.push_str(&s.handle_line(line.as_str().expect("input line")));
        }
        assert_eq!(
            out,
            case["output"].as_str().expect("output"),
            "{label}: stdout"
        );

        let st = &case["state"];
        check_num("begin", s.begin, &st["begin"], &label);
        check_num("step", s.step, &st["step"], &label);
        assert_eq!(
            Some(s.length.value()),
            st["length"].as_f64(),
            "{label}: length"
        );
        assert_eq!(
            Some(s.config_length.value()),
            st["config_length"].as_f64(),
            "{label}: config_length"
        );
        assert_eq!(Some(s.verbose), st["verbose"].as_bool(), "{label}: verbose");
        assert_eq!(Some(s.wav), st["wav"].as_bool(), "{label}: wav");
    }
}
