//! Script-form errors name their cause instead of blaming a valid operator or printing bare usage
//! (novice PROGRAM: `gk -e 'grid 2; pat tresillo' ...` blamed `grid 2`, and `gk -e` given twice just
//! printed usage).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Mono 16-bit 22050 Hz WAV of `frames` zero samples (44-byte header), as odd_sources.rs writes.
fn write_silent_wav(path: &Path, frames: u32) {
    let data_len = frames * 2;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&22050u32.to_le_bytes());
    b.extend_from_slice(&(22050u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    b.resize(44 + data_len as usize, 0);
    std::fs::write(path, b).expect("write the fixture WAV");
}

/// Run `gk ARGS SRC OUT` on a 2-second silent source and return (exit code, stderr).
fn run(tag: &str, args: &[&str]) -> (Option<i32>, String) {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let done = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(args)
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let code = done.status.code();
    let err = String::from_utf8_lossy(&done.stderr).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    (code, err)
}

#[test]
fn a_dropped_placement_is_named_instead_of_asking_for_a_placement() {
    // The user wrote a placement; it was dropped at parse. The closing line names it instead of
    // telling them to add a placement they already wrote. The `stretch` case skips the text-only
    // pre-check, so it exercises the evaluator's own closing line too.
    for (tag, script, dropped) in [
        (
            "pat-long",
            "pat +9999999999,1",
            "'pat +9999999999,1' was dropped above",
        ),
        ("grid-bad", "grid 2.5", "'grid 2.5' was dropped above"),
        (
            "pat-after-stretch",
            "stretch 0.5 | pat xyz",
            "'pat xyz' was dropped above",
        ),
    ] {
        let (code, err) = run(tag, &["-e", script]);
        assert_eq!(code, Some(2), "{tag}: {err}");
        assert!(err.contains(dropped), "{tag}: {err}");
        assert!(!err.contains("add a placement"), "{tag}: {err}");
    }
    // A glued statement is both glued and recorded as a dropped placement; the glue advice
    // wins on both the pre-check and the evaluator (stretch skips the pre-check), even when
    // the glued placement lands after another dropped statement.
    for (tag, script) in [
        ("glued-before-stretch", "pat xyz | slice /2 grid 2"),
        (
            "glued-after-stretch",
            "pat xyz | slice /2 grid 2 | stretch 0.5",
        ),
    ] {
        let (code, err) = run(tag, &["-e", script]);
        assert_eq!(code, Some(2), "{tag}: {err}");
        assert!(
            err.contains("the dropped statement above glues two statements"),
            "{tag}: {err}"
        );
        assert!(!err.contains("was dropped above"), "{tag}: {err}");
    }
    // An unknown operator is not a placement; the advice stays.
    let (code, err) = run("bogus", &["-e", "bogus 3"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("the script placed no grains: add a placement"),
        "{err}"
    );
}

#[test]
fn pat_list_answers_with_the_pattern_table_and_drops() {
    // Novice LANGUAGE #2828: `pat list` was an unknown-pattern error with no in-program list.
    let (code, err) = run("pat-list", &["-e", "grid 2 | pat list"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(
        err.contains("pat list places no grains"),
        "the note says what pat list does: {err}"
    );
    assert!(err.contains("tresillo"), "the table names patterns: {err}");
    assert!(
        err.contains("hits x X 1 # o") && err.contains("rests . - _ 0"),
        "the table shows the slot characters: {err}"
    );
}

#[test]
fn patterns_refuses_extra_words_and_options_instead_of_ignoring_them() {
    let cli = env!("CARGO_BIN_EXE_gk");
    let ok = Command::new(cli)
        .arg("patterns")
        .output()
        .expect("gk patterns runs");
    assert!(ok.status.success());
    assert!(String::from_utf8_lossy(&ok.stdout).contains("tresillo"));
    let extra = Command::new(cli)
        .args(["patterns", "song.wav", "out.wav"])
        .output()
        .expect("gk patterns extra runs");
    assert_eq!(extra.status.code(), Some(2));
    let err = String::from_utf8_lossy(&extra.stderr);
    assert!(
        err.contains("unexpected extra words after patterns"),
        "{err}"
    );
    assert!(err.contains("gk -e 'SCRIPT' patterns OUT.wav"), "{err}");
    assert!(
        extra.stdout.is_empty(),
        "no table is printed on the refusal"
    );
    let flag = Command::new(cli)
        .args(["patterns", "--pick", "2"])
        .output()
        .expect("gk patterns --pick runs");
    assert_eq!(flag.status.code(), Some(2));
    let err = String::from_utf8_lossy(&flag.stderr);
    assert!(
        err.contains("gk patterns takes no options: drop --pick"),
        "{err}"
    );
    let seed = Command::new(cli)
        .args(["patterns", "--seed", "7"])
        .output()
        .expect("gk patterns --seed runs");
    assert_eq!(seed.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&seed.stderr).contains("no --seed flag"));
    let help = Command::new(cli)
        .args(["patterns", "--help"])
        .output()
        .expect("gk patterns --help runs");
    assert!(help.status.success());
    let out = String::from_utf8_lossy(&help.stdout);
    assert!(
        out.starts_with("usage: gk patterns"),
        "patterns usage expected, not the top-level help: {out}"
    );
}

#[test]
fn semicolon_is_named_not_blamed_on_the_first_operator() {
    let (code, err) = run("semicolon", &["-e", "grid 2; pat tresillo"]);
    // Nothing places grains once the statement is dropped, so the run ends with the usual
    // "placed no grains" refusal; what matters is that the note names the `;`.
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("';' is not a separator"), "{err}");
    assert!(!err.contains("grid takes"), "{err}");
}

#[test]
fn second_e_says_one_script_per_gk() {
    let (code, err) = run("twice", &["-e", "grid 2", "-e", "pat tresillo"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("one script per gk"), "{err}");
    assert!(!err.contains("usage:"), "{err}");
}

#[test]
fn run_with_e_says_drop_run_not_join_statements() {
    // Novice PROGRAM #2797: the script already uses |, so the duplicate-script hint was nonsense.
    let (code, err) = run("run-e", &["run", "-e", "grid 4 | pat clave"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("drop run"), "{err}");
    assert!(err.contains("not -e"), "{err}");
    assert!(!err.contains("one script per gk"), "{err}");
    assert!(!err.contains("usage:"), "{err}");
}

#[test]
fn e_with_run_says_use_one_or_the_other() {
    let (code, err) = run("e-run", &["-e", "grid 2", "run", "script.gk"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("use one or the other"), "{err}");
    assert!(!err.contains("one script per gk"), "{err}");
    assert!(!err.contains("usage:"), "{err}");
}

#[test]
fn unknown_flag_after_out_is_rejected_not_written() {
    // Novice PROGRAM #2614: `--bogus` after OUT was silently taken as the output name
    // (`--bogus.wav`, exit 0) instead of the amc form's unknown-flag rejection.
    let (code, err) = run("bogus-after-out", &["-e", "grid 2", "--bogus"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("unknown flag --bogus"), "{err}");
}

#[test]
fn unknown_flag_before_source_is_rejected() {
    for (tag, flag, want) in [
        ("bogus-first", "--nope", "unknown flag --nope"),
        ("short-flag", "-x", "unknown flag -x"),
    ] {
        let (code, err) = run(tag, &["-e", "grid 2", flag]);
        assert_eq!(code, Some(2), "{tag}: {err}");
        assert!(err.contains(want), "{tag}: {err}");
    }
}

#[test]
fn extra_words_after_out_are_named_with_the_quoting_rule() {
    // Novice probe: `gk -e 'grid 1' src out extra` printed only the bare usage line.
    let (code, err) = run("extra-word", &["-e", "grid 2", "take2.wav"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("unexpected extra word after OUT: '") && err.contains("out.wav"),
        "{err}"
    );
    assert!(err.contains("must be quoted"), "{err}");
    assert!(!err.contains("cannot read"), "{err}");

    let (code, err) = run("extra-run", &["run", "grid.gk", "take2.wav"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("unexpected extra word after OUT:"), "{err}");
    assert!(!err.contains("cannot read"), "{err}");

    let (code, err) = run("extra-words", &["-e", "grid 2", "a.wav", "b.wav"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("unexpected extra words after OUT:"), "{err}");
    assert!(err.contains("src.wav") && err.contains("out.wav"), "{err}");

    let (code, err) = run("extra-repl", &["repl", "takes"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("unexpected extra word after OUTDIR:")
            && err.contains("gk repl takes one SOURCE and one OUTDIR"),
        "{err}"
    );
    assert!(!err.contains("usage:"), "{err}");

    let (code, err) = run("extra-lib", &["lib", "a.wav"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("unexpected extra word after OUT:")
            && err.contains("gk lib takes one SOURCE and one OUT.wav"),
        "{err}"
    );
    assert!(!err.contains("usage:"), "{err}");
}

#[test]
fn a_short_source_names_the_missing_beat_not_a_missing_placement() {
    // Novice PROGRAM #2615: 0.2 s source with `grid 2` said "add a placement" though
    // one was written; the floor grid is empty under 1 s, so no beat interval exists.
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-short-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("short02.wav");
    write_silent_wav(&src, 4410); // 0.2 s at 22050 Hz
    let out = dir.join("out.wav");
    let done = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "grid 2"])
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&done.stderr).into_owned();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(done.status.code(), Some(2), "{err}");
    assert!(err.contains("no beat was found in a 0.2 s source"), "{err}");
    assert!(!err.contains("add a placement"), "{err}");
}
#[test]
fn a_collapsing_stretch_alone_is_named_before_the_missing_placement() {
    // Novice PROGRAM #2677: `stretch 10000` alone said only "placed no grains" although the
    // factor collapses every start time in the 2 s source to 0 ms.
    let (code, err) = run("stretch-collapse", &["-e", "stretch 10000"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("stretch 10000"), "{err}");
    assert!(err.contains("pile up"), "{err}");
    assert!(err.contains("placed no grains"), "{err}");
    // A moderate factor alone still gets only the missing-placement refusal.
    let (code, calm) = run("stretch-calm", &["-e", "stretch 0.5"]);
    assert_eq!(code, Some(2), "{calm}");
    assert!(!calm.contains("stretch 0.5"), "{calm}");
}

#[test]
fn poly_streams_whose_lcm_overflows_are_dropped_with_a_note_not_a_panic() {
    // Seven large streams used to panic in debug (lcm multiply overflow) and wrap to a bad
    // cycle divisor in release; the poly statement is dropped with a note instead.
    let (code, err) = run(
        "poly-lcm",
        &[
            "-e",
            "grid 1 | poly 1024 against 1023 against 1021 against 1019 against 1013 against 1009 against 1007",
        ],
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("combined cycle is too long"), "{err}");
    assert!(err.contains("dropped"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn poly_more_streams_than_the_cap_is_dropped_with_a_note() {
    let many = std::iter::repeat_n("1024", 65)
        .collect::<Vec<_>>()
        .join(" against ");
    let script = format!("grid 1 | poly {many}");
    let (code, err) = run("poly-streams", &["-e", &script]);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("64 streams"), "{err}");
    assert!(err.contains("dropped"), "{err}");
}

#[test]
fn a_cap_refused_placement_is_not_reported_as_putting_no_hits_inside_the_source() {
    // `pat x cyc 0.00001` on the 2 s silent fixture asks for 400000 slots: refused at 65536.
    // The closing line used to add the false "'pat x cyc 0.00001' put no hits inside this
    // 2000 ms source" beneath the cap note.
    let (code, err) = run("pat-cap-empty", &["-e", "pat x cyc 0.00001"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("more than 65536 slots"), "{err}");
    assert!(!err.contains("put no hits"), "{err}");
    assert!(
        err.contains("'pat x cyc 0.00001' was refused at the 65536-grain cap"),
        "{err}"
    );
    // A valid placement after the refused one that really has no hit in the source still gets
    // the "put no hits" line, so the earlier refusal is not blamed for it.
    let (code2, err2) = run(
        "pat-cap-then-empty",
        &["-e", "pat x cyc 0.00001 | pat .x.. cyc 1000"],
    );
    assert_eq!(code2, Some(2), "{err2}");
    assert!(err2.contains("more than 65536 slots"), "{err2}");
    assert!(
        err2.contains("'pat .x.. cyc 1000' put no hits inside this 2000 ms source"),
        "{err2}"
    );
}

#[test]
fn a_cycle_too_long_is_not_reported_as_putting_no_hits_inside_the_source() {
    // `pat x cyc 1e306` overflows the cycle in ms; the placement is refused, so the closing
    // line must not add the false "'pat x cyc 1e306' put no hits inside this 2000 ms source".
    let (code, err) = run("pat-cycle-overflow", &["-e", "pat x cyc 1e306"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("the cycle is too long to represent at this tempo"),
        "{err}"
    );
    assert!(!err.contains("put no hits"), "{err}");
    assert!(
        err.contains(
            "'pat x cyc 1e306' was refused: its cycle is too long to represent at this tempo"
        ),
        "{err}"
    );
    // A valid placement after the refused one that really has no hit in the source still gets
    // the "put no hits" line, so the earlier refusal is not blamed for it.
    let (code2, err2) = run(
        "pat-cycle-overflow-then-empty",
        &["-e", "pat x cyc 1e306 | pat .x.. cyc 1000"],
    );
    assert_eq!(code2, Some(2), "{err2}");
    assert!(
        err2.contains("the cycle is too long to represent at this tempo"),
        "{err2}"
    );
    assert!(
        err2.contains("'pat .x.. cyc 1000' put no hits inside this 2000 ms source"),
        "{err2}"
    );
}

#[test]
fn a_ranged_placement_that_places_nothing_names_its_range() {
    // `grid 4` on a 2 s source places a grain at 0, but `grid 4 @ 75..100` keeps only the
    // 1500..2000 ms range and places none there. The closing line used to drop the range and
    // claim "'grid 4' put no hits inside this 2000 ms source", which is false un-ranged.
    let (code, err) = run("ranged-empty", &["-e", "grid 4 @ 75..100"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("'grid 4 @ 75..100' put no hits inside its range in this 2000 ms source"),
        "{err}"
    );
    assert!(!err.contains("'grid 4' put no hits"), "{err}");
    // A ranged placement refused at the cap keeps the cap reason and names the range it wrote.
    let (code2, err2) = run("ranged-cap", &["-e", "pat x cyc 0.00001 @ 25..50"]);
    assert_eq!(code2, Some(2), "{err2}");
    assert!(
        err2.contains("'pat x cyc 0.00001 @ 25..50' was refused at the 65536-grain cap"),
        "{err2}"
    );
    assert!(!err2.contains("put no hits"), "{err2}");
}

#[test]
fn a_ranged_placement_with_a_bad_range_says_it_was_dropped() {
    // A range that fails when resolved against the source drops the whole statement at
    // evaluation. The closing refusal must name it as dropped, like a parse-dropped placement,
    // not claim the placement put no hits inside its range.
    for (tag, script, note) in [
        ("raw-empty", "grid 1 @ 25..25", "range is empty"),
        ("outside", "grid 1 @ 0..150", "outside the track"),
        (
            "reversed",
            "grid 1 @ 5s..1s",
            "range start is after its end",
        ),
        ("snaps-empty", "grid 1 @ 1..2", "snaps to an empty range"),
        (
            "from-reversed",
            "grid 1 @ 25..50 from 75..50",
            "range start is after its end",
        ),
    ] {
        let (code, err) = run(tag, &["-e", script]);
        assert_eq!(code, Some(2), "{tag}: {err}");
        assert!(
            err.contains(note) && err.contains("(dropped)"),
            "{tag}: {err}"
        );
        assert!(
            err.contains(&format!("'{script}' was dropped above")),
            "{tag}: {err}"
        );
        assert!(!err.contains("put no hits"), "{tag}: {err}");
    }
}

#[test]
fn transform_only_ranges_do_not_report_the_synthetic_precheck_track() {
    // `backwards 0.5 @ 0s..5s` is valid on a 12 s track but outside this 2 s test source; the
    // text-only pre-check used to resolve it against a synthetic 10 s source and print a range
    // note that was false for the real file. The refusal still says a placement is missing.
    for (tag, script, stale, closing) in [
        (
            "transform-short-range",
            "backwards 0.5 @ 0s..5s",
            "no grains start in that range",
            "the script placed no grains: add a placement",
        ),
        (
            "transform-long-range",
            "backwards 0.5 @ 0s..100s",
            "outside the track",
            "the script placed no grains: add a placement",
        ),
        (
            "mix-transform-range",
            r#"mix "backwards 0.5 @ 0s..5s""#,
            "no grains start in that range",
            "the script placed no grains: 'mix \"backwards 0.5 @ 0s..5s\"' added no grains",
        ),
    ] {
        let (code, err) = run(tag, &["-e", script]);
        assert_eq!(code, Some(2), "{tag}: {err}");
        assert!(err.contains(closing), "{tag}: {err}");
        assert!(!err.contains(stale), "{tag}: {err}");
        assert!(!err.contains("10.0s"), "{tag}: {err}");
    }
}

#[test]
fn poly_placement_past_the_slot_cap_is_refused_with_a_note() {
    // 64 streams of 1024 on a 2-second source: 4 beats x 64 x 1024 raw slots = 262144, past
    // 65536. It used to allocate and render them all; now the poly is refused, grid 1 stays.
    let script = format!(
        "grid 1 | poly {}",
        std::iter::repeat_n("1024", 64)
            .collect::<Vec<_>>()
            .join(" against ")
    );
    let (code, err) = run("poly-slots", &["-e", &script]);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("poly 1024 against"), "{err}");
    assert!(err.contains("65536 grains over this source"), "{err}");
    assert!(err.contains("unchanged"), "{err}");
}

#[test]
fn speed_work_past_the_cap_is_refused_instead_of_hanging() {
    // 2 s silent source: grid 1 gives 4 grains of 500 ms; speed 0.0005 parses to speed_milli 1
    // (0.001), so each stretches to 11,025,000 frames, past the 4,194,304-frame work cap.
    let (code, err) = run("speed-work", &["-e", "grid 1 | speed 0.0005"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("speed is too small"), "{err}");
    assert!(err.contains("stretch-work limit"), "{err}");
    assert!(err.contains("larger speed"), "{err}");
}

#[test]
fn a_speed_that_rounds_every_grain_to_zero_is_refused_not_written_as_silence() {
    // `grid 1 | speed 1000000` (or `1e300`) used to keep the run at exit 0 and write a silent
    // file because every grain's change_tempo came back with 0 frames and was skipped.
    for (tag, script) in [
        ("speed-huge", "grid 1 | speed 1e300"),
        ("speed-large", "grid 1 | speed 1000000"),
    ] {
        let (code, err) = run(tag, &["-e", script]);
        assert_eq!(code, Some(2), "{err}");
        assert!(err.contains("speed is too large"), "{err}");
        assert!(err.contains("use a smaller speed"), "{err}");
        assert!(!err.contains("wrote "), "{err}");
    }
}

#[test]
fn a_stretch_product_that_overflows_is_named_and_unchanged() {
    // Two finite factors whose product is inf used to report "stretch inf" and pile at 0.
    let (code, err) = run(
        "stretch-inf",
        &["-e", "grid 1 | stretch 1e308 | stretch 1e308"],
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("not finite"), "{err}");
    assert!(err.contains("unchanged"), "{err}");
    assert!(!err.contains("stretch inf"), "{err}");
}

#[test]
fn non_finite_accent_is_dropped_with_a_note_not_rendered_silent() {
    // `gk -e 'grid 1 | pat tresillo acc nan'` used to accept NaN and write an all-zero WAV.
    let (code, err) = run("acc-nan", &["-e", "grid 1 | pat tresillo acc nan"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("pat tresillo acc nan"), "{err}");
    assert!(err.contains("dropped"), "{err}");
}

#[test]
fn a_dropped_statement_note_comes_before_the_wrote_summary() {
    // Novice PROGRAM #2732: `pat tresilo | grid 2` printed "wrote ..." before the "note: ... dropped",
    // so a one-line script read as success. Merge stdout and stderr into one file (cloned handle shares
    // the offset) and check the note precedes the summary.
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let log_path = dir.join("combined.txt");
    let log = std::fs::File::create(&log_path).expect("log file");
    let done = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "pat tresilo | grid 2"])
        .arg(&src)
        .arg(&out)
        .stdout(log.try_clone().expect("dup stdout"))
        .stderr(log)
        .status()
        .expect("the CLI runs");
    let combined = std::fs::read_to_string(&log_path).expect("read combined output");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(done.code(), Some(0), "{combined}");
    let note_at = combined
        .find("note:")
        .unwrap_or_else(|| panic!("no note in: {combined}"));
    let wrote_at = combined
        .find("wrote ")
        .unwrap_or_else(|| panic!("no wrote line in: {combined}"));
    assert!(
        note_at < wrote_at,
        "the note must print before the success line (note {note_at}, wrote {wrote_at}): {combined}"
    );
}

#[test]
fn a_zero_hit_placement_is_named_instead_of_asking_for_a_placement() {
    // `euclid 0 8` is a documented valid rest, a `pat` whose hits start past the source places
    // nothing, and an empty `mix` layer adds nothing; none of them is "add a placement" — the
    // user wrote a placement. Name the statement that placed nothing instead.
    let (code, err) = run("euclid-zero", &["-e", "euclid 0 8"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("'euclid 0 8' has 0 hits"), "{err}");
    assert!(!err.contains("add a placement"), "{err}");
    let (code, err) = run("pat-past-end", &["-e", "pat .x.. cyc 1000"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("'pat .x.. cyc 1000' put no hits"), "{err}");
    assert!(!err.contains("add a placement"), "{err}");
    let (code, err) = run("mix-empty", &["-e", "mix \"seed 7\""]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("'mix \"seed 7\"' added no grains"), "{err}");
    assert!(!err.contains("add a placement"), "{err}");
}

#[test]
fn extra_positional_words_are_named_for_plain_and_record_forms() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-extra-pos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .args(args)
            .output()
            .expect("the CLI runs")
    };
    // `gk src.wav out.wav extra` names the trailing word instead of calling src.wav a script.
    let done = run(&["src.wav", "out.wav", "extra.wav"]);
    assert_eq!(done.status.code(), Some(2));
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(
        err.contains("unexpected extra word after OUT: 'extra.wav'"),
        "{err}"
    );
    assert!(!err.contains("missing -e"), "{err}");
    // `gk grid 2 src.wav out.wav` (first word is an operator) still gets the missing -e hint.
    let done = run(&["grid", "2", "src.wav", "out.wav"]);
    assert_eq!(done.status.code(), Some(2));
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(err.contains("is missing -e before the script"), "{err}");
    // `--record` names extra words after OUT in both the `-e` and shorthand forms, before the mic.
    for args in [
        &["--record", "0.1", "-e", "grid 2", "out.wav", "extra.wav"][..],
        &["--record", "0.1", "grid 2", "out.wav", "extra.wav"][..],
    ] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        assert!(
            err.contains("unexpected extra word after OUT: 'extra.wav'"),
            "{args:?}: {err}"
        );
        assert!(!err.contains("Recording"), "{args:?}: {err}");
        assert!(!dir.join("recordings").exists(), "{args:?}");
    }
    // A bare script and OUT names the missing SOURCE instead of calling the script a source.
    for args in [&["grid 2", "out.wav"][..], &["grid", "out.wav"][..]] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        assert!(err.contains("is missing SOURCE"), "{args:?}: {err}");
        assert!(!err.contains("needs a script"), "{args:?}: {err}");
    }
    let done = run(&["song.wav", "out.wav"]);
    assert_eq!(done.status.code(), Some(2));
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(err.contains("needs a script"), "{err}");
    // A source filename with spaces is a path, not a script.
    for src in ["my song.wav", "Mr. Brightside"] {
        let done = run(&[src, "out.wav"]);
        assert_eq!(done.status.code(), Some(2), "{src}");
        let err = String::from_utf8_lossy(&done.stderr);
        assert!(err.contains("needs a script"), "{src}: {err}");
        assert!(!err.contains("missing SOURCE"), "{src}: {err}");
        let done = run(&[src, "out.wav", "extra.wav"]);
        assert_eq!(done.status.code(), Some(2), "{src}");
        let err = String::from_utf8_lossy(&done.stderr);
        assert!(
            err.contains("unexpected extra word after OUT: 'extra.wav'"),
            "{src}: {err}"
        );
        assert!(!err.contains("missing -e"), "{src}: {err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_script_passed_as_source_is_refused_before_any_search() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-script-source-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .args(args)
            .output()
            .expect("the CLI runs")
    };
    for (args, want_shape, want_hint) in [
        (
            &["lib", "grid 2", "out.wav"][..],
            "gk lib takes SOURCE OUT.wav, not a script",
            "gk -e 'grid 2' SOURCE out.wav",
        ),
        (
            &["lib", "grid 2"][..],
            "gk lib takes SOURCE OUT.wav, not a script",
            "gk -e 'grid 2' SOURCE OUT.wav",
        ),
        (
            &["repl", "grid 2", "takes"][..],
            "gk repl takes SOURCE OUTDIR, not a script",
            "gk -e 'grid 2' SOURCE takes/out.wav",
        ),
        (
            &["repl", "grid 2"][..],
            "gk repl takes SOURCE OUTDIR, not a script",
            "gk -e 'grid 2' SOURCE OUT.wav",
        ),
    ] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        let out = String::from_utf8_lossy(&done.stdout);
        assert!(err.contains(want_shape), "{args:?}: {err}");
        assert!(err.contains(want_hint), "{args:?}: {err}");
        assert!(err.contains("'grid 2' is a script"), "{args:?}: {err}");
        assert!(!out.contains("Searching YouTube"), "{args:?}: {out}");
        assert!(!dir.join("downloads").exists(), "{args:?}");
    }
    // An existing source file whose name happens to be an operator stays a path, not a script.
    std::fs::write(dir.join("grid"), b"").expect("fixture source");
    let done = run(&["lib", "grid", "out.wav"]);
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(!err.contains("not a script"), "{err}");
    assert!(!err.contains("Searching YouTube"), "{err}");
    // A real script file on disk is refused too, whether named .gk or with the script contents.
    for (name, args, hint) in [
        (
            "myscript.gk",
            &["lib", "myscript.gk", "out.wav"][..],
            "gk run myscript.gk SOURCE out.wav",
        ),
        (
            "myscript.gk",
            &["repl", "myscript.gk", "takes"][..],
            "gk run myscript.gk SOURCE takes/out.wav",
        ),
        (
            "grid",
            &["lib", "grid", "out.wav"][..],
            "gk run grid SOURCE out.wav",
        ),
    ] {
        std::fs::write(dir.join(name), b"grid 2\n").expect("script fixture");
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        assert!(err.contains("not a script"), "{args:?}: {err}");
        assert!(err.contains(hint), "{args:?}: {err}");
        std::fs::remove_file(dir.join(name)).expect("clean fixture");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_single_source_names_the_missing_out_for_lib_and_repl() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-missing-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .args(args)
            .output()
            .expect("the CLI runs")
    };
    for (args, want_shape, want_hint) in [
        (
            &["lib", "song.wav"][..],
            "gk lib SOURCE is missing OUT.wav",
            "gk lib song.wav out.wav",
        ),
        (
            &["repl", "song.wav"][..],
            "gk repl SOURCE is missing OUTDIR",
            "gk repl song.wav out",
        ),
    ] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        let out = String::from_utf8_lossy(&done.stdout);
        assert!(err.contains(want_shape), "{args:?}: {err}");
        assert!(err.contains(want_hint), "{args:?}: {err}");
        assert!(!err.contains("usage:"), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn suggested_commands_shell_quote_spaced_path_words() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-quote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .args(args)
            .output()
            .expect("the CLI runs")
    };
    for (args, want) in [
        (
            &["my script.gk"][..],
            "gk run 'my script.gk' SOURCE OUT.wav",
        ),
        (&["lib", "my song.wav"][..], "gk lib 'my song.wav' out.wav"),
        (&["repl", "my song.wav"][..], "gk repl 'my song.wav' out"),
        (
            &["lib", "grid 2", "my out.wav"][..],
            "gk -e 'grid 2' SOURCE 'my out.wav'",
        ),
        (
            &["repl", "grid 2", "my takes"][..],
            "gk -e 'grid 2' SOURCE 'my takes/out.wav'",
        ),
    ] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        assert!(err.contains(want), "{args:?}: {err}");
    }
    std::fs::write(dir.join("my'script.gk"), b"grid 2\n").expect("script fixture");
    let done = run(&["lib", "my'script.gk", "out.wav"]);
    assert_eq!(done.status.code(), Some(2));
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(
        err.contains(r"gk run 'my'\''script.gk' SOURCE out.wav"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn repl_without_arguments_names_source_and_outdir_and_keeps_play() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-repl-args-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    for (args, want_shape, want_hint) in [
        (
            &["repl"][..],
            "gk repl is missing SOURCE and OUTDIR",
            "gk repl SOURCE OUTDIR",
        ),
        (
            &["repl", "--play"][..],
            "gk repl --play is missing SOURCE and OUTDIR",
            "gk repl --play SOURCE OUTDIR",
        ),
        (
            &["repl", "--play", "song.wav"][..],
            "gk repl SOURCE is missing OUTDIR",
            "gk repl --play song.wav out",
        ),
    ] {
        let done = Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .args(args)
            .output()
            .expect("the CLI runs");
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        let out = String::from_utf8_lossy(&done.stdout);
        assert!(err.contains(want_shape), "{args:?}: {err}");
        assert!(err.contains(want_hint), "{args:?}: {err}");
        assert!(!err.contains("usage:"), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_script_or_file_without_source_or_out_names_what_is_missing() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-missing-arg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gk"))
            .current_dir(&dir)
            .env("PATH", "/nonexistent")
            .stdin(std::process::Stdio::null())
            .args(args)
            .output()
            .expect("the CLI runs")
    };
    for (args, want_shape, want_hint) in [
        (
            &["-e", "grid 2"][..],
            "gk -e 'grid 2' is missing SOURCE and OUT.wav",
            "gk -e 'grid 2' SOURCE OUT.wav",
        ),
        (
            &["-e", "grid 2", "song.wav"][..],
            "gk -e 'grid 2' SOURCE is missing OUT.wav",
            "gk -e 'grid 2' song.wav out.wav",
        ),
        (
            &["run", "script.gk"][..],
            "gk run script.gk is missing SOURCE and OUT.wav",
            "gk run script.gk SOURCE OUT.wav",
        ),
        (
            &["run", "script.gk", "song.wav"][..],
            "gk run script.gk SOURCE is missing OUT.wav",
            "gk run script.gk song.wav out.wav",
        ),
    ] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&done.stderr);
        let out = String::from_utf8_lossy(&done.stdout);
        assert!(err.contains(want_shape), "{args:?}: {err}");
        assert!(err.contains(want_hint), "{args:?}: {err}");
        assert!(!err.contains("usage:"), "{args:?}: {err}");
        assert!(!err.contains("Searching YouTube"), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?}: {out}");
    }
    // No script at all still gets the command's usage line.
    let done = run(&["-e"]);
    assert_eq!(done.status.code(), Some(2));
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(
        err.starts_with("usage: gk -e 'SCRIPT' SOURCE OUT.wav"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_directory_in_the_script_slot_says_it_is_a_directory_not_a_script() {
    // `gk run . SOURCE OUT.wav` used to open the folder on Unix and return the raw OS phrase
    // "cannot read script .: Is a directory" (Windows said permission denied); name the real
    // mistake instead, for a plain folder and a symlink to one.
    let dir = std::env::temp_dir().join(format!("gk-lang-err-scriptdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("scripts");
    std::fs::create_dir_all(&folder).expect("temp folder");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let scripts = {
        #[cfg(not(unix))]
        {
            vec![folder.clone()]
        }
        #[cfg(unix)]
        {
            let mut scripts = vec![folder.clone()];
            let link = dir.join("scripts-link");
            std::os::unix::fs::symlink(&folder, &link).expect("symlink");
            scripts.push(link);
            scripts
        }
    };
    for script in &scripts {
        let done = Command::new(env!("CARGO_BIN_EXE_gk"))
            .arg("run")
            .arg(script)
            .arg(&src)
            .arg(&out)
            .output()
            .expect("the CLI runs");
        let err = String::from_utf8_lossy(&done.stderr);
        assert_eq!(done.status.code(), Some(2), "{err}");
        assert!(
            err.contains("cannot read script")
                && err.contains("it is a directory, not a script file"),
            "{err}"
        );
        assert!(!err.contains("Is a directory"), "no raw OS phrase: {err}");
        assert!(!out.exists() && !dir.join("out.mp3").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_fifo_in_the_script_slot_is_refused_instead_of_blocking_the_open() {
    // `gk run fifo.gk SOURCE OUT.wav` blocked forever in `File::open` because a FIFO with no
    // writer waits for one; a pipe/FIFO, device or socket in the script slot is refused as not
    // a regular file, and stdin (`-`) is the pipe route.
    let dir = std::env::temp_dir().join(format!("gk-lang-err-scriptfifo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let fifo = dir.join("pipe.gk");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed: {made:?}");
    let src = dir.join("src.wav");
    write_silent_wav(&src, 44100);
    let out = dir.join("out.wav");
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .arg("run")
        .arg(&fifo)
        .arg(&src)
        .arg(&out)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the CLI starts");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait the CLI") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("gk run on a FIFO script blocked instead of refusing it");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let mut err = String::new();
    std::io::Read::read_to_string(child.stderr.as_mut().expect("stderr"), &mut err)
        .expect("read stderr");
    assert_eq!(status.code(), Some(2), "{err}");
    assert!(
        err.contains("cannot read script") && err.contains("it is not a regular file"),
        "{err}"
    );
    assert!(err.contains("stdin"), "names the stdin alternative: {err}");
    assert!(!out.exists() && !dir.join("out.mp3").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_relative_slice_too_tiny_at_the_real_beat_is_noted_not_silently_dropped() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("gk-lang-err-slice-beat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/reference/seam2_click_120bpm_22050.wav");
    let out = dir.join("out.wav");
    let done = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(["-e", "slice /1500 | grid 1"])
        .arg(&src)
        .arg(&out)
        .output()
        .expect("the CLI runs");
    let err = String::from_utf8_lossy(&done.stderr);
    let stdout = String::from_utf8_lossy(&done.stdout);
    assert_eq!(done.status.code(), Some(0), "{err}");
    assert!(
        err.contains(
            "'slice /1500' (statement 1): slice /N is shorter than 1 ms, you wrote /1500 (try slice /4); the slice is unchanged (dropped)"
        ),
        "the tiny slice at the real 510 ms beat says so: {err}"
    );
    assert!(stdout.contains("wrote"), "the grid still runs: {stdout}");
    assert!(out.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
