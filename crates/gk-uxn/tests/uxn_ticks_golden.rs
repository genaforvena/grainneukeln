//! Oracle golden check for the Uxn VM and the tick list (owner: oracle).
//!
//! `tests/reference/uxn_ticks_golden.json` is written by `tests/reference/make_uxn_ticks_reference.py`
//! from the Python `automixer/uxn_stream.py` and the vendored `uxncli`. Tolerance: exact string equality
//! per line, exact integer equality per tick number. Never regenerate the golden to match this VM.
//!
//! The golden is written by our own generator with `json.dumps(indent=2)`, so every key and every list
//! item sits on its own line. The reader below relies on that layout and asserts the expected case counts,
//! so a layout change or an empty parse fails loudly instead of passing with nothing checked.

use gk_uxn::vm::run_with_args;

const GOLDEN: &str = include_str!("../../../tests/reference/uxn_ticks_golden.json");

struct LineCase {
    tick: i64,
    feedback: i64,
    line: String,
}

fn field<'a>(l: &'a str, key: &str) -> Option<&'a str> {
    let t = l.trim();
    let prefix = format!("\"{key}\": ");
    t.strip_prefix(prefix.as_str())
        .map(|v| v.trim_end_matches(','))
}

fn parse_lines(src: &str) -> Vec<LineCase> {
    let mut out = Vec::new();
    let (mut tick, mut feedback, mut line) = (None::<i64>, None::<i64>, None::<String>);
    let mut in_lines = false;
    for raw in src.lines() {
        if raw.trim() == "\"lines\": [" {
            in_lines = true;
            continue;
        }
        if !in_lines {
            continue;
        }
        if let Some(v) = field(raw, "tick") {
            tick = Some(v.parse().unwrap());
        } else if let Some(v) = field(raw, "feedback") {
            feedback = Some(v.parse().unwrap());
        } else if let Some(v) = field(raw, "line") {
            let s = v.trim_end_matches(',');
            line = Some(s.trim_matches('"').to_string());
        } else if raw.trim() == "}" || raw.trim() == "}," {
            if let (Some(t), Some(f), Some(l)) = (tick.take(), feedback.take(), line.take()) {
                out.push(LineCase {
                    tick: t,
                    feedback: f,
                    line: l,
                });
            }
        }
    }
    out
}

fn parse_values(src: &str, ticks: i64, stride: i64, start: i64) -> Vec<i64> {
    let mut found: Option<Vec<i64>> = None;
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let is_match = lines[i].trim() == "\"ticks\": ".to_string() + &format!("{ticks},")
            && i + 3 < lines.len()
            && lines[i + 1].trim() == format!("\"stride\": {stride},")
            && lines[i + 2].trim() == format!("\"start\": {start},");
        if is_match {
            // lines[i + 3] is `"values": [`; the integers follow, one per line, until `]`.
            assert_eq!(
                lines[i + 3].trim(),
                "\"values\": [",
                "tick_numbers layout changed"
            );
            let mut vals = Vec::new();
            let mut k = i + 4;
            while k < lines.len() && !lines[k].trim().starts_with(']') {
                vals.push(lines[k].trim().trim_end_matches(',').parse().unwrap());
                k += 1;
            }
            found = Some(vals);
            break;
        }
        i += 1;
    }
    found.unwrap_or_else(|| {
        panic!("no tick_numbers case ticks={ticks} stride={stride} start={start}")
    })
}

fn rom() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../uxn_ctrl/paramgen.rom"
    ))
    .unwrap()
}

#[test]
fn uxn_lines_match_the_uxncli_golden() {
    let cases = parse_lines(GOLDEN);
    assert_eq!(
        cases.len(),
        28,
        "golden line-case count changed or parse failed"
    );
    let rom = rom();
    for c in &cases {
        let t = c.tick.to_string();
        let hi = (c.tick / 256).to_string();
        let mode = (c.tick / 4).to_string();
        let fb = c.feedback.to_string();
        let out = run_with_args(&rom, &[&fb, &t, &hi, &mode]).unwrap();
        let line = String::from_utf8(out).unwrap();
        assert_eq!(
            line.trim_end(),
            c.line,
            "tick {} feedback {}",
            c.tick,
            c.feedback
        );
    }
}

#[test]
fn tick_numbers_match_the_python_golden() {
    let src = GOLDEN;
    assert_eq!(gk_uxn::tick_numbers(12, 1, 0), parse_values(src, 12, 1, 0));
    assert_eq!(
        gk_uxn::tick_numbers(12, 461, 0),
        parse_values(src, 12, 461, 0)
    );
    assert_eq!(
        gk_uxn::tick_numbers(12, 461, 5),
        parse_values(src, 12, 461, 5)
    );
}
