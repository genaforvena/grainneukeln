# Release notes draft: what is new since rust-rc5

Draft for the owner to decide on. Nothing here is published or tagged. Each line names its evidence.

## New since rust-rc5

- **A statement can be limited to part of the track with `@ A..B`, and placements can read
  material from another part with `from C..D`** (owner ranges brief, 2026-12-25): ranges are
  percent by default (`@ 25..50` is the second quarter), `s` seconds or `b` beats, edges snap to
  the nearest beat of the script's grid (the 500 ms hallucinated grid on noise included), and
  statements paint left to right by grain start time (a tail that crosses an edge rings on).
  `from` remaps the kept grains' source times into `C..D` (wrapping when shorter, cut when
  longer); `pick random`/`pick onset` draw or search only inside `A..B` (or `C..D` with `from`);
  `band @ A..B` sets a per-grain band override that a later un-ranged `band` does not clear;
  ranged `slice` sets length on grains already placed (not a setting for later placements;
  operator confirmation still open); ranged `stretch` is dropped with a note pending the
  operator's rule. A bad range (reversed, empty, outside the track, mixed units, no beat grid,
  empty after snapping) drops the whole statement with a note and never falls back to the whole
  track. Seeded scripts stay deterministic: ranges edit one stream, and a ranged draw selects
  only the in-range grains. Measured on `tests/reference/seam2_click_120bpm_22050.wav`:
  `gk -e 'grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50'` writes 28 grains
  (6 reversed) where `grid 1 | pat tresillo` writes 36. Commits: design in `76434b7`/`294ee9d`
  (oracle skeptic review, DM #3073), seams 1-5 in `b06824c`, `409c116`, `eddc2b5`, `3f381a9`,
  `14af6c4` with goldens in `b4dfc7a`, `80db8bb`, `d867f7d`, `e62cccb`; docs and surfaces in
  `c3e71b7`, `a30b1d6` and `0295975` (a ranged placement that places nothing names its range in
  the refusal). A ranged `mix @ A..B` whose inner script placed grains but kept none inside the
  range adds nothing and stays quiet (the inner script did place grains, so no "placed no grains"
  note blames it); documented and tested in `541efbb`. `docs/language.md` "Ranges" has the
  grammar, evaluation order, per-operator table, error notes and worked grain logs; README shows
  the ranged example.
  `gk -e`, `gk run`, `gk repl` and the browser build (`web/explain.js`, `gk-web`) accept ranges;
  the Telegram bot (separate repo, commits `bcb5860`, `6c266e5` and `b3c4c16`, bundled `gk`
  rebuilt from `0295975`) accepts `@`/`from` in script messages; `b3c4c16` strips the standalone
  `audio` control word before script parsing, so `audio grid 4 @ 75..100` reaches gk with its
  range intact instead of falling back to `grid 1` with the range tokens dropped (oracle found
  it via a video clip, verified the fix in the sandbox on 2026-12-26). Oracle verified seams 1-5
  and end-to-end delivery (28 vs 36 grains, same bytes through the REPL, wasm eval, and a
  sandboxed bot `--local` render).
  Ranges go everywhere (owner gaps, closed 2026-12-31): the public page links its source code
  (`5ed95ed`, seen on https://genaforvena.github.io/grainneukeln/), operator cards and the
  example generator show and produce `@`/`from` (`b960026`) and the Operators section explains
  them (`259d9af`); `gk --help`, `gk patterns` and the REPL `:help` teach ranges (`be9d51d`,
  seen on a release binary built from HEAD); `docs/HOW_IT_WORKS.md` and `docs/language.md`
  have run ranged examples (`df23a35`); the bot shows and generates ranges in styles,
  suggestions, random commands, `/help`, `/commands` and `/how` in English and Russian
  (gk-bot `b217977`, service active since 11:35Z, 103 self-tests and the recipe-audio tests
  pass); novice T08 passed on the binary with `grid 1 | grid 4 @ 50..100` (5 grains kept, end
  one grain) and bot-novice passed the bot-first-use tasks. Rust CI run 52957768228 for
  `6c1f12b` passed lint, tests on Ubuntu, macOS and Windows, and all five cross-check targets
  (Linux musl x86_64/aarch64, Windows GNU/MSVC, macOS x86_64/aarch64).

- **The `--dump-grains` log format is stated explicitly** (porter probe, release binary from HEAD
  6f4eeda): `docs/language.md` named the three columns but never said they are space-separated
  whole numbers with no header or that `reversed` prints `0`/`1`, and its worked example showed
  `no`; the doc now states the format and the example matches the log (`0 0 0`). No code change.

- **A dropped statement that glues two statements always gets the glue advice**
  (oracle review of the previous entry): `gk -e 'pat xyz | slice /2 grid 2'` and the same script
  with a trailing `| stretch 0.5` took different refusal paths (`placement_error_for_seconds`
  checked `glued_placement` first, `run_script_window` checked `last_dropped_placement` first),
  so the closing line changed with the trailing statement (`the dropped statement above glues two
  statements; separate them with '|'` vs `'pat xyz' was dropped above`). Both paths now check
  `glued_placement` first and say `the dropped statement above glues two statements; separate them
  with '|'; nothing written`; `pat xyz` alone and `bogus 3` keep their prior lines. Commit
  `ab4ac05`; tests in `crates/gk-cli/tests/lang_script_errors.rs` (`glued_placement`, with and
  without `stretch`); oracle verified on the release binary and CI run 51706807278 (all targets);
  `docs/language.md` already covered both sentences.

- **A placement dropped at parse is named instead of being told to add a placement**
  (porter probe): `gk -e 'pat +9999999999,1' src.wav out.wav` (also `pat xyz`, `pat x ccyc 2`,
  `grid 2.5`, `euclid 3`) printed the parse note saying the statement was dropped and then
  `the script placed no grains: add a placement (grid, euclid, pat, poly, ...)` although the user
  wrote a placement. `Script.last_dropped_placement` records the last dropped `grid`/`euclid`/
  `pat`/`poly`/`mix` statement; when no placement survives, `placement_error_for_seconds` and
  `run_script_window` in `crates/gk-eval/src/lib.rs` now print
  `the script placed no grains: 'pat +9999999999,1' was dropped above; fix it and run again; nothing written`.
  An unknown operator (`bogus 3`) still gets the add-a-placement advice, and a surviving placement
  that places nothing (`pat xyz | euclid 0 8`) still names itself. Test
  `a_dropped_placement_is_named_instead_of_asking_for_a_placement`
  (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` updated.

- **A pattern whose cycle is too long to represent no longer claims it "put no hits inside this source"**
  (porter probe): `gk -e 'pat x cyc 1e306' src.wav out.wav` printed the refusal note (`the cycle is too
  long to represent at this tempo; the list is unchanged`) and then the false closing line
  `'pat x cyc 1e306' put no hits inside this 1000 ms source`. `run_script_window` in
  `crates/gk-eval/src/lib.rs` now prints `'pat x cyc 1e306' was refused: its cycle is too long to
  represent at this tempo; nothing written`, like the 65536-grain cap refusal; a later valid placement
  that really places nothing still gets the "put no hits" line. Test
  `a_cycle_too_long_is_not_reported_as_putting_no_hits_inside_the_source`
  (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` updated.

- **A failed capture plan no longer prints `● Recording` or leaves an empty `recordings/` folder**
  (porter probe): `gk --record 0.1 --record-device definitely-not-a-device -e 'grid 2' out.wav`
  (and a machine with no capture backend) created `recordings/`, announced `● Recording 0.1s…`,
  then exited 1 with `Record failed: capture source ... is not one this audio server offers` or
  `Record failed: no capture backend found`. `record_take` in `crates/gk-cli/src/main.rs` now
  calls `gk_capture::plan_take` before `create_dir_all` and the `● Recording` line; the folder is
  created and the banner printed only for a valid backend and source. Test
  `record_plan_failure_does_not_announce_recording_or_create_the_take_folder`
  (`crates/gk-cli/tests/lang_flag_position.rs`); README and `docs/language.md` updated.

- **A `.`/`..` in OUT, a grain log or a REPL/record take folder no longer creates a missing
  folder or replaces a same-named file** (porter probe): `gk -e 'grid 2' SRC missing/../out.wav`
  created `./missing/`; worse, `missing/../victim.wav/` skipped the folder-style refusal and
  replaced an existing `victim.wav` with audio. `lang::resolve_folder_path` resolves `.` and
  `..` lexically without creating anything (keeping symlink targets and blocked non-folders),
  and `output_paths`, `preflight_out`, `preflight_grain_log`, the REPL OUTDIR, `--record` take
  paths and `gk lib` OUT use it. A missing folder-style OUT such as `newdir/` or `newdir/.` now
  writes `newdir.wav` / `newdir.mp3` (not a new folder); an existing folder still gets
  `out.wav` / `out.mp3` inside it. Tests in `output_name.rs`, `lang_repl.rs` and
  `missing_out_dir_script.rs`; `docs/language.md` updated.

- **`stretch` no longer claims to double the output** (novice PROGRAM #3055): `docs/language.md`
  said `stretch 0.5` "doubles the output", but the novice measured 24.00 s -> 44.23 s on its
  source (`grid 4 | pick random | stretch 0.5`, 11 grains) and the click fixture gives
  275514 -> 539783 frames with `euclid 2 8` (1.96x, not 2x): starts are divided by R while each
  grain keeps its length. `docs/language.md` and `README.md` now say the output grows to fit the
  last grain, not exactly double.

- **A script `slice /N` that rounds under 1 ms at the real beat is dropped with a note, not
  silently ignored** (porter probe, gk lib vs script flag edges): parse validated `/N` against a
  dummy 1000 ms unit, so `/1021`..`/2000` survived parsing; at the click fixture's 510 ms beat
  `gk -e 'slice /1500 | grid 1'` exited 0 with no note and kept the default grain length, while
  `gk lib --slice /1500` refused it with `--slice /N is shorter than 1 ms, you wrote /1500`.
  The evaluator's `slice` branch now prints that same note and drops the statement when the real
  beat (or chained unit) rounds it to 0 ms, skipping the implicit filled grid like a parse-time
  drop. Tests `a_relative_slice_too_tiny_at_the_real_beat_says_so_and_does_nothing`
  (`crates/gk-lang/src/lib.rs`) and
  `a_relative_slice_too_tiny_at_the_real_beat_is_noted_not_silently_dropped`
  (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` updated.

- **`gk lib` names a detached `ms`/`%` suffix like the script does**
  (porter probe): `gk lib SRC OUT --slice 250 ms` and `--env 8 %` reported
  "unexpected extra word after OUT: 'ms'/'%'" instead of the script's attached-suffix hint.
  `parse_args` in `crates/gk-cli/src/lib_cmd.rs` now exits 2 with
  `write the 'ms' suffix attached: --slice 250ms (not --slice 250 ms)` and
  `write the '%' suffix attached: --env 8% (not --env 8 %)`. The same hint fires when the
  flags come before SOURCE and OUT (`gk lib --slice 250 ms SRC OUT`), where the bare word became
  positional[0] and the error used to name OUT, when a positional is missing (`gk lib --slice
  250 ms SRC` used to take `ms` as the source and search YouTube for it), and when flags follow
  SOURCE (`gk lib SRC --slice 250 ms`, where the bare word landed in the OUT slot and wrote
  `ms.wav`/`ms.mp3` with exit 0).
  Tests `a_detached_ms_or_percent_suffix_names_the_attached_form`,
  `a_detached_suffix_with_missing_source_or_out_still_names_the_attached_form` and
  `a_detached_suffix_after_source_does_not_become_out` (`crates/gk-cli/tests/lib_limits.rs`);
  `docs/language.md` updated.

- **A placement refused at the 65536-grain cap no longer claims it put no hits in the source**
  (porter probe): `gk -e 'pat x cyc 0.00001' song.wav out.wav` (400000 slots on a 2 s clip) or
  `gk -e 'euclid 1024 1024' long.wav out.wav` printed the cap note (`more than 65536 ...; the list
  is unchanged`) and then `the script placed no grains: '<stmt>' put no hits inside this N ms
  source; nothing written`, a false reason. `run_script_window` in `crates/gk-eval/src/lib.rs` now
  sees the statement's own cap note and says `'<stmt>' was refused at the 65536-grain cap; nothing
  written`; a later valid placement that really has no hit in the source still says `put no hits`.
  Test `a_cap_refused_placement_is_not_reported_as_putting_no_hits_inside_the_source`
  (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` updated.

- **A FIFO, device or socket as OUT or `--dump-grains` is refused instead of silently replaced**
  (porter probe): writing a render or grain log stages a temp sibling and renames it into place, so
  `gk -e 'grid 2' song.wav fifo.wav` or `--dump-grains fifo.log` destroyed the user's named pipe and
  left a regular file (no reader saw data), and a device path such as `--dump-grains /dev/null` was
  reported as `permission denied; choose a writable folder` because its parent folder is not
  writable. `preflight_out`, `preflight_grain_log` and `write_wav_mp3` now refuse an existing target
  that is neither a regular file nor a folder with exit 3 and `cannot write PATH: it is not a regular
  file (a pipe, device or socket); remove it or choose another path` before any audio or log is
  written (and before `gk --record` opens the mic); the FIFO/device is left untouched. Tests
  `a_fifo_or_device_grain_log_is_refused_not_replaced` and
  `a_fifo_audio_output_is_refused_not_replaced` (`crates/gk-cli/tests/lang_dump_grains.rs`);
  `docs/language.md` updated.

- **An absurd WAV header sample rate is refused instead of hanging beat tracking:** a WAV file whose
  header declared 5.6-13 MHz took over 30 s (and near `u32::MAX` would allocate gigantic FFT buffers),
  because the beat tracker's 8-second tempogram window is `8 s * rate / hop` frames and `gk-onset`'s
  FFT recomputed `sin_cos` inside every butterfly. `gk-audio` now refuses a header sample rate above
  `MAX_SAMPLE_RATE` = 768,000 Hz (the highest standard PCM rate) in `decode_wav`, `decode_aiff` and
  after `read_source`/`read_audio_bytes` with
  `the header declares N Hz, above the 768000 Hz (768 kHz) maximum sample rate gk supports`, and the
  FFT precomputes stage twiddles once (identical values and arithmetic order, so output is
  byte-identical; measured 13 MHz/4 MHz now exit 2 in ~20 ms, while the 12 s click fixture renders in
  170 ms vs 301 ms before). Tests `an_absurd_header_sample_rate_is_refused_instead_of_hanging_beat_tracking`
  and `the_sample_rate_limit_is_inclusive_at_768_khz` (`crates/gk-audio/src/lib.rs`); `README.md`,
  `docs/language.md` and `docs/rust-port.md` updated.

- **`gk --list-inputs` lists the native input first on macOS and Windows** (porter probe): the list says
  "capture backends (best first):" and `--record` picks the native cpal rung first there when no source or
  backend is pinned, but the native line was appended after the PATH ladder (`pw-record`, `parecord`, …),
  so a machine with a PATH recorder listed it last. The capture report now builds its backend lines in the
  order `plan_take` prefers, with native first; Linux output is unchanged. Test
  `backend_report_lines_list_native_first_when_native_capture_is_available`
  (`crates/gk-capture/src/lib.rs`) checks both orderings on every OS through `backend_report_lines`; the
  platform-gated `list_inputs_report_lists_the_native_backend_without_a_binary` is unchanged and runs in
  CI on macOS and Windows. `docs/language.md` and `docs/rust-port.md` updated.

- **A note can no longer echo a whole huge statement or argument:**
  a dropped 1 MiB statement (`bogus aaa...`) printed its full text in one `note:` line (1 MB of
  stderr; `grid aaa...` printed ~2 MB because the bad word was named twice), and a long valid
  statement such as `slice 999...` echoed the whole line in its note. `gk_lang::cap_note` now
  bounds each note at `MAX_NOTE_BYTES` (8192 bytes), keeping its start and the diagnosis at the
  end with `… [N bytes omitted] …` between them (cuts on UTF-8 char boundaries; capping twice is
  stable), applied to parse notes, evaluation/render notes through `cap_notes`, and the
  evaluator's `the script placed no grains` refusal line. `pat list`'s pattern table (about
  4.5 KB) is unchanged. Tests `cap_note_keeps_both_ends_and_cuts_on_a_char_boundary` and
  `a_long_dropped_statement_note_is_bounded` (`crates/gk-lang/src/lib.rs`) and
  `a_long_dropped_statement_note_is_bounded_but_still_names_the_operator`
  (`crates/gk-cli/tests/script_size_cap.rs`); `README.md`, `docs/language.md` and
  `docs/rust-port.md` updated.

- **A script with more than 100,000 valid statements is refused instead of using unbounded memory:**
  a 16 MiB single-line script of valid no-op statements (`mirror|` repeated, 2.4 million statements)
  kept a parsed statement and its strings per statement and composed a note per statement, reaching
  868 MB peak RSS and timing out at 60 s. `gk-lang` now keeps at most `MAX_SCRIPT_STATEMENTS`
  (100,000) valid statements; the 100,001st valid statement stops parsing and the whole script is
  refused with exit 2 and `the script has more than 100000 statements; split it or use fewer
  statements; nothing written`, before the source is resolved or any output is written (`gk run`),
  before the mic opens (`gk --record`) and without writing a take (`gk repl`). The cap counts the
  statements of each quoted `mix` script together with the outer statements: an inner script past
  the cap used to be silently truncated to 100,000 and run (for example dropping a trailing
  `grid 2`), and is now refused with the whole script. Measured: the 16 MiB `mirror|` script now
  exits 2 in 0.12 s at 67 MB peak RSS (debug build) with no output. Tests
  `script_with_more_than_max_statements_is_flagged_and_refused` and
  `a_mix_inner_script_counts_toward_the_statement_cap_and_cannot_bypass_it`
  (`crates/gk-lang/src/lib.rs`) and
  `a_script_over_the_statement_cap_is_refused_before_source_or_output`
  (`crates/gk-cli/tests/script_size_cap.rs`); `docs/language.md` and `docs/rust-port.md` updated.

- **A script of many bad or repeated statements can no longer flood notes or run quadratically:**
  a 1 MiB script of dropped statements (`a|a|...`) printed a `note:` per statement (32 MB of stderr,
  172 MB RSS, 11 s in a debug build), and a 1 MiB script of valid `mirror|mirror|...` timed out
  after 60 s because `note_transform_before_placement` rescanned every earlier statement (O(n^2));
  the seed-note loop had the same rescan. `gk_lang::parse` and `evaluate_with_band` now keep at
  most `MAX_SCRIPT_NOTES` (100) notes and end with one summary line `N more note(s) not shown: the
  script has more than 100 notes; fix the first ones or split the script`, while every statement is
  still numbered and counted as dropped; the placement and seed scans run once. `gk_lang::cap_notes`
  caps the notes of one source as a whole (parse, evaluation and render notes together, folding
  inner-mix summaries into one total), so a run no longer prints 202 lines and two summaries when
  both layers pass 100. Statements are
  streamed as slices of the script text and dropped statements are counted rather than listed,
  so a 16 MiB single-line script of junk statements (`a|` repeated 8M times) finishes in ~41 MB
  peak RSS (exit 2, 5.9 KB of notes) instead of aborting at ~380 MB. Tests
  `parse_notes_are_capped_with_a_count_and_every_dropped_statement_counted`,
  `cap_notes_folds_capped_layers_and_prefixed_summaries_into_one_summary`,
  `evaluation_notes_are_capped_and_many_statements_stay_linear` and
  `streaming_statements_match_split_statements` (`crates/gk-lang/src/lib.rs`) and
  `parse_and_run_notes_share_one_cap_for_one_source` (`crates/gk-eval/src/lib.rs`);
  `README.md`, `docs/language.md` and `docs/rust-port.md` updated.

- **A huge local source file is refused from its size instead of being buffered whole:** the
  whole-file decoders (`fs::read` in the WAV repair pass, MP3, Ogg, FLAC, M4A, AAC, WebM) read a
  source file into memory before `MAX_SOURCE_SAMPLES` could refuse it, so a multi-GiB file (for
  example a sparse `.mp3`) exhausted memory. `read_source` now checks `fs::metadata` first and
  refuses a file over `MAX_SOURCE_BYTES` (513 MiB: 512 MiB of 64-bit samples at the sample cap
  plus 1 MiB header/tag headroom) with `cannot read source …: the source file is too large:
  N bytes exceeds 537919488-byte file limit …` (exit 2, nothing written). Test
  `a_source_file_over_the_file_limit_is_refused_before_decoding` in `crates/gk-audio/src/lib.rs`;
  `README.md`, `docs/language.md` and `docs/rust-port.md` updated.

- **A huge or endless script input is refused instead of exhausting memory:** `gk run FILE` and the
  stdin script forms (`gk run -`, `gk -e -`, `gk --record ...`) read the script with an unbounded
  `fs::read`/`read_to_end`; a 1 GiB sparse file named as the script under a 256 MiB limit failed
  with `cannot read script …: out of memory`, and `/dev/zero` read until memory ran out. Script
  files and stdin are now capped at 16 MiB (`MAX_SCRIPT_BYTES`), refused with exit 2 and
  `cannot read script …: the script is larger than 16 MiB (16777216 bytes); pass audio as SOURCE,
  not as the script` before SOURCE is resolved or any output is written; a regular file already
  over the cap is refused from metadata without reading a byte. The `gk repl` line reader uses the
  same 16 MiB cap (`cannot read the script line: the line is larger than 16 MiB …`, exit 2, no take
  written). Tests
  `a_script_file_over_the_cap_is_refused_before_source_or_output`,
  `a_stdin_script_over_the_cap_is_refused_in_run_and_record` and
  `a_repl_line_over_the_cap_is_refused`
  (`crates/gk-cli/tests/script_size_cap.rs`); `README.md` and `docs/language.md` updated.

- **A SOURCE filename that begins or ends with a space is read under its exact name:** `gk -e
  'grid 2' " song.wav" out.wav` and `gk -e 'grid 2' "song.wav " out.wav` for real files trimmed
  the argument to `song.wav` and failed with `cannot read source song.wav: no such file` (the
  same in `gk lib` and `gk repl`); only URL/search detection needed trimming. `source::resolve`
  now returns an existing path (or broken symlink, which reaches the regular-file read error
  under its own name) literally and trims only non-path URL/search text; `gk-audio`'s
  `read_source`/`read_audio_bytes` trim whitespace around the extension so `"song.wav "` still
  chooses the WAV decoder. Test
  `a_source_filename_with_edge_spaces_is_read_under_its_exact_name`
  (`crates/gk-cli/tests/source_names.rs`, Unix); `README.md` and `docs/language.md` updated.

- **Closing gk's stdout or stderr pipe no longer panics:** `gk patterns | true`, `gk --help | true`
  and `gk --list-inputs | true` printed Rust's `failed printing to stdout: Broken pipe (os error 32)`
  and exited 101 because `println!` panics when stdout's reader is gone; the same panic hit
  error messages on stderr (`gk --bogus 2>&1 | true`). All gk stdout now goes through
  `gk_cli::out!`/`outln!` and all stderr through `gk_cli::err!`/`errln!`, which drop the write
  error; gk exits 0 on a closed stdout and its ordinary exit code (2 on a bad flag) on a closed
  stderr, with no panic text. Tests `closed_stdout_pipe_is_not_a_panic` and
  `closed_stderr_pipe_is_not_a_panic` (`crates/gk-cli/tests/broken_pipe.rs`).

- **A pipe/FIFO, device or socket named as SOURCE is refused instead of hanging gk forever:**
  `gk -e 'grid 2' pipe.wav out.wav` with a FIFO at `pipe.wav` blocked indefinitely, even after a
  writer closed: `read_wav` opens the path twice (the chunk-plan pass, then the decode/repair
  pass), so the second `File::open` on the FIFO waited for a new writer. `gk_audio::read_source`
  now checks `metadata` first and refuses any non-regular file with
  `cannot read source …: it is not a regular file (a pipe, device, socket or folder); gk reads
  audio from regular files` (exit 2, nothing opened or written); a folder is still refused earlier
  by the CLI source resolver with its directory message. Test
  `a_pipe_source_is_refused_instead_of_hanging_when_it_is_reopened` (`crates/gk-audio`);
  README, `docs/language.md` and `docs/rust-port.md` updated.

- **A URL response over 512 MiB is refused instead of buffered until gk runs out of memory:**
  the native downloader read the whole response into a `Vec` with no size limit, so a direct
  `http(s)://` link serving a huge or endless body made gk grow until the kernel killed it
  (reproduced on 2026-12-24: a 200 MiB localhost body under a 300 MB cap aborted with
  `memory allocation of 268435456 bytes failed`, exit 134; on the public bot a user-supplied link
  could exhaust the sandbox). `http::finish` now refuses a `Content-Length` above 512 MiB before
  reading and stops a streamed body at 512 MiB with `response is too large: ... above the 512 MiB
  limit` / `the response is larger than the 512 MiB limit`, saving nothing; the limit covers every
  native HTTPS response (search/player JSON and streams too) and is still large enough for a
  25-minute 44.1 kHz stereo WAV. Test `oversized_body_is_refused_instead_of_buffered`
  (`crates/gk-youtube/src/http.rs`); README, `docs/language.md` and `docs/rust-port.md` updated.

- **A decoded source past 2^26 interleaved f32 samples is refused before its sample vector grows
  past the cap:** decoding expands compressed audio to f32 (duration × rate × channels × 4 bytes),
  so the 512 MiB URL body cap alone did not bound memory; a 1.2 MB 5-minute 32 kbps mono 44.1 kHz
  MP3 measured 136 MB peak RSS, and a 512 MiB compressed URL would need tens of GB. `gk-audio` now
  defines `MAX_SOURCE_SAMPLES = 1 << 26` (67,108,864 interleaved f32 samples, 256 MiB) and checks
  incrementally before growing any decoder's sample vector (`decode_wav`, AIFF/W64, symphonia-based
  decoders, chained Ogg joins, QCELP/QDMC/QDM2), and WAV/W64 ADPCM and G.711 expansions check the
  decoded sample count before allocating their expanded PCM (W64 propagates the refusal through
  `rebuild_w64`). A source past it is refused with
  `cannot read source …: decoded source is too large: <N> interleaved samples in <C> channel(s)
  exceed the 67108864-sample limit (2^26 f32 samples, 256 MiB)` (exit 2, nothing written). A cut
  WAV/AIFF/W64 whose header claims more than the file is measured against the data actually present,
  and M4A edit-list, WebM DiscardPadding/pre-skip and Ogg Opus trims count only the samples returned.
  This is a deliberate divergence from the Python reference (which reads unbounded); a 25-minute mono
  44.1 kHz source fits while stereo 44.1 kHz hits the boundary at 12.68 minutes (the bot's largest gk
  input, 10-minute stereo 44.1 kHz, is 52,920,000 samples). Tests
  `source_cap_boundary_wav_8000hz_mono_8bit` (exactly 2^26 decodes, +1 refused naming the count/limit/
  channels), `cut_wav_with_oversize_data_claim_decodes_the_frames_present`,
  `oversize_adpcm_expansion_is_refused_before_allocating_samples`,
  `oversize_ms_adpcm_expansion_is_refused_before_allocating_samples`,
  `oversize_g711_expansion_is_refused_before_allocating_pcm` and
  `oversize_w64_g711_is_refused_through_rebuild_w64` (`crates/gk-audio`); the plain PCM/64-bit/float
  rebuild path of `rebuild_wav` (WAVE_FORMATEXTENSIBLE valid bits, 64-bit PCM/float) checks the
  decoded count before copying the data chunk (test
  `oversize_plain_pcm_is_refused_by_rebuild_before_copying_the_data_chunk`);
  `README.md`, `docs/language.md` and `docs/rust-port.md` updated.

- **The render frame ceiling is 2^26 (about 25 min at 44.1 kHz), not 2^29:**
  `gk -e 'grid 1 | stretch 0.0005'` on the 12 s 22050 Hz click fixture planned 517,304,245 frames and
  asked for a 2,069,216,980-byte f32 buffer; under a 300 MB memory cap it aborted with
  `memory allocation of 2069216980 bytes failed` (exit 134) instead of a script error. On the
  shared 5 GiB plant a Telegram user could trigger the same multi-GB allocation through the bot.
  `MAX_RENDER_FRAMES` is now `1 << 26` (67,108,864 frames, 512 MiB as stereo f32; still above a
  20-minute 44.1 kHz source), so the same script is refused before allocating with the existing
  `stretch is too small: ... past the 67108864-frame limit` message (exit 2). Test
  `render_frame_limit_stays_within_the_memory_budget` (`crates/gk-eval`); `docs/language.md` and
  `docs/rust-port.md` updated.

- **A direct URL whose extension disagrees with the container is saved under the body's real format:**
  a link ending `.mp3` that serves FLAC (or `.m4a` serving WebM, `.wav` serving Ogg/Opus) used to be
  saved as `name.mp3` and then refused by the extension-based decoder, though the Python reference
  decoded the body through ffmpeg by probing its content. The downloader now compares the sniffed
  container with the URL extension's format family and uses the sniffed extension when they differ
  (same-family names such as `.aifc`/`.aiff` and `.opus`/`.ogg` keep the URL's spelling), and the
  magic sniffer skips a leading ID3v2 tag to find the container beneath it. Test
  `direct_url_uses_the_body_format_when_the_url_extension_disagrees` (`crates/gk-youtube`); a
  localhost `/wrong.mp3` serving `F1.flac` now saves `downloads/wrong.flac` and renders. `README.md`
  and `docs/language.md` updated.

- **A direct URL naming `.w64` or `.aifc` keeps its name, and extensionless Wave64 is sniffed; a WMA/ASF body is refused clearly:**
  the download sniffer's extension list dropped the accepted decoder formats Wave64 and AIFC, so a
  URL ending `.w64` (or an extensionless URL serving Wave64, whose magic was not sniffed) failed
  with `the URL returned no recognised audio`, and `.aifc` was saved as `name.aifc.aiff`. Both
  extensions and the Wave64 `riff`/`wave` GUID sniff are now recognised, while a WMA/ASF body (which
  gk has no decoder for) is refused with `the URL returned WMA/ASF audio, which gk cannot decode`
  instead of being saved as `.wma` and failing later. Test `direct_urls_keep_w64_and_aifc_and_refuse_wma`
  (`crates/gk-youtube`); a localhost `/ref.w64` now saves `downloads/ref.w64` and renders. `README.md`
  and `docs/language.md` updated.

- **A direct-URL download of raw AAC (ADTS) is saved as `.aac`, not misnamed `.mp3`:**
  the magic-byte sniffer treated any `FF Fx` frame sync as MP3, but ADTS AAC starts with the same
  12-bit sync (`FF F1`/`FF F9`, layer bits `00`) as raw MP3 (`FF FB`/`FF F3`, non-zero layer), so a
  URL with no audio extension serving AAC was saved as `name.mp3` and then refused by the MP3
  decoder. ADTS now sniffs as `.aac` and MP3 still as `.mp3`. Test
  `direct_url_sniffs_adts_aac_separately_from_raw_mp3` (`crates/gk-youtube`); a localhost `/stream`
  serving `tests/reference/decode/F1.aac` now saves `downloads/stream.aac` and renders. `docs/language.md`
  lists AAC in the sniffed formats.

- **A direct-URL download refuses an HTML page that starts with a BOM, comment or `<head>`:** the
  HTML check only matched bodies beginning `<!doctype html` or `<html`, so a page whose first bytes
  were a UTF-8 BOM, `<!-- … -->`, `<head>` or other markup at a `.wav`/`.mp3` URL was saved into
  `downloads/` and then failed as `not a readable WAV`/`MP3`, leaving the junk file behind. Any body
  whose first non-BOM, non-whitespace character is `<` is now refused as an HTML page before
  saving, as no supported audio container starts with `<`. Test cases in
  `direct_urls_name_from_path_or_magic_and_refuse_html` (`crates/gk-youtube`).
- **A long Unicode title or URL segment no longer fails to save after downloading:** YouTube titles
  and direct-URL file names have their stems capped at 150 UTF-8 bytes on a character boundary
  (the extension is appended after the cap) instead of 150 characters, so a 150-emoji path
  (600 bytes) no longer fails with `File name too long` on a 255-byte filesystem name limit. ASCII names are unchanged. Test
  `long_unicode_download_names_stay_under_the_filesystem_name_limit` in `crates/gk-youtube`, and a
  localhost 150-emoji URL now saves and renders.

- **An aborted `gk --record` take no longer leaves an unexplained partial WAV in `recordings/`:**
  Ctrl-C/SIGTERM/SIGHUP stops the recorder child and deletes the partial take (`record stopped by
  signal N; partial take discarded`); if the file cannot be removed, gk names its path and the
  error. Test `record_signal_cleanup` in `crates/gk-cli/tests/record_signal_cleanup.rs`; README and
  docs/language.md updated.

- **A downloaded source no longer lands in a doubled `downloads/downloads/` folder:** the CLI
  passed `<out dir>/downloads` to `gk_youtube::download_native`, which appends `downloads/` itself,
  so a YouTube URL or picked search hit was saved at `<out dir>/downloads/downloads/<title>.m4a`
  instead of the documented `<out dir>/downloads/<title>.m4a`. The resolver now passes the output
  directory; test `a_url_downloads_into_downloads_beside_the_output` in `crates/gk-cli/src/source.rs`.
  Any non-YouTube `http(s)://` source URL is now fetched directly as an audio file into
  `downloads/` beside the output files (an existing-folder OUT gets `OUT/downloads/`), named from the URL path, or sniffed from the container's magic bytes
  when the path has no audio extension, matching what the reference's generic yt-dlp extractor
  did for direct media links; an HTML page or unrecognised body is refused with `download from HOST
  failed: …` without saving anything, even when the URL path ends in an audio extension. README and docs/language.md state both paths.

- **Malformed Ogg/Opus and Ogg/Vorbis streams decode like ffmpeg 6.1.1 and no longer break valid
  audio:** a zero-segment page (e.g. a trailing header-only page) used to panic; gk now ignores it.
  Ogg Vorbis comment and setup headers must carry their `\x03vorbis`/`\x05vorbis` prefixes, Ogg
  BOS flags are ignored like ffmpeg, an arbitrary `OpusTags` payload is rewritten to a minimal
  comment header, Ogg Opus pre-skip is clamped to 24000 samples (WebM keeps the full u16), and a
  repeated `OpusTags` packet is dropped (carrying its EOS flag to the previous page with the CRC
  recomputed). The Opus granule scan stops at the stream's EOS page, so a trailing empty page
  (granule 0) no longer resets the trim to 0 samples. Tests in `crates/gk-audio`:
  `ogg_vorbis_comment_and_setup_prefixes_are_checked_like_ffmpeg`,
  `ogg_bos_flags_are_ignored_like_ffmpeg`, `ogg_opus_tags_payload_is_ignored_like_ffmpeg`,
  `ogg_opus_preskip_is_clamped_to_24000_like_ffmpeg`,
  `ogg_duplicate_opus_tags_packets_are_dropped_like_ffmpeg`,
  `ogg_opus_granule_stops_at_eos_page`; docs/rust-port.md records the probes.

- **Malformed M4A box shapes decode like ffmpeg:** a top-level box with size 0 extends to EOF, a
  nested box with size 0 or past its parent's end is clamped, an `edts` that swallows `mdia` is
  shrunk to its leading `elst`, a size-4/8 `elst` is replaced by a `free` box, a size-8 `edts`
  folds its following `elst` back inside, and an `elst` version other than 0/1 is read as 0.
  Tests `m4a_top_level_size_zero_extends_to_eof_like_ffmpeg`,
  `m4a_nested_size_zero_and_oversized_boxes_decode_like_ffmpeg`,
  `m4a_size4_and_8_and_odd_elst_versions_decode_like_ffmpeg`; an edit list that leaves no audio
  samples decodes to a zero-sample stream like ffmpeg, and the gk CLI then refuses a 0.0 s
  source (`no beat was found in a 0.0 s source; nothing written`, exit 2) where ffmpeg writes
  an empty stream (`/var/tmp/gkwavprobe/m4a_empty_elst.py`, 2026-12-23).

- **Malformed FLAC metadata and frames match ffmpeg:** a CRC-16 zero inside a frame payload no
  longer ends the frame walk early (a valid encoder stream lost the rest of its audio); a second
  STREAMINFO, `max_blocksize` 0 or below 16, and a STREAMINFO sample size disagreeing with the
  frame header are refused; frames whose block size exceeds `max_blocksize` are dropped; and a
  `fLaC` metadata chain that never terminates decodes as empty audio instead of raw-frame salvage.
  Tests `flac_frame_walk_ignores_early_crc16_zero_in_payload`,
  `flac_second_streaminfo_and_zero_max_blocksize_are_refused_like_ffmpeg`,
  `flac_streaminfo_sample_size_mismatch_refused_like_ffmpeg`,
  `flac_streaminfo_max_blocksize_drops_oversized_frames_like_ffmpeg`,
  `flac_broken_metadata_chain_with_frames_decodes_empty_like_ffmpeg`.

- **A tiny sub-16 Hz source no longer balloons in memory for its MP3:** `encode_mp3` linear-resamples
  inputs below 16 Hz to 8 kHz; it used to build the whole expanded f32 stream and then a whole i16
  PCM copy, so a 49 KB 1 Hz AIFC source expanded 8000-fold took 1.2 GiB RSS (~15 s) and a file
  near the 2^29-frame ceiling would allocate GiB and abort. The resample and quantization now run
  per LAME chunk (byte-identical MP3 output, same RSS ~107 MB, ~12 s for that source); test
  `low_sample_rate_input_resamples_up_into_a_sized_buffer` now also crosses the encode chunk
  boundary (60 s at 1 Hz -> 480000 frames). docs/rust-port.md says so.

- **A mistyped `--record` length names the length, not extra words:**
  `gk --record 15s -e 'grid 1' out.wav`, `gk --record 15s run FILE out.wav` and the shorthand
  `gk --record 5s 'grid 1' out.wav` used to say `unexpected extra words after OUT: ...` because
  `15s`/`5s` did not parse as seconds and was read as the SCRIPT. The record branch now refuses
  it with `--record takes seconds, not "15s"` (exit 2, before the mic opens or `recordings/` is
  created) for a duration-like leading word; a genuine extra word after OUT still gets the
  extra-word error. Test
  `record_seconds_that_is_not_a_number_before_the_script_command_is_refused_as_seconds`
  (`crates/gk-cli/tests/lang_flag_position.rs`); docs/language.md says so.

- **AIFC `QDM2` (QDesign Music 2) decodes like ffmpeg:** AIFF-C files with the `QDM2`
  compression tag used to be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's
  `qdm2` decoder (channels/rate from the `wave` chunk, 1-2 channels, float MPEG synthesis
  filter and RDFT, int16 output within 4 LSB of ffmpeg). Test `aiff_qdm2_decodes_like_ffmpeg`
  (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so.

- **A truncated QDM2/QDMC `wave` chunk no longer crashes gk:** an AIFC file cut inside the
  `wave` extradata made gk panic slicing past EOF; it is now refused with the same unreadable
  message as ffmpeg 6.1.1 (`Failed to read extradata of size N`). Test
  `aiff_qdm2_truncated_wave_extradata_is_refused_like_ffmpeg`; docs/rust-port.md says so.

- **Audio with a huge sample rate no longer stalls tempo detection:** the onset tempogram
  computed each frame's autocorrelation as an O(win^2) sum, so a 1 MHz clip (8 s window = 15625
  frames) took ~9 s even on 2 ms of audio; it now uses a zero-padded FFT per frame like
  librosa (same output bytes). Test `huge_sample_rate_tempo_is_fast` (`crates/gk-onset/src/beat.rs`).

- **AIFC `QDMC` (QDesign Music 1) decodes like ffmpeg:** AIFF-C files with the `QDMC`
  compression tag used to be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's
  `qdmc` decoder (channels/rate/frame size from the `wave` chunk, 1-2 channels, int16 output
  within 4 LSB of ffmpeg). Test `aiff_qdmc_decodes_like_ffmpeg` (`crates/gk-audio/src/lib.rs`);
  docs/rust-port.md says so.

- **AIFC `Qclp` (QCELP) decodes like ffmpeg:** AIFF-C files with the `Qclp` compression tag
  used to be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's `qcelp` decoder
  (160 mono samples per packet, full rate 35 bytes or half rate 17 bytes selected by a
  `wave` chunk after COMM, persistent state, float output bit-identical to ffmpeg). Test
  `aiff_qcelp_decodes_like_ffmpeg` (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so.

- **AIFC `GSM ` decodes like ffmpeg:** AIFF-C files with the `GSM ` compression tag used to
  be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's 13 kbit/s `gsm` decoder
  (33-byte packets of 160 samples, mono regardless of COMM channels, persistent state). Test
  `aiff_gsm_decodes_like_ffmpeg` (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so.

- **AIFC `G726` decodes like ffmpeg:** AIFF-C files with the `G726` compression tag used to
  be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's `g726le` decoder (mono
  only, 5-bit 40 kbit/s little-endian bitstream, 4096-byte packet boundaries, persistent
  predictor and quantizer-adaptation state). Test `aiff_g726_decodes_like_ffmpeg`
  (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so.

- **AIFC `G722` decodes like ffmpeg:** AIFF-C files with the `G722` compression tag used to
  be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's `g722` decoder (mono
  regardless of the COMM channel count, two samples per byte, two-band adaptive predictor
  and QMF state). Test `aiff_g722_decodes_like_ffmpeg` (`crates/gk-audio/src/lib.rs`);
  docs/rust-port.md says so.

- **AIFC `MAC3` and `MAC6` (MACE) decode like ffmpeg:** AIFF-C files with the `MAC3` or
  `MAC6` compression tags used to be refused as unsupported; gk now decodes them like
  ffmpeg 6.1.1's `mace3`/`mace6` (1 or 2 channels, persistent per-channel predictor and
  adaptive factor, trailing partial group dropped, all-dropped or >2-channel payloads
  refused). Test `aiff_mac3_and_mac6_decode_like_ffmpeg`
  (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so.

- **AIFC `CBD2` and `SDX2` DPCM decode like ffmpeg:** AIFF-C files with the `CBD2`
  (Cuberoot-Delta-Exact) or `SDX2` (Squareroot-Delta-Exact) compression tag used to be
  refused as unsupported; gk now decodes them like ffmpeg 6.1.1's `dpcm` decoder (even
  bytes reset the channel predictor, signed square/cube deltas with int16 clipping, at
  most 2 channels, odd stereo tail dropped, one-byte stereo payload refused). Test
  `aiff_cbd2_and_sdx2_decode_like_ffmpeg`
  (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so.

- **AIFC `ADP4` (Westwood IMA ADPCM) decodes like ffmpeg:** AIFF-C files with the `ADP4`
  compression tag used to be refused as unsupported; gk now decodes them like ffmpeg 6.1.1's
  `adpcm_ima_ws` (low-nibble then high-nibble frames per channel byte, persistent state,
  at most 2 channels). Test `aiff_adp4_decodes_like_ffmpeg` (`crates/gk-audio/src/lib.rs`);
  docs/rust-port.md records it and the one ffmpeg quirk (an unwritten last frame for an
  odd-length stereo payload).

- **A truncated ADTS AAC file with one complete frame decodes that frame like ffmpeg:** a `.aac`
  cut after its first complete ADTS frame (plus part of the next, or exactly the one frame) was
  rejected because symphonia's probe needs a second frame header; gk now decodes the complete
  frame (1024 samples), matching ffmpeg 6.1.1. `decode_aac_data` in
  `crates/gk-audio/src/lib.rs`; test
  `aac_single_complete_frame_plus_cut_next_frame_decodes_like_ffmpeg`; docs/rust-port.md says so.

- **A Wave64 cut inside its `fmt ` chunk is refused instead of panicking:** a `.w64` cut after the
  `fmt ` GUID and part of its size (e.g. the first 60 bytes of a 4104-byte PCM file) made
  `rebuild_w64` slice past EOF (`range start index 64 out of range for slice of length 60`).
  ffmpeg 6.1.1 refuses those prefixes too (exit 183/187); gk now reports `not a readable Wave64`
  and decodes complete files unchanged. Test `w64_cut_inside_the_fmt_chunk_is_refused_not_panicked`
  (`crates/gk-audio/src/lib.rs`); docs/rust-port.md says so. Truncation fuzzing of every committed
  decode fixture at 0..400 bytes and spaced cuts found no other panic.

- **IMA ADPCM with an invalid step index keeps earlier blocks like ffmpeg:** ffmpeg's
  `adpcm_ima_wav` reads the block's step index as a 16-bit LE word (the step byte plus the pad
  byte) and errors above 88; it stops at that block and keeps the complete blocks decoded before
  it. A two-block mono file (`block_align` 4, second block step bytes `0x70 0x2f` = 12144) used to
  make gk reject the whole file as unreadable; gk now keeps the first block's single sample like
  ffmpeg (exit 0 there, refused here only when no block decodes), and a nonzero pad byte with an
  otherwise valid step (5 with pad 1 = 261) now stops decoding like ffmpeg instead of being
  ignored. `ima_adpcm_to_i16` in `crates/gk-audio/src/lib.rs`; test
  `ima_invalid_step_index_keeps_earlier_blocks_like_ffmpeg`; docs/rust-port.md records it and the
  remaining malformed-input differences.

- **`stretch` moves the same grains, never adds or removes them:** `docs/language.md` and
  `README.md` now say the placement sets the grain count and `stretch` only changes their spacing
  and the output length (`seed 7 | euclid 2 8` gives 48 grains; adding `stretch 0.5` still gives
  48; the output grows to fit the last grain, not exactly twice: 275514 -> 539783 frames on the
  click fixture because each grain keeps its length).

- **An escaped trailing quote no longer looks like a closing quote:** `pat "x..x\"` and
  `mix "grid 1\"` end in an escaped quote, so the string is unclosed; they now say `has no closing
  quote` instead of blaming the backslash or reporting a bogus inner-grid error. `mix "grid 1\\"`
  stays closed (inner `grid 1\`). The same check now catches an unescaped quote that closes the
  string early: `pat "x..x"x"` and `mix "grid 1"x"` report `has no closing quote` instead of a stray
  quote-slot error or an inner `grid 1"x` error. `quoted_closed` in `crates/gk-lang/src/lib.rs`;
  tests in `quoted_pat_slot_string_is_the_same_pattern_and_a_bad_one_gives_a_note` and
  `mix_uses_the_enclosing_seed_and_refuses_nesting_and_bad_quotes`; docs/language.md says so.

- **`gk lib --band 200 3000 foo` names the extra word as the band's:** with SOURCE and OUT already
  given, a stray word after a valid `--band` pair exits 2 with `--band takes two frequencies in Hz
  with low < high, got extra word 'foo' (e.g. --band 200 3000)` (the script's `band` note) instead
  of the generic `unexpected extra word after OUT`. Tests `crates/gk-cli/tests/lib_limits.rs`;
  docs/language.md `gk lib` says so.

- **`gk lib --slice /N` and `*N` require a positive whole number like the script, and `--band` names a missing pair:** `--slice /1e2`, `/1.5`, `*1.5` and `*1e2` used to be accepted as float divisors/multipliers while the script drops them; they now exit 2 with the script's reason (`--slice /N needs N as a positive whole number, not '1e2' (try --slice /4)`), `/0`/`*0`/negatives say `needs N above 0`, `/1e309` says `needs N as a positive finite whole number`, and an overflowing all-digit `/N` says `is shorter than 1 ms` while `*N` clamps like a huge length. `--slice /1000000` exits 2 with `--slice /N is shorter than 1 ms, you wrote /1000000 (try --slice /4); use a larger slice` instead of `rounds to 0 ms`, and `--band 100`/`--band` say `--band takes two frequencies in Hz with low < high (e.g. --band 200 3000)` like the script's `band` note. Helper `parse_relative_slice` in `crates/gk-cli/src/lib_cmd.rs`; tests `relative_slice_forms_require_a_positive_whole_number_like_the_script`, `a_non_finite_slice_form_names_finiteness_and_huge_forms_keep_the_written_text`, `a_tiny_or_non_whole_relative_slice_is_refused_before_rendering` and `a_malformed_band_flag_names_the_bad_word_like_the_script` (`crates/gk-cli/tests/lib_limits.rs`); `docs/language.md` says so.
- **`--pick` names a fractional, non-finite or empty word instead of calling it "not a number":**
  `--pick 1.5` and `--pick 1e2` said `--pick takes a number, not "1.5"` though they are numbers;
  they now say `--pick must be a whole number >= 1, got "1.5"`, `--pick NaN`/`1e400` say
  `must be a finite whole number >= 1`, `--pick -1.5` (below 1) says `must be >= 1, not "-1.5"`,
  and `--pick=`/`--pick ""` say `--pick needs a number >= 1 (e.g. --pick 2)`. The pinned
  `--pick abc` and all-digit-overflow notes are unchanged, as is the global double-quote style
  (`--clusters`/`--policy` keep the script's single-quote `got '...'` style). Shared `parse_pick`
  in `crates/gk-cli/src/lib.rs`; cases added to
  `pick_rejects_non_positive_values_and_names_the_number_error`
  (`crates/gk-cli/tests/lang_flag_position.rs`) and
  `lib_pick_rejects_fractional_non_finite_and_empty_words_with_the_reason`
  (`crates/gk-cli/tests/lib_limits.rs`); `docs/language.md` says so.
- **`gk lib --clusters` names whole-but-non-decimal words instead of "too large":** `--clusters 1e2`
  and `--clusters 100.0` said `--clusters is too large, not '1e2'` though 100 is in range; they now
  say `--clusters must be a whole number >= 1, got '1e2'`, while values above i64 (`1e30`) and
  all-digit overflows keep `--clusters is too large`; `NaN`/`1e400` keep the finite-whole note.
  Cases added to `malformed_lib_operator_flags_name_the_reason_like_the_script`
  (`crates/gk-cli/tests/lib_limits.rs`); `docs/language.md` says so.
- **`gk lib --clusters` and `--policy` name the bad word like the script:** `--clusters 1.5`
  said `--clusters takes an integer >= 1, not "1.5"` and `--clusters 1e400`/`NaN` fell into the
  same generic note; they now say `--clusters must be a whole number >= 1, got '1.5'` and
  `--clusters must be a finite whole number >= 1, got '1e400'` (`--clusters is too large` for a
  finite all-digit overflow, `must be >= 1` for negatives and fractions below 1). `--policy SIM`
  now says `--policy takes sim or con (or similarity/contrast), got 'SIM'`, and an empty
  `--policy=` says `--policy needs sim|con (or similarity|contrast)`. Test cases in
  `malformed_lib_operator_flags_name_the_reason_like_the_script`
  (`crates/gk-cli/tests/lib_limits.rs`); `docs/language.md` says so.
- **ADPCM WAV header rules match ffmpeg 6.1.1:** MS ADPCM and IMA ADPCM WAVs whose format chunk
  is odd-sized (ffmpeg reads fields past the body into the RIFF pad byte) or 14..22 bytes (no
  samples-per-block extension), whose wBitsPerSample is 8/defaulted, whose samples-per-block
  field disagrees with the block align, or whose block align is 0 used to be refused or decoded
  to a different length; gk now accepts the same headers and treats a zero block align as one
  block. WAVE_FORMAT_EXTENSIBLE IMA picks the layout from effective bits (valid bits when
  non-zero, as ffmpeg does), so 8 container bits with 4 valid bits decodes and 4 container
  bits with 8/16 valid bits is refused. gk's IMA path handles the 4-bit layout (and 0);
  ffmpeg's 2/3/5-bit IMA layouts and 8-bit ADPCM_ZORK remain unsupported
  (`adpcm_header_fields_follow_ffmpeg_rules`, `crates/gk-audio`).
- **WebM DiscardPadding follows ffmpeg 6.1.1's block rules:** a positive padding larger than
  the last Opus block's decoded samples is ignored (gk used to trim it), a negative padding
  trims from the block's start clamped to the block (gk used to ignore it), and the
  nanosecond value is rounded to the nearest sample at the decoded rate like ffmpeg's
  `av_rescale_q` (gk truncated before). The block duration
  is read from the Opus TOC (`ebml_last_discard_padding` / `opus_packet_samples`, `crates/gk-audio`;
  test `webm_discard_padding_follows_ffmpeg_block_rules`, checked against ffmpeg 6.1.1 on patched
  F1.webm and a 60 ms-frame WebM).

- **Raw FLAC frames without the `fLaC` magic or STREAMINFO decode like ffmpeg 6.1.1:**
  a `.flac` whose magic bytes are wrong (`fLaX`) or whose metadata header was dropped used to be
  refused; `decode_flac_raw_frames` now finds the first valid FLAC frame header and wraps the
  bytes from there in a synthetic STREAMINFO built from that header's rate, channels and sample
  size, after trimming trailing tags and stopping at the last complete frame
  (`flac_frames_last_end`) so trailing junk or a cut trailing frame keeps the final complete
  frame like ffmpeg (`flac_raw_frames_without_a_magic_decode_like_ffmpeg`,
  `flac_raw_frames_ignore_trailing_junk_and_truncation_like_ffmpeg`, `crates/gk-audio`). Checked
  against ffmpeg 6.1.1 on patched F1.flac (`fLaX..` and `F1.flac[45..]`, trailing junk/ID3v1,
  and a raw cut after complete frames); the decoded audio is identical to the full decode. A FLAC
  cut inside its first frame has no complete frame: when at least 10 bytes after the metadata (or
  at a raw frame start) parse as a frame header (e.g. 300 bytes) it fails as unreadable
  (`not a readable .flac file`) like ffmpeg 6.1.1 (exit 69, invalid residual) instead of returning
  a valid empty stream; a frame-less FLAC, a metadata-only file (whatever STREAMINFO declares),
  metadata plus junk or tags, or metadata plus fewer than 10 bytes of a first frame decodes as
  empty like ffmpeg (a raw frame cut to fewer than 10 bytes fails in both, as ffmpeg cannot
  detect the format)
  (`flac_raw_frames_ignore_trailing_junk_and_truncation_like_ffmpeg`, `crates/gk-audio`).

- **Truncated WebM and MP3 downloads decode the complete blocks/frames like ffmpeg 6.1.1:**
  a cut or zero-padded `.webm` used to fail symphonia's EBML segment probe; `webm_normalize_segment`
  now ignores bytes after the Segment, drops a SeekHead index, and trims a cut trailing Cluster to
  its complete children so the blocks that are present decode (`webm_truncated_segment_decodes_complete_blocks_like_ffmpeg`,
  `decode_webm_data` in `crates/gk-audio`). A cut `.mp3` lost its trailing partial MPEG frame, which
  ffmpeg decodes as a full frame; `mp3_pad_truncated_frame` zero-pads the cut frame so the frame
  count matches ffmpeg (`mp3_truncated_frame_pads_like_ffmpeg`). Complete frames match the full
  decode; the padded frame is the zero-padded partial frame. A short cut after a Xing/Info tag
  frame (F1.mp3 cut to 500-882 bytes) is now refused like ffmpeg's probe instead of returning
  empty audio: `mp3_header_readable_like_ffmpeg` mirrors ffmpeg's header check, while 883 bytes
  (the third frame header) still decodes. Checked against ffmpeg 6.1.1 on
  patched F1.mp3/F1.webm cut at 4096..52690 bytes and trailing zero/junk variants.

- **Malformed WebM shapes match ffmpeg 6.1.1:** an unknown-size EBML Segment (streaming/live) runs
  to EOF and is rewritten with a known size; a Cluster with no Timestamp gets an explicit 0
  Timestamp (symphonia previously emitted no audio), and when that 3-byte Timestamp outgrows a
  narrow Cluster size VINT the size widens to whatever VINT length fits (up to 8 bytes; a 1-byte
  VINT holds at most 126; all-ones is the unknown-size marker). An EBML header whose own size is
  the unknown-size VINT runs to the level-0 Segment and is rewritten with a known size like
  ffmpeg, again widening the header size field to any VINT length up to 8 bytes (a header child
  over 16382 bytes needs a 3-byte size; 20 KB Void before Segment checked). An EBML header size
  that ends on a clean child boundary (0 or 16 before the DocType, 23 or 27 after it) is widened
  to reach the Segment, decoding like ffmpeg; a header with no DocType at all (clean known
  size or unknown size) is widened and given a `webm` DocType, again decoding like ffmpeg;
  with a DocType present, sizes that cut a child or cover the Segment (20, 24, 28, 30, 32,
  95, 127) stay refused; with no DocType the clean boundaries 0, 4, 8, 12, 16, 20 and 24 are
  accepted (0..29 ladder) and the rest refused. A DocType element whose value is not `webm` or
  `matroska` (empty, `WebM`, `matroskaX`, a long string, the last of several) is logged as
  unknown by ffmpeg and decoded anyway while symphonia refuses it; gk rewrites that element to
  `webm` (the header size is recomputed when the payload length changes) and decodes the same
  blocks. Numeric EBML header fields follow ffmpeg's limits: gk refuses read version > 1,
  max ID length > 4, max size length > 8 and DocTypeReadVersion > 3 (ffmpeg's PATCHWELCOME
  bounds) and rewrites the lower/ordering shapes symphonia rejects but ffmpeg accepts
  (EBMLVersion 0, read version 0, MaxIdLength < 4, MaxSizeLength 0, DocTypeReadVersion 0,
  DocTypeVersion 0/1 or below DocTypeReadVersion, missing DocTypeVersion), taking the last
  occurrence like both demuxers and recomputing the header size. A
  junk prefix before
  the EBML header is now refused like ffmpeg (a leading ID3v2 tag is still skipped). Tests
  `webm_unknown_size_segment_decodes_like_ffmpeg`,
  `webm_unknown_size_ebml_header_decodes_like_ffmpeg`,
  `webm_unknown_size_ebml_header_grows_size_past_two_bytes`,
  `webm_early_ebml_header_size_decodes_like_ffmpeg`,
  `webm_missing_ebml_doctype_decodes_like_ffmpeg`,
  `webm_unknown_ebml_doctype_is_ignored_like_ffmpeg`,
  `webm_ebml_header_fields_match_ffmpeg`,
  `webm_cluster_without_timestamp_defaults_to_zero_like_ffmpeg`,
  `webm_missing_timestamp_grows_narrow_cluster_size_vint`,
  `webm_refuses_junk_before_ebml_header_like_ffmpeg` (`crates/gk-audio`). Remaining probe
  difference: a block naming an absent track is refused while ffmpeg logs it and writes an
  empty stream.

- **A truncated M4A with a cut final `moov` decodes the metadata present:** a cut `.m4a` whose
  trailing `moov` box was incomplete failed symphonia's metadata probe, though ffmpeg 6.1.1 decodes
  the complete boxes it has. `mp4_trim_truncated_moov` trims the cut final `moov` to its last
  complete child box, and trims an incomplete container child (`trak`, `mdia`, `minf`, `stbl`,
  `edts`, `dinf`) to its last complete child too, so a cut inside `trak`'s trailing box (e.g. 2
  bytes before its end in an end-`moov` file) keeps the track instead of failing with `no
  decodable track`. Checked on patched F1.m4a and alac.m4a variants
  (`m4a_truncated_moov_tail_decodes_complete_metadata_like_ffmpeg`,
  `m4a_cut_inside_trak_trailing_box_keeps_track_like_ffmpeg`, `crates/gk-audio`).

- **Truncated ADTS AAC (`.aac`) decodes its complete frames:** a cut ADTS stream lost the
  complete frames before the partial tail; `decode_aac_data` walks the ADTS frames and, when
  symphonia hits EOF, retries the prefix ending at the last complete frame so the frame count
  matches ffmpeg 6.1.1 (`aac_truncated_adts_decodes_complete_frames_like_ffmpeg`,
  `crates/gk-audio`).

- **Truncated FLAC and Ogg downloads decode the complete frames/pages:**
  `decode_flac_data` walks frames contiguously from the metadata end using frame CRC-16 and
  marks STREAMINFO `total_samples` unknown on the complete-frame prefix (symphonia otherwise
  refuses EOF before the declared count); `decode_ogg_data` trims an incomplete trailing page
  (or one missing its EOS flag) to the last complete page and sets EOS with a fixed Ogg CRC.
  Leading ID3v2 is accepted while a junk prefix before the first page is refused, keeping
  ffmpeg's rule that header pages alone are an error. Checked against ffmpeg 6.1.1 on patched
  F1.flac/F1.ogg/opus_trim.ogg cuts; tests
  `flac_cut_inside_a_frame_decodes_complete_frames_like_ffmpeg` and
  `ogg_truncated_page_decodes_complete_pages_and_rejects_junk_prefix_like_ffmpeg`
  (`crates/gk-audio`). Residual malformed difference recorded in `docs/rust-port.md` (probe13):
  a corrupt byte inside a frame can make ffmpeg and symphonia drop different frames by
  CRC/resync.

- **AIFF/AIFC chunk walks, fixed-width tags and rate math match ffmpeg:**
  `decode_aiff` follows ffmpeg 6.1.1's `aiff_read_header`: the FORM size bounds the chunk walk
  (at least 4), reads past EOF are zero-filled, an SSND under 8 bytes is invalid, and a valid
  COMM with no usable SSND data decodes zero frames. The 80-bit rate uses ffmpeg's 64-bit
  wrapping round-half-up then positive 32-bit truncation (1.5 and rates at or above 2^31 are
  refused; 2^32+2^17 wraps to 2^17);
  AIFC tags are ASCII case-insensitive and fixed-width (`sowt` 16-bit LE, `in24`/`in32`
  24/32-bit BE, `raw ` 8-bit unsigned, `ulaw`/`alaw` G.711 regardless of COMM width); an AIFC
  COMM under 22 bytes or a non-AIFF-C FVER version falls back to bits-based BE PCM. The walk
  also matches ffmpeg's per-chunk cursor rules (`FVER` reads only its 4-byte version, a zero tag
  after SSND/COMM stops at the first sound chunk, `wave` over 1 GiB and a CHAN under 12 bytes
  are refused); an odd-size COMM (17..=25 bytes) misaligns the walk one byte past the next
  chunk like ffmpeg 6.1.1, so an SSND after it yields 0 frames (an SSND before it still
  decodes). Tests `aiff_rate_uses_ffmpeg_integer_rounding_and_32_bit_truncation`,
  `aiff_fixed_width_tags_and_zero_bits_match_ffmpeg`,
  `aiff_form_size_missing_data_and_short_frames_match_ffmpeg`,
  `aiff_odd_comm_skips_one_byte_too_many_like_ffmpeg` and
  `aiff_fver_wave_chan_and_zero_tag_follow_ffmpeg_walk` (`crates/gk-audio`).

- **AIFF-C `ima4` (QuickTime IMA4 ADPCM) sources decode like ffmpeg 6.1.1:** 34-byte
  per-channel packets of 64 frames, with ffmpeg's persistent per-channel predictor/step state
  across packets (the header only resets state when the step index differs or the predictor
  moves by more than 0x7f), an invalid step index above 88 dropping that packet while later
  packets decode, and a trailing partial packet ignored. `aiff_ima4_to_f32` in
  `crates/gk-audio/src/lib.rs`; test `aiff_ima4_decodes_like_ffmpeg`; docs/rust-port.md,
  README and docs/language.md say so.

- **G.711 WAV/W64 layouts and RF64/Wave64 chunk-walk edges match ffmpeg 6.1.1:**
  format tags 6/7 now decode one byte per sample regardless of the declared
  `wBitsPerSample`/`wBlockAlign` (ffmpeg picks the codec from the tag alone); tests
  `g711_wavs_ignore_declared_bits_and_block_align_like_ffmpeg` and
  `w64_g711_ignores_declared_bits_and_block_align_like_ffmpeg`. Wave64 uses its last duplicate
  `fmt ` chunk and does not map a 24-bit block-aligned layout to Audition float
  (`w64_duplicate_fmt_keeps_the_last_chunk_like_ffmpeg`,
  `w64_24bit_with_block_align_4_is_pcm_not_audition_float_like_ffmpeg`). RF64/BW64 take every
  `data` size from `ds64` regardless of the chunk's 32-bit size (`rf64_uses_ds64_data_size_regardless_of_chunk_raw_size`);
  Wave64 follows ffmpeg's exact chunk advances, including misaligned 15/17-byte `fmt ` bodies
  and resuming at a later `data` GUID after a small chunk (`w64_small_chunk_after_data_resumes_at_later_data_like_ffmpeg`,
  `w64_odd_fmt_body_misaligns_the_walk_like_ffmpeg`; `crates/gk-audio`).

- **Duplicate/missing WAV chunks and W64 header sizes decode like ffmpeg 6.1.1:** a WAV with two `fmt ` chunks
  used the last one, two `data` chunks used the first, and a zero-size `data` chunk produced no audio; ffmpeg
  parses the first `fmt `, uses the last nonzero `data`, and treats a zero-size `data` as the rest of the file
  from its body while stopping the chunk scan (a later zero-size `data` therefore yields an empty stream). A
  14-byte WAVEFORMAT `fmt ` (missing bits) was refused, though ffmpeg defaults it to 8-bit unsigned PCM, and a
  `data` chunk before `fmt ` is now accepted. RF64/BW64 `data` chunks now take their size from `ds64`
  regardless of the chunk's 32-bit size (and BW64 is accepted); Wave64 now refuses a top-level riff size below
  72 bytes as ffmpeg does (larger values, even past EOF, are ignored), rejects fmt chunks with 15/17-byte bodies
  (ffmpeg's 16-byte read misaligns its walk), and after a `data` chunk ends resumes at a later `data` GUID past a
  size <=24 chunk as ffmpeg's `find_guid`/probe retry does. Checked against ffmpeg 6.1.1 sample-for-sample; tests
  `duplicate_fmt_and_data_chunks_follow_ffmpeg`,
  `zero_size_data_takes_the_rest_of_the_file_and_stops_scanning`,
  `fmt14_defaults_to_8_bit_like_ffmpeg`,
  `w64_rejects_a_top_level_size_below_72_like_ffmpeg`,
  `rf64_uses_ds64_data_size_regardless_of_chunk_raw_size`,
  `w64_small_chunk_after_data_resumes_at_later_data_like_ffmpeg` and
  `w64_odd_fmt_body_misaligns_the_walk_like_ffmpeg` (`crates/gk-audio`).

- **WAV PCM widths, extensible valid bits and Audition "24.0 float" decode like ffmpeg:** a WAV with
  PCM bits that are not a multiple of 8 (12-bit, 20-bit) or 64-bit PCM was refused, though ffmpeg 6.1.1 reads
  them as whole-byte containers (12-bit as signed 16-bit, 20-bit as signed 24-bit, 64-bit by 2^63). A
  WAVE_FORMAT_EXTENSIBLE `fmt ` selected bits from `wBitsPerSample` instead of `wValidBitsPerSample` (ffmpeg
  6.1.1 reads 16 valid bits in a 32-bit container as 2-byte samples, 20 valid bits as 3-byte samples), and
  24-bit PCM with a 4-byte frame (plain or 24 valid in 32, ffmpeg's `pcm_f24le` / Adobe Audition "24.0 float")
  decoded as low-byte integers instead of 32-bit floats scaled by 2^23. `rebuild_wav` now follows ffmpeg's
  codec selection and `wav_reader_needs_rebuild` keeps hound's fast path off those layouts. Checked against
  ffmpeg 6.1.1 sample-for-sample on mono fixtures; tests
  `non_byte_and_64_bit_pcm_wavs_decode_like_ffmpeg`,
  `audition_24_0_float_wavs_decode_like_ffmpeg_pcm_f24le` and
  `extensible_valid_bits_select_the_codec_like_ffmpeg` (`crates/gk-audio`).

- **M4A/MP4 files with several audio tracks decode the track ffmpeg 6.1.1 selects:** gk always
  decoded the first audio track, while ffmpeg's CLI auto-selects the audio track with the
  highest score `channels + 100000000*(has packets) + 5000000*(tkhd enabled /
  AV_DISPOSITION_DEFAULT)` (ties go to the first track in the file; sample rate is not a
  tie-break, and a tkhd-enabled mono track can beat a disabled stereo track). A silent mono
  first track followed by a stereo track used to yield the mono silence; gk now picks that
  track's `tkhd` track_ID (`mp4_default_audio_track_id`) and applies only its `elst` edits.
  Checked against ffmpeg 6.1.1 on two-track M4A files (mono+stereo either order, 2+6 channels
  either order, equal channels with 44.1 vs 48 kHz, and disposition combinations; porter
  2026-12-22; tests `default_audio_track_is_the_one_with_the_most_channels_like_ffmpeg`,
  `m4a_decodes_the_highest_channel_audio_track_and_its_edit_list`, `crates/gk-audio`).
  Multi-track WebM/Matroska and multiplexed Ogg files now select their default audio track by
  the same ffmpeg score (channels, packets, `FlagDefault` for Matroska; channels for Ogg), so a
  two-track Opus WebM or multiplexed Vorbis/Opus Ogg decodes the stream ffmpeg 6.1.1 picks instead
  of always the first audio track (tests
  `webm_default_audio_track_follows_flag_default_and_channels`,
  `multiplexed_ogg_selects_most_channel_audio_stream_like_ffmpeg`, `crates/gk-audio`).
  Stacked ID3v2 tags before MP3 start and tags before/between/after chained Ogg links decode like
  ffmpeg. Junk or an ID3v2 tag between MP3 frames is skipped cleanly by gk with every frame kept;
  ffmpeg 6.1.1's resync drops a frame there, an accepted divergence recorded in
  `docs/rust-port.md`.

- **M4A edit lists with an inconsistent entry count or duplicate `edts`/`elst` boxes decode like ffmpeg:**
  `mp4_edits` trusted the `elst` entry count, so a box whose count was 0 or smaller than its entries applied
  too few edits, and a count larger than the box made symphonia fail the probe; ffmpeg 6.1.1 ignores the count
  and reads the complete entries that fit in the box body. Duplicate `edts`/`elst` boxes now use the last pair
  as ffmpeg does instead of the first, and the count field is normalized before symphonia decodes. Checked
  against ffmpeg 6.1.1 on patched F1.m4a (declared counts 0/1/5, no entries, trailing partial entry,
  duplicate boxes); test `patched_edit_lists_with_odd_counts_and_duplicate_boxes_decode_like_ffmpeg`
  (`crates/gk-audio`).

- **AIFF files with a stale frame count or non-byte sample width decode:** `decode_aiff` truncated
  the audio to the `COMM` chunk's frame count when that field was smaller than the `SSND` data
  (a 4000-frame 12-bit file with a 3997-frame COMM decoded 3997 frames; ffmpeg 6.1.1 and
  libsndfile 1.0.37 decode all 4000), and refused widths that are not a multiple of 8 bits
  although AIFF stores such samples MSB-justified in `ceil(bits/8)` bytes (a 12-bit sample decodes
  like the signed 16-bit value in its two bytes). The frame count now comes from the `SSND` length
  and integer widths 1..=32 bits decode; tests
  `aiff_frame_count_comes_from_ssnd_not_a_smaller_comm_field` and
  `aiff_non_byte_width_samples_decode_msb_justified` (`crates/gk-audio`).

- **M4A edit lists with empty edits decode like ffmpeg:** a leading empty edit was already skipped, but an
  empty edit (`media_time -1`) after a non-empty one was dropped while ffmpeg 6.1.1's `mov_build_index`
  treats it as a later edit at media time -1 and appends packets from the start of the track up to its
  duration; an edit list made only of leading empty edits presents no packets (ffmpeg outputs 0 frames), and
  an edit list that keeps no packets now yields empty audio with the stream's rate/channels instead of
  `no decoded audio`. Other negative media times stay signed as ffmpeg reads them. Checked against ffmpeg
  6.1.1 on 24 patched M4A variants; test
  `an_empty_edit_after_a_non_empty_edit_appends_from_the_start_like_ffmpeg` (`crates/gk-audio`).

- **An odd source sample rate becomes the nearest MP3 rate:** a WAV at a rate the MP3 format lacks
  (it has 8, 11.025, 12, 16, 22.05, 24, 32, 44.1 and 48 kHz) got the next rate above instead of
  the nearer one, so a 12.345 kHz source rendered a 16 kHz MP3 (`0.77 s` for a one-second source)
  and a 37.8 kHz source rendered at 44.1 kHz where ffmpeg (the Python tool) gives 12 kHz and 32 kHz.
  `mp3_output_rate` in `gk-audio` now picks the nearest rate (ties go up), matching ffmpeg
  `libmp3lame`; test `mp3_output_rate_matches_ffmpeg_and_encodes_at_the_nearest_rate`. README and
  `docs/rust-port.md` state the rule.

- **A silent failing capture backend reports its exit status:** when `--record` used a backend
  (`pw-record`, `parecord`, `ffmpeg`, `arecord`) that exited non-zero without printing anything and
  wrote no audio, gk said only `wrote no audio to … (and said nothing)`. `Take::stop` in
  `gk-capture` now records the child's exit status and reports `(exited with status N, and said
  nothing)`; a backend that prints stderr or is stopped by gk's SIGINT keeps the old wording. Test
  `record_take_reports_a_silent_nonzero_exit_status` (`crates/gk-capture`).

- **WAV and Wave64 files with a leading ID3v2 tag decode:** a tagger that prepended an ID3v2 tag
  to a `.wav` or `.w64` made gk stop with `cannot read source …: not a readable WAV/Wave64…`
  although ffmpeg (and so the Python tool) skips the tag. `read_wav`, `read_audio_bytes` and
  `decode_w64` now strip the tag before decoding. Tests
  `id3_prefixed_wav_decodes_from_bytes_and_disk_like_untagged` and
  `id3_prefixed_w64_decodes_from_bytes_and_disk_like_untagged` (`crates/gk-audio`); checked that
  end-to-end renders of tagged and untagged files give identical WAV/MP3 bytes.

- **YouTube Shorts, embed and live URLs download like watch links:** `gk <youtube url>` accepted
  `watch?v=…` and `youtu.be/…` only, so a `youtube.com/shorts/…`, `/embed/…` or `/live/…` link stopped
  with `not a YouTube video URL`, and a trailing slash on a `youtu.be` link produced an id ending in `/`
  and failed at the watch page. `video_id_of` in `gk-youtube` and `gk-query` now reads those path shapes,
  takes the first path segment of a `youtu.be`/`www.youtu.be` link, and matches only YouTube hosts
  (`youtube.com`/`youtube-nocookie.com` and subdomains) so `notyoutube.com/watch?v=…` is refused.
  Unit tests `video_id_reads_shorts_embed_live_and_trailing_slash` (`crates/gk-youtube`) and the new
  cases in `video_id_and_normalize_match_python` (`crates/gk-query`); the Python golden cases are unchanged.

- **The sparser/denser grain counts name their fixture** (docs only, novice DOCS #2885):
  `docs/language.md` quoted 71 -> 48, 24 -> 6 and 24 -> 12 without saying they are counts on
  the committed 120 BPM click fixture, so a reader comparing them on a longer source thought
  the program was wrong. The section now states the fixture (`tests/reference/seam2_click_120bpm_22050.wav`),
  gives the ratio as the general rule, and says counts depend on source length; verified on the
  fixture with the release gk (`grid 1` 24, `grid 4` 6, `euclid 3 8` 71, `euclid 2 8` 48,
  `pat x... cyc 2` 12, `grid 2 | pat x...` 24).

- **FLAC with appended tags or junk, and WebM with a leading ID3v2 tag, decode:**
  a FLAC file ending in ID3v1, APEv2 or an ID3v2.4 footer (or arbitrary trailing bytes) used to stop
  with `cannot read source …: unexpected end of file`; trailing tags are stripped and trailing junk
  is cut at the last frame found by its CRCs. A WebM/Opus file with a leading ID3v2 tag lost its
  OpusHead pre-skip and DiscardPadding trim (wrong frame count and beat grid); the EBML walkers now
  skip the tag as symphonia's probe does (and ffmpeg 6.1.1 does too). Tests
  `flac_ignores_trailing_tags_and_junk_like_ffmpeg`, `webm_ignores_a_leading_id3v2_tag` and
  `id3_prefixed_aiff_decodes_like_ffmpeg`
  (`crates/gk-audio`); an AIFF/AIFC file with a leading ID3v2 tag also decodes now.

- **AIFF and AIFC sources decode:** `.aiff`, `.aif` and `.aifc` files now render like WAV; they were
  refused before ("source extension 'aiff' is not supported"). `gk-audio` reads the `COMM`/`SSND`
  chunks directly (no C library): big-endian PCM (`NONE`/`twos`/`in24`/`in32`), `sowt` little-endian
  PCM, 8-bit unsigned `raw `, `fl32`/`fl64` floats, and 8-bit μ-law/A-law. Test
  `an_aiff_source_renders_the_same_bytes_as_the_same_wav_pcm` (`crates/gk-cli/tests/source_formats.rs`)
  renders the same 16-bit tone from AIFF and WAV and requires identical output bytes; unit tests cover
  the decoder in `crates/gk-audio/src/lib.rs` (`aiff_tests`). Checked against ffmpeg-generated
  big-endian AIFF, `sowt` AIFC and `fl`/μ-law variants (git-ignored probe); AIFC `raw `
  (unsigned 8-bit PCM) matches ffmpeg's `pcm_u8` decode of the same samples
  (`aifc_raw_is_unsigned_eight_bit_pcm`).

- **Chained Ogg links with ID3v2 tags decode fully:** a chained Ogg file whose links each carry a
  leading ID3v2 tag used to render only the first link; `ogg_chain_links` now skips a tag before
  any link and starts that link's range at the tag, so every link decodes and trims as untagged
  chained links do (checked against ffmpeg on chained Vorbis and Opus). Test
  `id3_prefixed_ogg_opus_still_trims_preskip_and_granule` (`crates/gk-audio`).

- **Wave64 (`.w64`) sources decode:** `rebuild_w64` converts the GUID chunk list (u64 sizes that
  include the 24-byte header, 8-byte alignment) to RIFF/WAVE and reuses the WAV layout support, so
  every WAV PCM/float/G.711/ADPCM layout works for `.w64` too. Test
  `a_w64_source_renders_the_same_bytes_as_the_same_wav_pcm`
  (`crates/gk-cli/tests/source_formats.rs`) and `w64_tests` (`crates/gk-audio`).

- **Chained Ogg files play every link:** an `.ogg`/`.oga`/`.opus` file that concatenates two or more
  complete Ogg streams (chained links, usually with different serial numbers) used to decode only the
  first link (symphonia replaces its track list at each link), so a 2 s chained file sounded like 1 s.
  `gk-audio` now splits the file at the BOS page that follows data (`ogg_chain_links`), decodes and
  trims each link separately (each Opus link gets its own pre-skip and granule trim), and joins them in
  order as ffmpeg/pydub do. Test `chained_ogg_links_decode_and_trim_per_link` (`crates/gk-audio`):
  two concatenated `F1.ogg` and two `opus_trim.ogg` decode to twice the single-link samples.
  Chained Opus matches ffmpeg's frame count (two 1 s links: 96000 frames, and two distinct-serial
  copies of `opus_trim.ogg`: 48000 frames) and equals twice the single-link samples; ffmpeg 6.1.1
  carries Opus decoder state across chained links, so its second link's samples differ from its
  single-link decode. Chained Vorbis matches twice the single-link samples; ffmpeg 6.1.1
  decodes chained Vorbis with boundary artifacts (a 1 s single-page libvorbis link loses its last
  128 samples; two concatenated `F1.ogg` links yield 256 extra samples at the boundary), so its
  frame count differs from gk's clean per-link join. A chained file whose links differ in sample
  rate or channel count is refused with `chained Ogg streams differ in format`: ffmpeg's CLI keeps
  only the first link when the codec format differs (concatenated `F1.ogg` + `opus_trim.ogg`:
  logs `failed to create or replace stream`, 70560 frames), and for Vorbis links with different
  rates or channel counts it resamples/downmixes later links to the first stream's format
  (44100 Hz mono + 22050 Hz stereo decodes to 89284 mono frames at 44100 Hz); resampling was
  dropped (owner 2026-12-07). Test `chained_ogg_links_with_different_formats_are_refused` (`crates/gk-audio`).

- **Opus trimming no longer misfires on metadata or a leading ID3v2 tag:** gk-audio looked for the
  bytes `OpusHead` anywhere in the file and started its Ogg page walk at byte 0. A Vorbis file whose
  comment contained `OpusHead` (e.g. `-metadata title=OpusHead`) was trimmed as Opus, and a WebM with
  that metadata before Tracks read a garbage pre-skip from the title: a 1.5 s 44.1 kHz Vorbis
  `.ogg` decoded 37616 frames instead of 66150, WebM Vorbis 47539 instead of 67136, WebM Opus 52715
  instead of 72000. An Ogg Opus file with a leading ID3v2 tag skipped the granule trim entirely
  (`opus_trim.ogg` behind a tag: 24960 frames instead of 24000). The Ogg helpers now skip a leading
  ID3v2 tag and take the `OpusHead` only from a first page that starts with it; WebM reads the
  pre-skip from the first audio track's `CodecPrivate` in the EBML Tracks element (only when its
  `CodecID` is `A_OPUS`), and DiscardPadding is converted at the decoded sample rate (rounded
  to the nearest sample). All four
  files now match ffmpeg's frame counts. Tests `id3_prefixed_ogg_opus_still_trims_preskip_and_granule`,
  `a_vorbis_comment_containing_opus_head_is_not_trimmed` and
  `webm_opus_preskip_comes_from_the_audio_tracks_codec_private` in `crates/gk-audio`.

- **M4A edit lists with more than one non-empty edit concatenate their segments like ffmpeg:** an `.m4a` whose `elst` has two or more non-empty entries (e.g. a clipped or reordered excerpt) used to decode only the first edit; ffmpeg concatenates every segment. The decoder now applies all non-empty entries in order: the first keeps packets starting below its end and trims `media_time` samples from the front, later entries keep whole packets starting at or after their `media_time` and below their end. Checked against ffmpeg 6.1.1 on patched F1.m4a (timescale 1000/22050, AAC 1024-sample packets): edits `[(1000 ms, mt 500), (1000 ms, mt 30000)]` give 44556 frames, `[(1000, 1024), (1000, 30500)]` 45056, `[(1000, 1024), (1000, 30000)]` 44032 (sample-for-sample equal to the two source ranges), and a single `(1000, 30000)` gives 22224; single-edit files (F1.m4a, alac.m4a) are unchanged. Test `multiple_non_empty_edits_concatenate_their_packet_ranges_like_ffmpeg` in `crates/gk-audio/src/lib.rs`; docs/rust-port.md seam 1 says so.

- **M4A edit-list durations trim the tail at packet granularity, like ffmpeg:** an `.m4a` whose `elst` entry has a shorter `segment_duration` than the media (a trimmed clip) used to decode the whole media track, only trimming the start `media_time`, so it was longer than ffmpeg/pydub. The decoder now stops before the first packet whose start reaches `media_time + duration` (movie timescale rescaled to the media timescale), then trims `media_time` samples from the front, exactly as ffmpeg's MP4 demuxer does. Checked against ffmpeg on patched F1.m4a (timescale 1000/22050, AAC 1024-sample packets): durations 1500/2000/1000/0 ms and media_time 1000/512 decode to 33792/45056/22528/0 and 70680/71168 frames, identical to ffmpeg; F1.m4a and alac.m4a are unchanged. Test `an_edit_list_duration_trims_the_tail_at_packet_granularity` (`crates/gk-audio`).

- **M4A edit lists with a leading empty edit, or a video track before the audio track, trim the same priming as ffmpeg:** an `.m4a` whose `elst` starts with an empty edit (`media_time -1`, common in files with a start offset) or whose first `trak` is a video track (a valid MP4 named `.m4a`) was decoded 1024 samples (23 ms) longer than ffmpeg/pydub, because `mp4_edit_media_time` read only the first edit entry of the first track with an edit list. It now selects the audio (`soun`) track and skips leading empty edits, taking the first non-empty edit's `media_time` in version 0 and version 1 lists; normal single-edit files (F1.m4a, alac.m4a) decode identically. Crafted files checked against ffmpeg: F1.m4a with an inserted empty edit decodes to the same 70656 frames as the original; a video+audio `.m4a` trims the audio's 1024 samples. Tests `m4a_edit_list_tests` in `crates/gk-audio/src/lib.rs`; `docs/rust-port.md` says so.

- **A source with a known extension but the wrong content says so:** a WAV renamed `.mp3` or `.flac` exited 2 with `unsupported feature: core (probe): no suitable format reader found` from symphonia, and plain text named `.wav` said only `not a readable WAV (truncated or damaged; ...)`, so a user could not tell the extension/content mismatch (gk chooses the decoder from the extension). Such a file now says `not a readable .mp3 file: the file is damaged or its content is not .mp3 (gk chooses the decoder from the file extension; probe said: ...)` (probe error kept for diagnosis) and `not a readable WAV (its content is not WAV audio, or it is truncated or damaged; the header or audio data is incomplete)`. Test `a_known_extension_with_wrong_content_names_that_extension_and_the_mismatch` (`crates/gk-audio/src/lib.rs`); README and `docs/language.md` say so.

- **A source with no or an unknown extension says which extensions gk accepts:** `gk -e 'grid 2' song out.wav` on an existing file named `song` said only `unsupported audio: source extension ''`, and `song.xyz` said `source extension 'xyz'`, so a user could not tell what to do although the decoder is chosen by the extension (not sniffed). Both now say `the file has no extension; gk chooses the decoder from the extension, so rename it to end in .wav, .mp3, .ogg/.oga/.opus, .flac, .m4a, .aac or .webm` / `source extension 'xyz' is not supported; accepted extensions are ... (rename the file if its content is one of these)`. Test `a_missing_or_unknown_extension_names_the_accepted_ones` (`crates/gk-audio/src/lib.rs`); README and `docs/language.md` say so.

- **A hard link to the source or script is refused like a symlink:** `ln song.mp3 copy.mp3; gk -e 'grid 2' song.mp3 copy.mp3` (and `--dump-grains copy.mp3`, or a hard link to a `gk run` script) exited 0 and wrote over the hard link, although a symlink or a `./`/`..` spelling of the same path was refused with `refusing to overwrite the source ...`. `same_file` now also compares device and inode on Unix, so any existing path that reaches the same file is refused with exit 2 before anything is written; the render itself was already temp-and-rename so the other link kept its bytes, but the documented refusal was skipped. Test `a_hard_link_to_the_source_is_refused_like_a_symlink` (`crates/gk-cli/tests/lang_source_overwrite.rs`); `docs/language.md` says so. Windows keeps the path-only check (hard links there are not compared by inode).

- **ADTS AAC (`.aac`) sources decode instead of being refused:** `gk -e 'grid 1' take.aac out.wav`
  exited 2 with `unsupported audio: source extension 'aac'` although `gk-query::AUDIO_EXTS` (so a
  bare `take.aac` is a local path, not a search) and the browser's file list already include
  `aac`, and the Python program decoded AAC via pydub/ffmpeg. `read_source` and
  `read_audio_bytes` now route `aac` to symphonia's ADTS reader (`read_aac`), the same pure-Rust
  decoder already enabled for AAC in M4A; F1.aac (transcoded from `tests/reference/decode/F1.flac`
  with `ffmpeg -c:a aac -b:a 96k -f adts`) decodes to 71680 frames at 22050 Hz (70 AAC frames of
  1024 samples, the same count ffmpeg gives; ADTS carries no edit list to trim) and renders like
  the other F1 encodings. Tests `aac_extension_decodes_adts_aac_from_path_and_bytes` (`crates/gk-audio`)
  and the `F1.aac` case in `every_documented_source_format_renders_through_the_script_cli`
  (`crates/gk-cli/tests/source_formats.rs`); README, `docs/language.md`, `gk --help` and the
  browser page list AAC.

- **`.opus` and `.oga` sources decode as Ogg (Opus/Vorbis) instead of being refused:** a standard
  Ogg Opus file named `take.opus` (or `take.oga`) exited 2 with `unsupported audio: source
  extension 'opus'` although README lists OGG (Vorbis or Opus) as an accepted source and the
  browser page accepts `.opus`/`.oga`; only `.ogg` worked, so an Opus file had to be renamed.
  `read_source` and `read_audio_bytes` now route `opus` and `oga` to the Ogg decoder (same
  OpusHead pre-skip and granule trim as `.ogg`); the rendered bytes match the same file named
  `.ogg`. Tests `opus_and_oga_extensions_decode_the_same_ogg_opus_file` (`crates/gk-audio`) and
  `opus_and_oga_extensions_render_the_same_bytes_as_ogg` (`crates/gk-cli/tests/source_formats.rs`);
  README and `docs/language.md` list the extensions.

- **`gk --record` stops its recorder child when gk is terminated:** SIGTERM or SIGINT sent to gk
  alone (e.g. `timeout` or a service stop; not Ctrl-C from a terminal, which already signals the
  whole process group) killed gk but left `pw-record`/`parecord`/`ffmpeg`/`arecord` running and
  holding the microphone. gk now catches SIGINT/SIGTERM/SIGHUP during a take, stops the recorder
  the same way it does at the end of a take, skips the render and exits 130/143/129. Test
  `record_signal_cleanup` (`crates/gk-cli/tests/record_signal_cleanup.rs`); `README.md` says so.

- **A `mix` refused at the 65536-grain cap no longer leaks its inner `stretch` or `band`:** `gk -e 'grid 1 | mix "pat xxxxxxxx cyc 0.0028728 | stretch 0.5"'` printed `'mix' (statement 2): more than 65536 grains in the merged list; the list is unchanged` and still doubled 24 grain times (269891 frames became 540400) because the inner `stretch 0.5` had already changed the whole render; a `band` in the refused layer applied the same way, and an inner seed draw counted as using the enclosing seed. The inner script now runs on a copy of the whole-mix settings and the copy is kept only when the merge is accepted. A dropped statement inside the refused quotes is still noted under `statement N's inner mix: ...`, like in an accepted layer. Test `mix_past_the_merged_grain_cap_is_refused_with_a_note` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **A missing output folder under an unwritable parent names the folder and parent:** `gk -e 'grid 2' sample.wav /nonexistent-dir/out.wav` said `cannot write /nonexistent-dir/out.wav: permission denied; choose a writable folder`, hiding that gk had tried to create the missing folder and `/` refused it (novice PROGRAM #2876). The output, grain-log, REPL and `recordings/` preflights now say `folder /nonexistent-dir does not exist and cannot be created because / is not writable; create the folder first or choose a writable folder` when the target folder is missing; a read-only existing folder still says `permission denied; choose a writable folder`. Test `a_missing_output_folder_under_an_unwritable_parent_names_both` (`crates/gk-cli/tests/missing_out_dir_script.rs`); `docs/language.md` says so.

- **Docs: slot-string separators match the program:** `docs/language.md` said every character in
  a quoted slot string is a slot and only spaces are ignored, while `pat "x..x;"`, `pat "+2;2;3"`
  and `pat "x..x | x.x."` all ignore `|`, `,` and `;` as bar or group separators (the same list
  `gk patterns --help` prints), and `;` is only refused as a statement separator outside a quoted
  slot string. The Syntax section now states the actual rule and the `has no slots` note for a
  separator-only string. No behaviour change; verified `pat "x..x;"` and `pat "x..x"` write the
  same 47 grains and `pat "+2;2;3"` and `pat +2,2,3` the same 71 grains.

- **A huge `grid` window followed by a later placement names the grid instead of staying
  silent:** `grid 999999 | pat tresillo` wrote its grains with no note, like a plain
  `pat tresillo`, so the huge number looked accepted (novice PROGRAM #2868). The long-window
  note is now rewritten to name the replacement:
  `grid 999999: the window is longer than the source; a later pat replaces its list, so this
  grid has no effect` (same for `euclid` and `poly`), dropping the stale "1 grain" wording
  (novice PROGRAM #2702). A later `grid` still replaces an earlier grid silently. Bytes are
  unchanged. Test `a_grid_window_longer_than_the_source_says_so`
  (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **A bad first `seed` word keeps its own note when an extra word follows:** `seed 1e400 foo`,
  `seed -1 foo`, `seed 999999999999999999999999999999 foo`, `seed 1.5 foo` and `seed abc foo`
  used to fall back to the generic `seed takes one whole number, got ...` note, losing the
  finite / non-negative / too-large reason named for the same word alone; they now say
  `seed must be a finite non-negative whole number, got '1e400'`, `seed must be a
  non-negative whole number, not '-1'`, `seed is too large, not '999...'`, `seed must be a
  non-negative whole number, got '1.5'` and `got 'abc'`. `seed 7 foo` still names the extra
  word. Test `seed_extra_word_keeps_the_first_word_note` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A `pat` note names the first bad option left to right:** `pat tresillo cyc 0 rot abc`,
  `pat tresillo cyc -1 rot abc` and `pat tresillo cyc 0 extra` used to blame the later `rot`
  word or extra word, and `pat tresillo acc x cyc 0` / `pat tresillo acc x rot abc` blamed the
  later option while hiding the earlier bad accent map; they now name the earlier option
  (`cyc must be a finite value > 0, got 0` / `got -1`, `accent map "x": "x" is not a dB
  number`), and `pat tresillo cyc 0 mute 1` names `cyc` rather than the glued operator.
  Existing wording for single faults is unchanged. Test
  `pat_option_notes_name_the_first_bad_option_left_to_right` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A bad first `backwards` word is named before a later non-finite word:** `backwards 2 1e400`
  used to say `backwards must be a finite probability 0..1, got '1e400'`, hiding the earlier
  out-of-range `2`; it now names `2`, and `backwards abc 1e400` names `'abc'`. `backwards
  1e400 2` still names `1e400` and `backwards 1 1e400` names the extra word `1e400`. Test
  `backwards_first_word_beats_later_non_finite_word` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A bad first `poly` word is named before a later non-finite count:** `poly abc 1e400` used
  to say `poly counts must be finite whole numbers ..., got '1e400'`, hiding that `abc` was the
  earlier bad word; it now names `abc`, and `poly 0 1e400` names `0`. `poly 1e400` keeps its
  finite wording and `poly 4 against 1e400` still names `1e400`, while `poly against 1e400`
  says a count is missing before `against` and `poly 4 1e400` says `against` separates counts.
  Test `poly_first_bad_word_beats_later_non_finite` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A bad first `euclid` word is named before a later bad word, including overflow:** `euclid
  99999999999999999999 inf` used to blame `inf` as non-finite steps and `euclid
  99999999999999999999 abc` used to say both words were not whole numbers; they now name the
  overflowing hits word as `too large` (or `too small` when negative), and `euclid abc
  99999999999999999999` names `'abc'`. Two malformed words keep the combined note, and a
  parseable out-of-range steps word keeps its range rewrite (`euclid <big> 8`). Test
  `euclid_first_bad_word_beats_later_overflow_or_non_finite` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A non-finite `slice` `env` value says it must be finite:** `slice 250 env inf`,
  `slice 250 env nan` and `slice 250 env 1e400%` used to say `env is 0-50; you wrote inf`,
  implying the word was a finite number out of range; they now say `env must be a finite whole
  number 0-50, got 'inf'`. A malformed length is still named first (`slice abc env inf` names
  `'abc'`). Test `a_non_finite_slice_env_value_says_it_must_be_finite`
  (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **A malformed `euclid` hits word is named before non-finite steps:** `euclid abc inf` used to say
  `euclid steps must be a finite whole number, got 'inf'`, hiding that `abc` was the earlier
  bad word; it now says `euclid hits must be a whole number, not 'abc'`. `euclid nan inf`
  keeps the combined finite notice, and `euclid 3 inf` still names `inf`. Test
  `malformed_euclid_hits_are_named_before_non_finite_steps` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A malformed `slice` length is named before its `env` value:** `slice abc env 200`,
  `slice abc env 12 %` and `slice abc env 99` used to say `env is 0-50; you wrote 200` and
  blamed the `env` value while the length word was not a number at all; they now say
  `slice length must be a whole number of ms, got 'abc'`. Numeric out-of-range lengths still
  name the `env` value first (`slice 1e400 env 99`). Test
  `malformed_slice_length_is_named_before_env` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A `mute` note names the first bad beat, and dangling commas are refused:** `mute 0 nan` and
  `mute 1.5 inf` used to blame the later non-finite word instead of the first bad beat; they now
  say `mute beats start at 1, got 0` and `mute beats must be whole numbers, got '1.5'`, and
  `mute 2,x 0` names `'x'`. A leading, trailing or doubled comma (`mute 1,`, `mute ,1`,
  `mute 1,,2`) used to be silently skipped and accepted; it is now dropped with a note that the
  beats are separated by commas. Spaces around a comma (`mute 1, 2`, `mute 1 , 2`) still work.
  Test `mute_names_the_first_bad_beat_and_rejects_empty_commas`
  (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Suggested commands shell-quote paths with spaces and shell metacharacters:** `gk "my song.wav"
  sp2.wav` used to say `Write gk -e 'grid 2 | pick random' my song.wav sp2.wav`, and copying that
  command split the source in two and failed with `unexpected extra word after OUT`; it now prints
  `gk -e 'grid 2 | pick random' 'my song.wav' sp2.wav`, which runs as printed. The missing-SOURCE
  and missing-`-e` hints quote their path words the same way, while plain paths stay bare. Test
  `script_without_e_names_the_real_command` (`crates/gk-cli/tests/lang_flag_position.rs`);
  `docs/language.md` says so.

- **A `band` note names the first real mistake:** `band raw nan`, `band raw 1e400`,
  `band 200 3000 nan` and `band 200 3000 1e400` used to say `band must be two finite
  frequencies in Hz with low < high, got '<word>'`, blaming an extra word instead of the
  statement's shape; they now say `band raw takes no argument, got '<word>'` or
  `got extra word '<word>'`. When a pair has several faults the earlier one is named:
  `band 200 100 nan` says `band needs low < high, got 200 100`, `band abc 1e400` names
  `'abc'`, and `band 0 inf` says `band frequencies must be above 0 Hz, got 0`. Test
  `band_extra_and_non_finite_words_name_the_first_mistake` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A bad `poly` count is named before its separator:** `poly abc 3`, `poly 0 3`, `poly 4.5 3`,
  `poly 4against 3` and `poly 4,against 3` used to say `poly separates counts with 'against'`,
  telling the writer to add `against` when the count itself was wrong; they now name the bad
  count (`got 'abc'`, `got 0`, `got '4.5'`, `got '4against'`, `got '4,against'`). `poly 4 3`
  still says `poly separates counts with 'against'`. Test
  `poly_bad_count_is_named_before_the_separator` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A comma or slash between `poly` counts names `against`:** `poly 2,4` and `poly 2/4/6` used to
  say `poly counts must be whole numbers between 1 and 1024, got '2,4'`, hiding that a separator
  convention was the mistake; they now say `poly joins counts with 'against', got ',' in '2,4'
  (poly 4 against 3)` (likewise `'/' in '2/4/6'` and `poly 4 against 3,5` naming `'3,5'`). A
  trailing or non-numeric piece (`poly 2,`, `poly 2,x`) keeps the whole-number note. Test
  `poly_comma_or_slash_between_counts_names_against` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **An operator or setting glued after any other complete statement also shows the missing `|`:**
  `gain 2 mute 1`, `stretch 2 mute 1`, `speed 0.9 mute 1`, `band 200 3000 mute 1`,
  `band raw mute 1`, `seed 7 mute 1`, `backwards 0.5 mute 1`, `pick random mute 1`,
  `mirror mute 1`, `mute 1 gain 2` and `mix "grid 2" mute 1` used to name only the extra word;
  each now adds `'mute' is an operator, put it after '|': '<statement> | mute ...'`, and a glued
  setting says `'seed' is a setting` (`stretch 2 seed 7`). Non-operator extra words keep their
  old notes. Test `a_glued_operator_or_setting_after_other_statements_suggests_a_pipe`
  (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An operator glued after `euclid`, `poly` or `grid` arguments shows the missing `|`:** `euclid 3
  8 mute 1`, `poly 4 against 3 mute 1` and `grid 2 mute 1` named the extra word but left the
  rewrite implicit; each now adds `'mute' is an operator, put it after '|': '<statement> | mute ...'`
  with the statement as written (also `grid 2 fill mute 1`, and the single-word tail `poly 4
  against 3 mute`). Non-operator extra words keep their old notes. Test
  `a_glued_operator_after_euclid_poly_or_grid_suggests_a_pipe` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **An operator glued after `pat` options names the missing `|`:** `pat tresillo cyc 2 mute 1`
  used to say only `unknown pat option 'mute'`, and `pat tresillo acc 0,-6 mute 1` blamed `mute` as
  a dB number. Both now name `mute` as an operator and show the rewrite `pat tresillo cyc 2 | mute 1`
  (or `pat tresillo acc 0,-6 | mute 1`), like the existing `pat tresillo mute 2` hint. Test cases in
  `a_glued_operator_after_pat_is_named_instead_of_the_pattern` (`crates/gk-lang/src/lib.rs`);
  `docs/language.md` says so.

- **A `pat` option followed by another option names the missing value:** `pat tresillo cyc rot 1`
  used to say `bad pat option: 'cyc' takes a number, got 'rot'`, blaming the next option word; it now
  says `'cyc' needs a value (cyc C)`, like the end-of-statement form, and likewise `pat tresillo rot
  cyc 2` gives `'rot' needs a value (rot N)`. Test cases in
  `a_pat_option_without_a_value_names_the_option_and_bare_pat_needs_a_pattern`
  (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **A misplaced `fill` with an extra word after `grid` names both problems:** `grid fill 3 foo` used to say `grid needs a whole number of beats, not 'fill' (write grid 2)` — blaming `fill` and suggesting a grid without it — even though `3` is a valid count and `foo` is the real extra word. It now says `fill goes after the number of beats (write grid 3 fill), got extra word 'foo'`, and `grid fill foo bar` still names `'foo'` as the bad word with `write grid 2 fill`. Test cases in `bad_euclid_and_grid_arguments_name_the_word_and_one_fix` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **A bad `pat acc` token is named on its own:** `pat bembe acc 0, -6 extra` used to quote the whole whitespace-joined map (`accent map "0, -6 extra": "-6 extra" is not a dB number`), hiding that `extra` is the bad word; it now says `accent map "0, -6 extra": "extra" is not a dB number (acc K1,K2,...)`. Two numbers without a comma (`acc 1 2`) now say `entries need commas between numbers, got "1 2" (acc 0,-6)` instead of calling the whole run one token, while `acc 3, -3` and `acc "0, -6"` still parse and a single bad token keeps its wording (`acc x,-9`, `acc nan`). Test cases in `pat_acc_accepts_spaces_after_commas_and_bad_options_do_not_blame_the_pattern` and `non_finite_accents_and_cycle_are_rejected`; `docs/language.md` says so.

- **A wrong `poly` separator word is named even when more counts follow:** `poly 4 against 3 foo against 2` used to say `poly separates counts with 'against'` (a generic note) although the separator after `3` was `foo`; it now says `poly joins counts with 'against', got 'foo' (poly 4 against 3)`, like the shorter `poly 4 foo 3 against 2`. A number where `against` belongs (`poly 4 5 6`) says `poly separates counts with 'against'`, and `poly 4 3` keeps that note. Test `poly_bad_counts_and_dangling_against_are_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Spaces after commas in a `mute` list are accepted:** `grid 1 | mute 1, 2` (and `mute 1 , 2`) used to drop the statement with `mute beats must be whole numbers, got ' 2'` although a comma list with spaces is ordinary prose and `pat acc` accepts it; spaces around commas are now trimmed so `mute 1, 2` means `mute 1,2`, while `mute ,` still says it needs a beat and a bad token (`mute 2, nan`) is still named with the spaces trimmed. Test assertions in `mute_bad_beat_values_are_named_with_the_1_based_rule` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **`grid fill` with no number names `grid 2 fill`, not `grid 2`:** `gk -e 'slice /3 | grid fill' src.wav out.wav` said `'grid' with no number is 'grid 2' ...` although the fill was kept and the output differs from `slice /3 | grid 2` (71 grains vs 24 on the 120 BPM click; `slice /3 | grid 2 fill` gives the same bytes); it now says `'grid fill' with no number is 'grid 2 fill' (a filled two-beat window); write 'grid 1 fill' for one window per beat`, and a later placement rewrites that fill wording too. `grid fill 3` (fill before the number) used to say `grid needs a whole number of beats, not 'fill' (write grid 2)`; it now says `fill goes after the number of beats (write grid 3 fill, not grid fill 3)`, while `grid fill foo` names `'foo'` with `write grid 2 fill`. Test assertions in `grid_alone_puts_one_beat_grains_at_each_window_start` and `bad_euclid_and_grid_arguments_name_the_word_and_one_fix` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An extra word after a complete `poly` statement is named:** `poly 4 against 3 foo` and `poly 4 against 3 5` used to say `poly separates counts with 'against'` although `against` was written; they now say `poly takes counts joined by 'against', got extra word 'foo' (poly 4 against 3)` (or `'5'`). A bad count before the trailing word is still named first (`poly 0 against 3 foo` says `got 0`), and `poly 4 3` keeps `poly separates counts with 'against'`. Test `poly_bad_counts_and_dangling_against_are_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Misplaced `fill` after `grid` names the real extra word:** `grid 2 fill foo` and `grid 2 fill 3` used to say `got extra word 'fill'` even though `fill` is valid there; they now name the word that displaces it (`got extra word 'foo' (write grid 2 fill)` / `got extra word '3' (write grid 2 fill)`). Test assertions in `bad_euclid_and_grid_arguments_name_the_word_and_one_fix` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Bad `mix` scripts are named:** `mix grid 2` and `mix foo` used to fall back to the generic `mix takes one quoted script...` form note; they now name the first word (`got 'grid'`, `got 'foo'`), and an unclosed quote (`mix "grid 1`) says the script has no closing quote. Test assertion in `a_bad_argument_to_backwards_ss_or_mirror_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Extra `slice` words are named:** `slice 250 foo`, `slice /2 40` and `slice 250 env 8 foo` used to fall back to the generic `slice takes a length in ms...` form note; they now say `slice takes a length in ms ..., got extra word 'foo' (write slice 250)`, while `slice abc foo` and `slice 250 env abc foo` name the first bad length or env value. Test `slice_extra_words_are_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Standalone `pat` option words point at `pat`:** `grid 2 | rot 1` used to be dropped with only `did you mean 'pat'?` (and `grid 2 | cyc 2` with no hint at all) although `cyc` and `rot` are `pat` options listed in the docs; standalone `cyc`, `rot` and `acc` now say `cyc is a pat option: pat tresillo cyc 2` (or `pat tresillo rot 1`, `pat tresillo acc 3,-3`). Test `standalone_pat_option_words_point_at_pat` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Bad or extra `grid` words are named:** `grid 1 foo` and `grid 2 3` used to say `grid takes one number of beats and an optional fill (you wrote 2 words)`, and `grid abc foo` fell back to that same form note; they now say `grid takes one number of beats and an optional fill, got extra word 'foo'` (or `'3'`), and `grid abc foo` names `'abc'` (`grid needs a whole number of beats, not 'abc'`). `grid 2 3 fill` names `'3'` and suggests `write grid 2 fill`. Test `bad_euclid_and_grid_arguments_name_the_word_and_one_fix` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Bad or extra `euclid` words are named:** `euclid abc` used to say `euclid needs 2 numbers, hits and steps (you wrote 1 number)` and `euclid 3 8 extra` claimed `you wrote 3 numbers`; they now say `euclid needs 2 numbers, hits and steps; got 'abc'` and `euclid takes 2 numbers, hits and steps, got extra word 'extra'`, while `euclid 3` keeps the missing-steps note and pair errors keep naming which of hits/steps is wrong. Test `bad_euclid_and_grid_arguments_name_the_word_and_one_fix` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Bad `seed` words are named:** `seed abc` and `seed 1.5` used to print only `seed takes one whole number (seed 7)`, and `seed abc foo` the same generic note; they now say `seed must be a non-negative whole number, got 'abc'` (or `'1.5'`), `seed -1.5` says `not '-1.5'`, and `seed abc foo` names `'abc'` as the bad first word, while an extra word after a valid seed keeps `seed takes one whole number, got extra word 'foo'` and `seed 1e400` keeps its finite-value note. Test `bad_seed_words_are_named_and_fractional_or_negative_say_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Fractional `slice ... env` values say they must be whole numbers:** `slice 250 env 12.5` and `slice 250 env 12.5 %` used to say `env is 0-50; you wrote 12.5`, which is wrong for a value inside 0-50; they now say `env takes a whole number 0-50, got '12.5'` (and keep the attached-`%` hint for the spaced form), while out-of-range and non-finite values keep `env is 0-50; you wrote ...`. A bare `%` (`slice 250 env %`) now says `env needs a percentage 0-50` instead of `got ''`. Test `fractional_and_non_positive_slice_lengths_are_named` and `a_bad_or_missing_slice_env_value_is_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Extra words after `mix` and after a `pat` option value are named:** `mix "grid 1" foo` used to print only `mix takes one quoted script (mix "grid 2 | pat bembe")`; it now says `mix takes one quoted script, got extra word 'foo' (mix "grid 2 | pat bembe")`. A second number after a `pat` option value (`pat tresillo rot 1 2`, `pat tresillo cyc 1 2`) used to say `unknown pat option '2'`; it now says `'rot' takes one value, got extra word '2'` (likewise `'cyc'`). Test `a_bad_argument_to_backwards_ss_or_mirror_says_so` and `pat_acc_accepts_spaces_after_commas_and_bad_options_do_not_blame_the_pattern` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Extra words after `backwards`, `seed`, `mirror` and `snap` name the extra word:** `backwards 0.5 foo`, `seed 7 foo`, `mirror 3` and `snap 1` used to print only the generic form or no-argument note; they now say `backwards takes a probability 0..1, got extra word 'foo' (e.g. backwards 0.5)`, `seed takes one whole number, got extra word 'foo' (seed 7)`, `mirror takes no argument, got '3' (write mirror)` and `snap takes no argument, got '1' (write snap)`, while an invalid first word keeps the form note. Test `a_bad_argument_to_backwards_ss_or_mirror_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Extra words after `gain`/`stretch`/`speed` and `band` name the extra word:** `gain 0.5 foo`, `stretch 0.5 2`, `speed 0.9 2`, `band 200 3000 foo` and `band raw foo` used to print only the generic form note; they now say `gain takes one positive number, got extra word 'foo' (e.g. gain 0.5 or gain 2)` (and the matching wording for `stretch`/`speed`), `band takes two frequencies in Hz with low < high, got extra word 'foo' (band 200 3000), or raw to turn it off`, or `band raw takes no argument, got 'foo' (write band raw)`, while an invalid first word keeps the form note. Helpers `positive_factor_argument_note` and `band_argument_note`; test `a_bad_argument_to_backwards_ss_or_mirror_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **`pick onset` on a source with no detected onsets says why nothing moved:** `gk -e 'grid 1 | pick onset' silence.wav out.wav` used to keep every grain at its own source time without a word; it now prints `'pick onset' (statement 2): no onsets were detected in the source (silence or no sharp attacks), so the grains keep their own source times`, and a later placement that replaces the list drops the note with it (`grid 2 | pick onset | grid 3` stays silent), as do `pick random` re-sourcing every grain (`grid 1 | pick onset | pick random` prints no `pick onset` note) and a second `pick onset` (`grid 1 | pick onset | pick onset` prints one note, for statement 3). The same note appears when onsets exist but none can serve a grain (`... no onset at or after any grain's source time could be used, so the grains keep their own source times`). Tests `pick_onset_with_no_detected_onsets_says_the_grains_keep_their_times` and `pick_onset_with_no_usable_onset_says_the_grains_keep_their_times` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Out-of-range `band` frequencies name the value:** `band 0 3000` says `band frequencies must be above 0 Hz, got 0`, and `band 3000 200` says `band needs low < high, got 3000 200`; a non-numeric frequency beside a number (`band 200 abc`, `band xyz 3000`) says `band frequencies must be numbers, got 'abc'` (or `'xyz'`), while a non-finite frequency, a single frequency and two non-numbers keep their existing notes. Helper `band_argument_note`; test `a_bad_argument_to_backwards_ss_or_mirror_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **`stretch` says which way the number goes** (novice LANGUAGE #2904): the docs and `stretch`'s argument notes now state that **R > 1 is faster and shorter, R < 1 is slower and longer** (the factor is a speed, not a length: `stretch 2` does not double the file), and `stretch` error examples read `stretch 0.5 is slower/longer, stretch 2 is faster/shorter` instead of `e.g. stretch 0.5 or stretch 2`. `docs/language.md` and `README.md` say so; tests `a_bad_argument_to_backwards_ss_or_mirror_says_so` and `a_non_finite_option_word_is_named_as_out_of_range` (`crates/gk-lang/src/lib.rs`).

- **Zero or negative `gain`/`stretch`/`speed` names the value:** `gain 0`, `stretch -1` and `speed 0` used to print only the generic form note; they now say `gain must be above 0, got 0 (e.g. gain 0.5 or gain 2)`, `stretch must be above 0, got -1 ...` and `speed must be above 0, got 0 ...`, while `gain abc` keeps the form note and non-finite tokens keep their `finite value > 0` wording. Helper `positive_factor_argument_note`; test `a_bad_argument_to_backwards_ss_or_mirror_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An out-of-range `backwards` probability names the value:** `backwards 2` and `backwards 1.5` used to print only the generic form note (`backwards takes a probability 0..1`); they now say `backwards must be a probability 0..1, got 2 (e.g. backwards 0.5)`, while `backwards x` keeps the form note and non-finite tokens keep their wording. Test `a_bad_argument_to_backwards_ss_or_mirror_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Bad `mute` beat values name the value and the 1-based rule:** `mute 0`, `mute -1`, `mute 1.5`, `mute 2,x` and `mute ,` used to print only the generic form note (`mute takes beat numbers (mute 2 or mute 2,4)`); they now say `mute beats start at 1, got 0`, `mute beats must be whole numbers, got '1.5'` (or `'x'`), or `mute needs at least one beat number`, while non-finite tokens keep their wording. An all-digit beat too large for a whole number names that instead of blaming its digits: `mute 99999999999999999999` says `mute beats must be whole numbers, 99999999999999999999 is too large`, and `mute -99999999999999999999` says `mute beats start at 1, got -99999999999999999999`. Helper `mute_argument_note`; test `mute_bad_beat_values_are_named_with_the_1_based_rule` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Malformed `poly` statements name the dangling `against`, wrong separator, fractional or out-of-range count:** `poly 4 against`, `poly against 3`, `poly 4 3`, `poly 4 foo 3`, `poly 4.5 against 3`, `poly 0 against 3`, `poly 1025 against 3` and `poly 99999999999999999999 against 3` used to fall back to the generic `poly takes up to 64 streams...` note; they now name the missing count, separator, or bad count (`poly needs a count after 'against'`, `poly separates counts with 'against'`, `poly counts must be whole numbers between 1 and 1024, got '4.5'`, `poly count must be between 1 and 1024, got 1025`) and keep the generic note only for too many streams and non-finite words (whose existing wording is unchanged). Helper `poly_argument_note`; test `poly_bad_counts_and_dangling_against_are_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Fractional and non-positive `slice` lengths and fractional `env` values name the word:** `slice 2.5`, `slice 2.5ms`, `slice 1e3`, `slice 250.0`, `slice 0`, `slice -5`, `slice 250 env 12.5` and `slice 250 env 12.5 %` used to fall back to the generic form note (`slice takes a length in ms...`); they now say `slice length must be a whole number of ms, got '2.5'`, `slice length must be above 0, not 0`, or `env is 0-50; you wrote 12.5 (try env 8)`, while a bad `env` still takes precedence over a bad length (`slice 2.5 env 99` names `99`). A non-numeric or missing `env` value also names the problem: `slice 250 env abc` says `env takes a whole number 0-50, got 'abc'`, `slice 250 env` says `env needs a percentage 0-50`, and `slice 250 env abc %` names the bad value and says to write the `%` attached (`env 12%`, not `env 12 %`); test `a_bad_or_missing_slice_env_value_is_named`. Test `fractional_and_non_positive_slice_lengths_are_named` and `a_bad_or_missing_slice_env_value_is_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Non-finite `slice` lengths and comma-list `mute` tokens name the word:** `slice 1e400`, `slice nanms`, `slice inf env 8` and `mute 2,nan` used to fall back to the generic form notes (`slice takes a length in ms...`, `mute takes beat numbers...`); they now say `slice length must be a finite whole number of ms, got '1e400'` or `mute beats must be finite whole numbers, got 'nan'`, while `slice 1e400 env 99` still names the bad `env` first and non-numeric words keep the form note. Test `a_non_finite_slice_length_or_mute_list_token_is_named` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Non-finite whole-number script options name the word and their range instead of blaming valid digits:** `pat x rot 1e400`, `grid nan`, `euclid nan 8`, `euclid 3 inf`, `mute 1e400`, `poly 1e400`, `slice /1e400`, `slice 250 env inf` and `seed 1e400` used to fall back to form notes (`'rot' takes a whole number`, `grid needs a whole number of beats, not 'nan'`, `mute takes beat numbers`, `poly takes up to ...`, `seed takes one whole number`); a word that parses as a float but is not finite now says it must be a finite whole number (or, for `env`, `env is 0-50; you wrote inf`), naming the word, while non-numeric and valid out-of-range words keep their existing notes. Helper `non_finite_number`; test `a_non_finite_whole_number_option_is_named_as_out_of_range` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Out-of-range numbers in `gain`/`stretch`/`speed`/`backwards`/`band` say they are out of range:** `gain 1e400`, `stretch nan`, `speed inf`, `backwards 1e400` and `band 1e400 3000` used to fall back to the generic form note (`gain takes one positive number...`), blaming valid digits; a word that parses as a float but is not finite now says `gain must be a finite value > 0, got '1e400'` (with the matching wording per operator), while a non-numeric word (`gain abc`) keeps the form note. Test `a_non_finite_option_word_is_named_as_out_of_range` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An out-of-range `pat cyc` says it is out of range, not that it is not a number:** `pat x cyc 1e400` (and `cyc nan`/`inf`) parsed as a float that overflows or is not finite, then said `bad pat option: 'cyc' takes a number, got '1e400'`, blaming valid digits; it now says `'cyc' must be a finite value > 0, got '1e400'`, while a non-numeric word (`cyc abc`) keeps `'cyc' takes a number`. Test `pat_acc_accepts_spaces_after_commas_and_bad_options_do_not_blame_the_pattern` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An existing directory passed to `--dump-grains` says it is a folder and suggests a file inside it:** `gk -e 'grid 1' src.wav out.wav --dump-grains dumps` (and `gk lib`, `gk --record`) answered `UNKNOWN: cannot write grain log dumps: is a directory`, while `--dump-grains dumps/` and `.` already explained the path names a folder and suggested a file path, as `docs/language.md` promises. An existing directory now prints `UNKNOWN: cannot write grain log dumps: it names a folder, not a file; write a file path such as dumps/log.tsv` (exit 3, before audio is written or replaced); test `an_existing_directory_grain_log_is_refused_as_a_folder_with_a_file_hint` (`crates/gk-cli/tests/lang_dump_grains.rs`).

- **A wrong relative `slice /N` or `slice *N` says what is wrong instead of the generic form note:** `slice /0`, `slice /-999...`, `slice /abc`, `slice *0` and `slice /999999999999999999999999` all read `slice takes a length in ms ...`; they now say `slice /N needs N above 0` / `needs N as a positive whole number` / `is shorter than 1 ms` (and the `*N` equivalents), keeping the valid `env PCT` check; a `/N` too tiny to round to 1 ms is refused as such rather than malformed. Helper `slice_relative_note`; test `unusable_relative_slice_lengths_name_what_is_wrong` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An overflowing `slice` length clamps to the source instead of being called malformed, and an overflowing `env` names the 0-50 range:** `slice 999999999999999999999999 | grid 2` was dropped with the ordinary "slice takes a length in ms" form note, unlike `slice 999999999999`, which clamps to the source and prints `slice is longer than the source (...)`. A positive all-digit length too large for i64 (bare, with `ms`, or after `*`) is now taken as a huge slice and clamps with the same note; `slice 250 env 999...` (with or without `%`, or split `env 999... %`) now says `env is 0-50; you wrote 999... (try env 8)` instead of the generic form note. Helper `slice_whole_number` and tests `overflowing_slice_length_parses_and_overflowing_env_names_the_range` and the extended `slice_longer_than_the_source_says_so_and_keeps_the_bytes` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An overflowing all-digit script integer says too large or out of range, not "not a whole number":** `seed 999999999999999999999999999999` said `seed takes one whole number`, `grid 999...` said `not '999...'`, `euclid 3 999...` said `steps must be a whole number`, and `pat x rot 999...` said `'rot' takes a whole number`, blaming valid digits for a value that does not fit. Notes now say `seed is too large` / `seed must be a non-negative whole number` (negative), `grid ... is too large` / `above 0 (you wrote ...)` (negative), `euclid hits/steps must be between ... (you wrote 999...)` with a clamped rewrite, and `'rot' is too large` / `too small`, matching the `gk lib` flag wording. Test `overflowing_integer_arguments_say_too_large_not_whole_number` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **An escaped quote no longer hides a `;` separator:** `gk -e 'pat "x\"x"; grid 2' src.wav out.wav` reported `pattern not understood` and suggested `pat "x\"x"; | grid 2`, because `unquoted_semicolon` toggled on the escaped quote and thought the real closing quote opened a string. It now skips `\"` and `\\` inside quotes like the splitter and word tokenizer, so the statement is dropped with `';' is not a separator (dropped); separate statements with | or a newline`; `;` inside a quoted argument after an escaped quote stays data. Test `semicolon_is_not_a_separator_and_is_named` (`crates/gk-lang/src/lib.rs`).

- **A NUL byte in a script is refused as plain text, naming its line:** `printf 'grid 2\0\n' | gk run - src.wav out.wav` reported `grid needs a whole number of beats, not '2'`, blaming a valid number and hiding the damaged file (a NUL is valid UTF-8, so it reached the parser inside the token). `gk -e -`, `gk run FILE` and `gk run -` now refuse with exit 2 (`the script contains a NUL byte on line N: a script must be plain text; ...`) before resolving SOURCE or writing anything, and `gk repl` drops a corrupt line with a note and goes on, like invalid UTF-8. Test `a_nul_byte_in_a_script_is_refused_as_text_naming_its_line` (`crates/gk-cli/tests/lang_stdin.rs`); `docs/language.md` says so.

- **Help with `--record` describes the live-take form:** `gk --record 0.1 --help`, `gk --record 0.1 -e --help` and `gk --record 0.1 run --help` printed the whole top-level file-source help, which asks for a SOURCE that the record form does not take. They now print `usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav ...` naming `run FILE`, the `.gk` shorthand, the 10 s default and `--record-device`/`--record-backend`/`--list-inputs`. Test `record_help_describes_the_live_take_form` (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.

- **`gk --list-inputs` refuses an empty `--dump-grains` path instead of listing over it:** `gk --list-inputs --dump-grains ''` (also `--dump-grains=`, with `--record` or a full command form) printed the capture listing and exited 0, while `gk lib --list-inputs --dump-grains ''` and the other command forms refused `--dump-grains needs a PATH` with exit 2. The listing branch now refuses it before printing anything, matching the other forms. Test cases in `list_inputs_refuses_extra_words_past_out_in_every_command_form` (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.

- **`gk --help COMMAND` and `gk patterns --help` print that command's own usage:** `gk --help run`, `gk --help -e`, `gk --help repl`, `gk --help lib` and `gk patterns --help` all printed the whole top-level help, and `gk --help patterns` did too; only `gk run --help` and the other help words after a command word gave command usage. A leading `--help`/`-h` before a known command now prints the same per-command help (the `lib` help, the one-line usages for `-e`/`run`/`repl`, or the new one-line `usage: gk patterns` line), while a non-command word keeps the top-level help (`gk --help`, `gk --help some.gk`, `gk --help amc`, `gk --help cut`, `gk --help --tui`). Tests `leading_help_prints_the_named_command_usage_and_global_help_otherwise` in `crates/gk-cli/tests/lang_flag_position.rs` and `patterns_refuses_extra_words_and_options_instead_of_ignoring_them` in `crates/gk-cli/tests/lang_script_errors.rs`; `docs/language.md` says so.

- **`--list-inputs` with extra words is refused in the plain and script forms too:** `gk --list-inputs src.wav out.wav extra` (and the same extra word after `OUT` in `gk -e`, `gk run`, `gk repl` after `OUTDIR`, `gk --record`, before or after `--list-inputs`) exited 0 and printed the capture listing, ignoring the extra word. Extra words past the command's OUT/OUTDIR now exit 2 with `unexpected extra word after OUT: 'extra' ...` (or `after OUTDIR`) before the listing runs, matching `gk lib`; valid forms with no positionals or SOURCE OUT still list. Test `list_inputs_refuses_extra_words_past_out_in_every_command_form` (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.

- **`gk lib ... --list-inputs` refuses extra words past SOURCE OUT instead of listing:** `gk --list-inputs lib src.wav out.wav extra` and `gk lib src.wav out.wav extra --list-inputs` exited 0 and printed the capture listing, skipping the `extra word after OUT` refusal that the same command gives without `--list-inputs`. Extra positionals are now refused with exit 2 (`unexpected extra word after OUT: 'extra' (gk lib takes one SOURCE and one OUT.wav)`) before the listing runs; `--list-inputs` with no positionals or with SOURCE OUT still lists. Test `list_inputs_works_in_lib_and_refuses_an_inline_value` (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.

- **An empty or blank `--record-device` is refused before the mic opens:** `gk --record 1 --record-device "" -e 'grid 1' take.wav` (and a whitespace-only value) passed option parsing, printed `● Recording 1s…`, created `recordings/`, and only then failed with `capture source '' is not one this audio server offers ...`. `--record-device` now rejects an empty or whitespace-only value at parse with exit 2 (`--record-device takes a capture source name (see gk --list-inputs), not ""`) before any take directory is created or the mic opens, matching `--record-backend`. Test `record_rejects_empty_device_before_recording` (`crates/gk-cli/tests/lang_flag_position.rs`); README and `docs/language.md` say so.

- **A grain log whose folder is an output path (or contains one) is refused before anything is created:** `gk -e 'grid 2' src.wav take --dump-grains take.mp3/log.tsv` created the missing folder `take.mp3` while staging the log, then failed writing the MP3 with `UNKNOWN: cannot write take.mp3: is a directory` and left the stray folder behind; `gk -e 'grid 2' src.wav dir/out.wav --dump-grains dir` rendered `dir/out.wav` and `dir/out.mp3` first and then failed replacing the log over the folder it had just created. `check_script_output_conflicts` now also compares path containment (same normalisation and case folding as `same_file`) and refuses both with exit 2 (`refusing to overwrite the output take.mp3: --dump-grains take.mp3/log.tsv would be written inside it; choose another path` / `... names a folder containing it; ...`) in `gk -e`, `gk run`, `gk lib` and `gk --record`; nothing is created and no audio is written. Test `a_grain_log_inside_or_containing_an_output_target_is_refused` (`crates/gk-cli/tests/lang_dump_grains.rs`); `docs/language.md` says so.

- **Output names are chosen before the grain log's folder is created:** `gk -e 'grid 2' src.wav take --dump-grains take/out.wav` (with `take` missing) created `take/` while staging the log, so the later name choice saw a directory and switched the audio from `take.wav`/`take.mp3` to `take/out.wav`/`take/out.mp3`, and the grain log replaced the WAV. The output names are now resolved before staging, so the run writes `take.wav`, `take.mp3` and the log at `take/out.wav`. Test `dump_grains_folder_must_not_change_a_missing_out_name` (`crates/gk-cli/tests/lang_dump_grains.rs`); `docs/language.md` says so.

- **An OUT named `..wav` or `..mp3` keeps its name instead of failing on `..`:** `gk -e 'grid 2' src.wav ..wav` refused with `UNKNOWN: cannot write ..: is a directory` because `Path::with_extension` turns a dot-leading name whose stem is `.` into `..` (the parent folder); it now writes `..wav` and `..mp3` (likewise `..mp3` gives `..wav` and `..mp3`), matching the `.wav`/`.mp3` swap rule. Test `dotdot_wav_out_keeps_its_name_and_swaps_the_other_extension` (`crates/gk-cli/tests/output_name.rs`).

- **`gk patterns` refuses extra words and options instead of ignoring them:** `gk patterns song.wav out.wav` printed the pattern table and exited 0, silently dropping a mistyped render; `gk patterns --pick 2` and `gk patterns --seed 7` printed the table with exit 0 too, because the command returned before option parsing. Extra words now exit 2 with `unexpected extra words after patterns: ... (gk patterns takes no arguments; to render a source file named patterns write gk -e 'SCRIPT' patterns OUT.wav)`, action options exit 2 with `gk patterns takes no options: drop --pick` (unknown flags keep their parser errors, e.g. the `--seed` hint), and `gk patterns --help` prints the patterns usage. `--low-memory` stays accepted as the global compatibility no-op. Test `patterns_refuses_extra_words_and_options_instead_of_ignoring_them` (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` says so.

- **Built-in pattern names and slot characters are discoverable in-program:** `gk patterns` and the REPL `:patterns` command print the 38 named rhythms (name, skeleton, hits/slots, cycle, accent, note) and the slot alphabet (`hits x X 1 # o`, `rests . - _ 0`), plus `+2,2,3` meters and the `cyc`/`rot`/`acc` options. A script `pat list` is dropped with that table as its note instead of an unknown-pattern error, and the unknown-pattern note points at `gk patterns`. `docs/language.md` replaces the one-paragraph name list with a table; tests `pat_list_answers_with_the_pattern_table_and_drops` and `repl_patterns_command_lists_names_and_slot_characters`.

- **A quoted `~/...` path expands to the home folder:** SOURCE, OUT, OUTDIR, the `run` script FILE, `--dump-grains` and `--record` paths now expand a leading `~/` (or bare `~`) even when quoted, so `gk -e 'grid 2' "~/src.wav" "~/take.wav"` writes into home instead of creating a literal `~` folder in the current directory; `~user` stays literal. Multiple slashes after `~` stay in home too (`~//take.wav` is `~/take.wav`, not `/take.wav`). Test `crates/gk-cli/tests/tilde_paths.rs`; README and `docs/language.md` say so.

- **A whitespace-only SOURCE is refused as empty instead of searching YouTube for “”:** `gk -e 'grid 2' '   ' out.wav`, `gk lib '   ' out.wav` and `gk repl '   ' takes` trimmed SOURCE to an empty query and printed `Searching YouTube for “”…` (or a no-results line) instead of the empty-SOURCE refusal. All three now exit 2 with `SOURCE is empty: give an audio file, a URL or search words` before any search, download or output. Test `a_whitespace_only_source_is_refused_before_a_youtube_search` (`crates/gk-cli/tests/output_name.rs`); `docs/language.md` says so.

- **A second `--dump-grains` is named as the duplicate even when the last one has no PATH:** `gk -e 'grid 1' src.wav out.wav --dump-grains a.tsv --dump-grains` said `--dump-grains needs a value` with the usage line because the value was read before the duplicate check (unlike `--pick`, `--record`, `--record-device` and `--record-backend`, and unlike `gk lib`, which already checked first). The duplicate check now runs first and prints `--dump-grains given twice: write one grain log per gk` with exit 2; `duplicate_single_valued_flags_are_refused_before_recording_or_writing` (`crates/gk-cli/tests/lang_flag_position.rs`) covers both the repeated pair and the missing-value pair.

- **A non-UTF-8 command-line argument is refused with exit 2 instead of a Rust panic:** `gk -e $'grid 1\xff' src.wav out.wav` (or any non-UTF-8 path, option value or flag word) panicked in `std::env::args()` with exit 101 and a backtrace note. `main` now uses `args_os` and `into_string`: it prints `argument N is not valid UTF-8: '<lossy word>' (gk takes UTF-8 script text, paths and options)` with exit 2 and writes nothing. Test `non_utf8_argument_is_refused_cleanly` (`crates/gk-cli/tests/argv_utf8.rs`); `docs/language.md` says so.

- **A quiet `GRAINNEUKELN_TARGET_DBFS` no longer blames the peak ceiling:** with a very low target such as `-80` and the default peak ceiling, the 16-bit sample flooring leaves the achieved RMS slightly off and gk printed `GRAINNEUKELN_PEAK_DBFS=-1 caps the peak at -1 dBFS; raise GRAINNEUKELN_PEAK_DBFS`, although the ceiling was never reached (a `-100` target rounds to silence, RMS `-inf`). The note now appears only when the peak ceiling actually capped the gain and the target was missed. Test `a_quiet_target_not_capped_by_the_ceiling_does_not_blame_the_ceiling` (`crates/gk-cli/tests/target_dbfs_env.rs`).

- **An uppercase `.WAV`/`.MP3` OUT swaps the other extension like lowercase:** `gk -e 'grid 2' src.wav Friend.WAV` wrote `Friend.WAV.wav` and `Friend.WAV.mp3` because `output_paths` matched the extension case-sensitively; it now treats `.WAV`/`.MP3` (and bare `.WAV`/`.MP3` dotfiles) like `.wav`/`.mp3`, writing `Friend.WAV` and `Friend.mp3` (and `Friend.wav`/`Friend.MP3`), matching source-extension handling and Windows/macOS file naming. Test `uppercase_wav_and_mp3_out_names_swap_the_other_extension` (`crates/gk-cli/tests/output_name.rs`); README and `docs/language.md` say so.

- **An over-dense `pat` refusal no longer advises changes that make it worse:** `gk -e 'pat x cyc 0.00001'` said `more than 65536 slots over this source (a shorter cyc or a longer pattern)`, but a shorter cycle and a longer pattern both add slots; the note now says `a longer cyc or a shorter pattern`. Assertion in `a_pat_too_dense_for_the_source_is_refused_with_a_note` (`crates/gk-lang/src/lib.rs`).

- **`gk repl` with no positionals names the missing SOURCE and OUTDIR, and keeps `--play` in its hint:** `gk repl` and `gk repl --play` printed only the bare usage line; they now say `gk repl is missing SOURCE and OUTDIR: ... gk repl SOURCE OUTDIR` / `gk repl --play is missing SOURCE and OUTDIR: ... gk repl --play SOURCE OUTDIR`. Test `repl_without_arguments_names_source_and_outdir_and_keeps_play` (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` says so.

- **A script passed as SOURCE to `gk lib` or `gk repl` is recognised by parsing, and `.gk` files are refused as sources too:** the script-as-source check now classifies a word with `gk_lang::parse` (so a source filename with spaces, `gk "my song.wav" out.wav`, stays a source path and `gk lib "pat benatar" out.wav` still searches), while a `.gk` file passed as SOURCE to `gk lib` or `gk repl` (including a small parseable text file) is refused with the `gk run 'FILE' SOURCE OUT.wav` / `OUTDIR/out.wav` hint instead of being read as audio. Test `a_script_passed_as_source_is_refused_before_any_search` (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` says so.

- **`gk -e` and `gk run` name a missing SOURCE or OUT instead of printing bare usage:** `gk -e 'grid 2'`, `gk -e 'grid 2' song.wav`, `gk run script.gk` and `gk run script.gk song.wav` printed only their usage line. Each now exits 2 before resolving SOURCE and says `gk -e 'grid 2' is missing SOURCE and OUT.wav: ...` / `gk -e 'grid 2' SOURCE is missing OUT.wav: ...` (likewise `gk run script.gk ...`), showing the finished command with the typed script/file and source; a bare `gk -e`/`gk run` keeps its usage line. Test `a_script_or_file_without_source_or_out_names_what_is_missing` (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` says so.

- **A script passed as SOURCE to `gk lib` or `gk repl` is refused instead of searched on YouTube:** `gk lib 'grid 2' out.wav` and `gk repl 'grid 2' takes` treated the quoted script as a search query, printed `Searching YouTube for “grid 2”…`, and started a search/download. Both now refuse with exit 2 before resolving SOURCE, name the command shape and the script, and show `gk -e 'grid 2' SOURCE out.wav` (or the given second argument as OUT); the one-positional `gk lib 'grid 2'` and `gk repl 'grid 2'` now say OUT.wav/OUTDIR is missing with the same hint instead of printing bare usage. Detection uses `gk_lang::parse`, so a valid script statement or pipeline is caught while search text (`Mr. Brightside`, `pat benatar`, `grid of thrones`) still searches and an existing file named `grid` stays a source path. Unit test `a_script_source_is_recognised_but_search_text_and_existing_paths_are_not` (`crates/gk-cli/src/lang.rs`) and integration test `a_script_passed_as_source_is_refused_before_any_search` (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` says so.

- **A single SOURCE to `gk lib` or `gk repl` names the missing OUT/OUTDIR:** `gk lib song.wav` and `gk repl song.wav` printed only the bare usage line. Both now exit 2 before resolving SOURCE, say `gk lib SOURCE is missing OUT.wav` / `gk repl SOURCE is missing OUTDIR`, and show the two-argument command (`gk lib song.wav out.wav`, `gk repl song.wav out`); with no positionals each still prints its usage line. Test `a_single_source_names_the_missing_out_for_lib_and_repl` (`crates/gk-cli/tests/lang_script_errors.rs`); `docs/language.md` says so.

- **A clamped slice note is dropped when a later placement removes an earlier grid note, and glued statements no longer blame a seed or ask for a placement:** `gk -e 'grid 24 | slice 999999999999 | mix "pat tresillo" | pat x | mute 1'` kept `slice is longer than the source ... it plays to the source's end` beside `mute removed every grain`, because `note_grid_replaced` removed the earlier grid overflow note without shifting `clamped_notes` indices (#2817); it now shifts them. And `slice /2 grid 2` (also `slice /2 speed 0.8`, `slice /2 env 40 grid 2`) names the split for the words actually typed (`e.g. 'slice /2 | speed 0.8'`), the refusal says the dropped statement glues two statements instead of asking for a placement, and a prepended `seed 10445` no longer gets a `changes nothing on its own` note (#2816). Tests in `slice_longer_than_the_source_says_so_and_keeps_the_bytes` and `a_malformed_slice_says_so_and_the_slice_stays` (`crates/gk-lang/src/lib.rs`) and `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` (`crates/gk-eval/src/lib.rs`); `docs/language.md` says so.

- **Extra words after OUT are named instead of printing bare usage:** `gk -e 'grid 1' src.wav out.wav extra`, `gk run script.gk src.wav out.wav extra`, `gk repl src.wav takes extra` and `gk lib src.wav out.wav extra` printed only their usage line, leaving the user to guess which word was extra; `gk --record 0.1 -e 'grid 1' out.wav extra` also printed bare record usage, and `gk src.wav out.wav extra` (first word a source, not a script) got the `is missing -e before the script` hint quoting `src.wav`. Each command now reports `unexpected extra word after OUT: 'extra' (gk takes one SOURCE and one OUT; ...)` (or `after OUTDIR` for `gk repl`, and `gk lib takes one SOURCE and one OUT.wav`; `gk --record takes one SCRIPT and one OUT.wav`) with exit 2 before reading the script, opening the OUTDIR or resolving the source; a three-positional plain command only gets the missing `-e` hint when its first word reads as a script (an operator/setting name, or text with spaces or `|`), and `gk 'grid 2' out.wav` names the missing SOURCE instead of calling the script a source; and test `extra_positional_words_are_named_for_plain_and_record_forms` in `crates/gk-cli/tests/lang_script_errors.rs` pins the plain and record cases next to `extra_words_after_out_are_named_with_the_quoting_rule` in `crates/gk-cli/tests/lang_script_errors.rs`; `docs/language.md` says so.

- **A grid only says it replaced a list that is actually there:** `euclid 0 8 | grid 1`, `mix "" | grid 1` and `pat x... | mute 1 | grid 1` printed `'grid 1' (statement 2/3): your pattern was dropped: grid replaces the list placed by statement 1; put grid first`, though the list was already empty (a zero-hit euclid or a mute that removed every grain). The replacement note is now raised by the evaluator when the grid runs, so it appears only when a non-empty non-grid list is really replaced (`pat tresillo | grid 1` names statement 1; `pat tresillo | grid 1 | grid 2` prints it once; `pat tresillo | euclid 0 8 | grid 1` is silent). Assertions in `grid_after_a_placement_replaces_it_and_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Runtime notes number statements as written after a dropped statement, and the slice-after note names the placement whose list plays:** `gk -e 'bogus 3 | grid 1 | slice 250'` printed `'slice 250' (statement 2)` though the slice is statement 3, and every evaluator note (slice, seed, transform-before-placement, stretch, mix prefix) used the surviving-statement index instead of the written one; `grid 2 | pat tresillo | slice 250` said the slice came after `grid` when `pat` had replaced the grid's list. `Stmt` now carries its written 1-based `number`, the evaluator notes use it, and the slice-after note names the current list owner (`grid 2 | pat tresillo | slice 250` -> `pat`, `pat tresillo | grid 2 | slice 250` -> `grid`, mix as the only placement -> `mix`). Test `evaluator_notes_count_dropped_statements_and_slice_names_the_surviving_placement` in `crates/gk-lang/src/lib.rs`; `docs/language.md` says so.

- **A dropped statement inside a `mix` that adds no grains is still named in the refusal:** `gk -e 'mix "bogus 3"' src.wav out.wav` and `gk -e 'slice 250 | mix "bad"' src.wav out.wav` printed only `the script placed no grains: 'mix "bogus 3"' added no grains; nothing written`, losing the inner unknown-operator note that explains why. The no-grain pre-check (`gk_eval::placement_error_for_seconds`) now evaluates the script even when it cannot place, so inner mix notes print first like top-level dropped statements (the refusal text itself is unchanged); test assertion in `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` (`crates/gk-eval/src/lib.rs`); `docs/language.md` says so.

- **A folder-style OUT ending in `..` resolves to the folder it names instead of writing `...wav`:** `gk -e 'grid 2' src.wav newdir/..` created a stray `newdir/` folder and wrote hidden-looking `newdir/...wav` and `newdir/...mp3` because the extensions were appended to the literal `..` component. `output_paths` now resolves trailing `..` steps lexically before choosing names: `newdir/..` names the existing folder `.`, so it writes `out.wav`/`out.mp3` inside it without creating `newdir/` (and `newdir/sub/..` with missing `newdir` gets the stem `newdir.wav`, like `newdir/`); test `trailing_dotdot_out_resolves_to_the_folder_it_names` in `crates/gk-cli/tests/output_name.rs`; `docs/language.md` says so.
- **Output paths that cannot be written are refused before SOURCE is resolved:** `gk -e 'grid 2' https://… out.wav` with a file where the output folder must be, a directory at `out.mp3`, or a read-only output folder resolved the source (starting a YouTube download or search) and rendered the whole mix before the write failed with exit 3; `gk --record 0.1 -e 'grid 2' blocked/out.wav` opened the mic and kept a take first. `preflight_out` now checks the output folder's nearest existing ancestor for a file or broken symlink, an existing directory at either target, and writability before reading the script and resolving SOURCE (or opening the mic), with the same exit 3 messages the write path used (`UNKNOWN: cannot write PATH: ...`); nothing is created. Test `output_write_blockers_are_refused_before_the_source_is_resolved` in `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.

- **An output/grain-log or script collision is refused before SOURCE is resolved:** `gk -e 'grid 2' https://… out.wav --dump-grains out.wav`, the same in `gk lib`, and `gk run script.gk https://… out.wav --dump-grains script.gk` printed `Downloading https://…` and started a YouTube download or search before checking a collision that the paths alone decide. `gk run`/`gk -e` now run `check_script_output_conflicts` before `source::resolve`, and `gk lib` checks `--dump-grains` against its WAV/MP3 output there too, so the refusal is reported with no download, `downloads/` folder or render (test `path_conflicts_are_refused_before_the_source_is_resolved` in `crates/gk-cli/tests/lang_source_overwrite.rs`); `docs/language.md` says so.

- **A script that can place nothing is refused before SOURCE is resolved:** `gk -e '' https://… out.wav`, `gk -e 'bogus 3' https://… out.wav` and `gk run script.gk https://… out.wav` (empty or unplaceable script) printed `Downloading https://…` and started a URL download or YouTube search before the script refusal. `gk_eval::text_only_refusal` now rejects the empty script and scripts without a placement-capable statement (`bogus 3`, `pick random`, `;`, `mix ""`, `euclid 0 8`) with the same notes and message before `source::resolve` in `gk -e`/`gk run`; source-dependent refusals (`mute`, `stretch`, a placement past the source) and `gk --record` behaviour stay as they were. Test `doomed_scripts_are_refused_before_the_source_is_resolved` in `crates/gk-cli/tests/lang_source_overwrite.rs`; `docs/language.md` says so.

- **A doomed `--dump-grains` path is refused before the source is resolved and before the mix renders:** `gk -e 'grid 1 | pat tresillo' missing.wav out.wav --dump-grains dumps/` and `gk lib missing.wav out.wav --dump-grains dumps/` reported `cannot read source missing.wav` first, and with a valid source they resolved and rendered the whole mix before the folder-style refusal. `preflight_grain_log` now runs right after `preflight_out` in `gk -e`/`gk run` (before reading the script/stdin) and in `gk lib` (before `source::resolve`), so a denied grain-log path exits 3 with `cannot write grain log ...` and creates no folder or output; a YouTube search or download no longer runs first. Test `a_doomed_grain_log_is_refused_before_the_source_is_resolved` in `crates/gk-cli/tests/lang_dump_grains.rs`; `docs/language.md` says so.

- **`gk --record` takes a `.gk` file as the script shorthand again:** `gk --record 0.1 foo.gk out.wav` and `gk --record 0.1 -- foo.gk out.wav` printed `foo.gk is a gk script: run it with gk run foo.gk ...` and exited 2 instead of reaching the record branch, which treats a `.gk` positional as the script to run over the take (and refuses a missing script before opening the mic). The `.gk` run hint now skips commands with `--record`. Test `record_takes_a_gk_file_as_the_script_shorthand_before_and_after_double_dash` in `crates/gk-cli/tests/dashdash_paths.rs`; `docs/language.md` says so.

- **Option values that look like flags or `--` are no longer mistaken for help or the option terminator:** `gk -e 'grid 2' src.wav out.wav --dump-grains --help` printed the `-e` usage and `gk --dump-grains --help -e 'grid 2' src.wav out.wav` printed the global help, though `--dump-grains` consumes `--help` as the grain-log PATH; `gk lib src.wav out.wav --dump-grains --help` printed the lib help likewise. `gk --record 1 --record-device -- -e 'grid 2' out.wav` treated the device value `--` as the end of options and returned the record usage; a consumed value `--help`/`--tui`/`--play`/`-e` also triggered the help, TUI, repl-only and misplaced-script scans. The legitimate `gk -e 'grid 2' --dump-grains -- src.wav out.wav` (log path `--`) is pinned in the same test. The pre-scans now skip words consumed as option values, mirroring the parser: the value flags take the next word verbatim (use `--flag=VALUE` when the value starts with `-`). Also `gk -e 'grid 2' --dump-grains -- --low-memory src.wav out.wav` no longer fails with `unknown flag --low-memory`: the script-argument scan keeps a consumed `--` attached to `--dump-grains` instead of treating it as the option terminator. Test `consumed_option_values_are_paths_not_help_or_double_dash` in `crates/gk-cli/tests/dashdash_paths.rs`; `docs/language.md` says so.

- **Hints for a script or dash-prefixed path after `--`:** `gk -- typo.gk a.wav` suggested `gk -e 'grid 2 | pick random' typo.gk a.wav`, treating the gk script as the source audio, and `gk -- -x a.wav out.wav` suggested `gk -e '-x' a.wav out.wav`, which cannot run as printed. The `.gk` run hint now looks at the first positional word (including after `--`) and inserts `--` when the script path starts with `-` (`gk run -- -typo.gk SOURCE OUT.wav`); any other first positional starting with `-` prints the plain usage line. Test `script_hint_after_double_dash_points_at_run_and_dash_paths_get_usage` in `crates/gk-cli/tests/dashdash_paths.rs`; `docs/language.md` says so.

- **`gk --record` does not take `-e`/`run` from after `--` as the command word:** `gk --record 0.1 -- -e 'grid 2' take.wav` treated `-e` as the record command word, opened the mic, recorded a take into `recordings/` and only then failed, even though `--` promises every later word is positional data. With `--` before the first positional, the record branch now matches only the shorthand `SCRIPT OUT` (a three-word `-- -e SCRIPT OUT` is a usage error before the mic); `--record -e SCRIPT OUT` before `--` still works, and the record branch checks `m`/`script` against `-e`/`run` only before `--`. Test `record_does_not_take_a_command_word_from_after_double_dash` in `crates/gk-cli/tests/dashdash_paths.rs`; `docs/language.md` says so.

- **`gk --record -e -` reads the script from stdin like `gk --record run -`:** `printf 'grid 1\n' | gk --record 0.1 -e - take.wav` treated `-` as the inline script, printed `note: '-' (statement 1): unknown operator '-'` and refused with `the script placed no grains` before the mic even though a valid script arrived on stdin. The record branch now checks for the `-` stdin placeholder before the inline-script branch, reads the script before opening the mic (through the shared empty/placement pre-checks), and runs it inline after the take; a bad stdin script still refuses before recording. Added regression test coverage in `crates/gk-cli/tests/lang_flag_position.rs`; `docs/language.md` says so.
- **`grid fill` with no number says it uses the filled two-beat default:** `gk -e 'grid fill' src.wav out.wav` silently used a filled two-beat window while the documented bare-`grid` note only fired for an empty argument list, so the user could not tell the window was 2 beats. Omitting the number (`grid fill`) now prints its own note (`'grid fill' with no number is 'grid 2 fill' ...`), unless a later placement replaces the list; the render is unchanged. Test assertion in `grid_alone_puts_one_beat_grains_at_each_window_start` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.
- **`gk repl` skips a take number occupied by a broken symlink instead of replacing it:** with a dangling `outdir/001.wav`, `exists()` said false so the first line chose `001.wav` and the atomic rename replaced the user's symlink (and `001.mp3` was written beside it). Take numbering now checks `symlink_metadata`, so any existing entry at `NNN.wav`/`NNN.mp3` (including a broken symlink) is skipped like an earlier take and the render goes to `002.wav`/`002.mp3`; the symlink and its target are untouched. Test `a_broken_symlink_at_a_take_number_is_kept_and_the_next_number_is_used` in `crates/gk-cli/tests/lang_repl.rs`; `docs/language.md` says so.
- **A folder-style OUT written with `/.` or `/..` and naming a file or broken symlink is refused instead of replacing it:** `gk -e 'grid 2' src.wav victim.wav/.` normalized the trailing dot away and silently replaced `victim.wav`, and `broken/.` ignored the dangling link and wrote `broken.wav`/`broken.mp3`. `preflight_out` now drops a trailing separator, `/.` or `/..` and refuses when the folder it names is a file or broken symlink (exit 2, `victim.wav is a file, not a folder; remove it or choose another name` or the broken-symlink message) in `gk -e`, `gk run`, `gk lib` and `gk --record`; nothing is written. Tests in `crates/gk-cli/tests/output_name.rs` and `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.
- **`gk repl` refuses an unusable OUTDIR before resolving SOURCE:** `gk repl "search words" outfile` (a file where the folder must be) and `gk repl URL locked` (a read-only folder) searched YouTube and started downloading the take before refusing the OUTDIR. `preflight_outdir` now checks the OUTDIR (existing file, file or broken symlink in the path, unwritable existing folder or nearest ancestor) before `source::resolve`, so the OUTDIR error is reported first with no search, download or `downloads/` folder; a valid OUTDIR is still created after the source reads. Test `repl_refuses_an_unusable_outdir_before_resolving_the_source` in `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.
- **`gk --record` refuses an unwritable or blocked `recordings/` folder before opening the mic:** with an existing read-only `recordings/` directory, `gk --record 0.1 -e 'grid 2' take.wav` printed `● Recording 0.1s…` and tried to start capture before the take write failed; a file named `recordings` failed with a bare `Record failed: File exists (os error 17)`. `preflight_record_dir` now checks the destination folder and its nearest existing ancestor for a file blocker or a writable probe before `record_take` creates anything or prints `● Recording`, exiting 1 with `Record failed: cannot write in ./recordings: permission denied; choose a writable folder` or `Record failed: ./recordings is a file, not a folder; remove it or choose another folder`. Tests `a_read_only_recordings_folder_is_refused_before_recording` and `a_file_named_recordings_is_refused_before_recording` in `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.
- **`gk --record` refuses a grain log in a read-only folder before opening the mic:** `gk --record 0.1 -e 'grid 2' take.wav --dump-grains locked/log.tsv` with an unwritable `locked` passed the structural `preflight_grain_log` check, printed `● Recording 0.1s…` and created `recordings/` before the log write failed. `preflight_grain_log` now probes the nearest existing parent directory for a file and refuses with `UNKNOWN: cannot write grain log locked/log.tsv: permission denied; choose a writable folder`, exit 3, before any recording; `gk -e`/`gk lib` refuse the same path without writing audio. Test `a_grain_log_under_a_read_only_folder_is_refused_before_recording` in `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.
- **A read-only REPL OUTDIR is refused at start instead of failing per line and exiting 0:** `gk repl src.wav locked` with an existing unwritable `locked` passed `create_dir_all`, then printed `UNKNOWN: cannot write locked/001.wav: permission denied` for each script line and exited 0 when the session ended. `gk repl` now probes that OUTDIR accepts a file (create and remove a hidden probe) and refuses it upfront with `cannot write in locked: permission denied; choose a writable folder` and exit 2, before reading any line; a writable folder still renders takes. Test `a_read_only_repl_outdir_is_refused_at_start` in `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.
- **A broken symlink where a folder must be is named, and `gk --record` refuses a grain log under one before recording:** `gk -e 'grid 2' src.wav broken/out.wav`, `--dump-grains broken/log.tsv`, `gk lib` and `gk repl src.wav broken` printed `File exists` without saying why (a symlink to a missing folder fails `create_dir_all` with that errno), and `gk --record 0.1 -e 'grid 2' take.wav --dump-grains broken/log.tsv` opened the mic and recorded a take before failing, because `preflight_grain_log` followed the dangling symlink as a missing path. `first_file_component` now reports a broken symlink as `broken is a broken symlink (it points to missing-folder, which does not exist), not a folder`, `preflight_grain_log` catches it before recording, and `gk repl` exits 2 with the same wording. Tests `a_broken_symlink_where_an_output_folder_must_be_is_named`, `a_grain_log_under_a_broken_symlink_is_refused_before_audio_or_recording` and `a_broken_symlink_as_repl_outdir_is_named` in `crates/gk-cli/tests/missing_out_dir_script.rs`; `docs/language.md` says so.
- **An OUT with a trailing folder separator that names an existing file is refused before writing:** `gk -e 'grid 2' src.wav victim.wav/` and `gk lib src.wav victim.wav/` trimmed the separator to `victim.wav` and silently replaced that existing file (and its MP3 for `.wav/`), although the path names a folder. `preflight_out` now refuses it with exit 2 (`victim.wav is a file, not a folder; remove it or choose another name`) in `gk -e`, `gk run`, `gk lib` and `gk --record` (before a mic is opened), matching `gk repl`; `victim.wav`/`victim.mp3` stay untouched and the missing-folder case `newdir/` still writes `newdir.wav`/`newdir.mp3`. Test `out_trailing_separator_on_an_existing_file_is_refused_before_writing` in `crates/gk-cli/tests/output_name.rs`; `docs/language.md` says so.
- **A folder-style OUT naming a broken symlink is refused instead of writing beside it:** `gk -e 'grid 2' src.wav broken/` (where `broken` points to a missing folder) trimmed the separator, ignored the dangling link and wrote `broken.wav`/`broken.mp3` instead of refusing the folder. `preflight_out` now walks the path with `first_file_component` and refuses with exit 2 (`broken is a broken symlink (it points to missing-folder, which does not exist), not a folder; remove it or choose another name`) in `gk -e`, `gk run`, `gk lib` and `gk --record`; nothing is written. Test `a_broken_symlink_named_as_a_folder_out_is_refused` in `crates/gk-cli/tests/missing_out_dir_script.rs`.
- **Duplicate single-valued flags are refused before recording or writing:** `gk -e 'grid 2' src.wav out.wav --pick 1 --pick 2` silently used the last `--pick` (while `gk lib` refused it), and `gk --record 0.1 --record 0.1 -e 'grid 2' out.wav` or a repeated `--record-device`/`--record-backend` opened the mic and recorded before using the last value. The global parser now refuses `--pick`, `--record`, `--record-device` and `--record-backend` given twice with exit 2 (`--pick given twice`, etc.), matching `--dump-grains` and `gk lib`, before any side effect. Test `duplicate_single_valued_flags_are_refused_before_recording_or_writing` in `crates/gk-cli/tests/lang_flag_position.rs`; `docs/language.md` says so.
- **A folder-style `--dump-grains` path is refused before writing audio:** `gk -e 'grid 1' src.wav keep.wav --dump-grains dumps/` (a missing folder path with a trailing separator) staged its temp log beside the wrong name, wrote and replaced `keep.wav`/`keep.mp3`, and only then failed with `cannot write grain log dumps/: Not a directory`. The grain log is now checked for a trailing folder separator before staging and refused with exit 3 (`it ends with a folder separator, so it names a folder, not a file; write a file path such as dumps/log.tsv`), leaving existing audio untouched and creating no folder. Test `a_folder_style_grain_log_path_is_refused_before_audio_is_written` in `crates/gk-cli/tests/lang_dump_grains.rs`; `docs/language.md` says so.

- **Other folder spellings for `--dump-grains` (`dumps/.`, `dumps/..`, `.`, `..`), an existing directory, and a path under a file are refused before audio, and `gk --record` checks this before opening the mic:** `gk -e 'grid 1' src.wav keep.wav --dump-grains missing/.` wrote and replaced the audio before failing the final rename, and `gk --record 0.1 -e 'grid 2' take.wav --dump-grains dumps/` recorded a take and created `recordings/` before failing the grain-log write. `preflight_grain_log` now rejects these paths with exit 3 before staging (tests `dot_folder_spellings_of_a_grain_log_are_refused_before_audio_is_written` in `lang_dump_grains.rs` and `record_refuses_a_folder_style_grain_log_before_recording` in `lang_flag_position.rs`), and `gk --record` calls it before `record_take`; `docs/language.md` says so.

- **A directory given as SOURCE reads like the other source errors, not like an output write failure:** `gk -e 'grid 1' some_dir out.wav` printed `UNKNOWN: some_dir is a directory, not an audio file...` with exit 2, while README reserves `UNKNOWN:` for exit-3 output write errors; it now prints `cannot read source some_dir: it is a directory, not an audio file; give a file, a YouTube URL or search words` with the same exit 2. Test `a_directory_source_is_refused` in `crates/gk-cli/src/source.rs`.

- **`gk --record` refuses a script, OUT or `--dump-grains` collision before recording:** `gk --record 0.1 run s.wav s.wav`, a `--dump-grains` naming the script, or a `--dump-grains` naming the render's WAV/MP3 used to open the mic, create `recordings/`, record a take and only then fail the `gk run` collision checks. `--record` now calls the shared `check_script_output_conflicts` before `record_take`, so each case exits 2 with `refusing to overwrite the script ...` or `refusing to overwrite the output ...` and writes nothing. Test `record_refuses_script_output_collisions_before_recording` in `crates/gk-cli/tests/lang_flag_position.rs`; `docs/language.md` says so.

- **REPL unknown `:word` suggestions prefer the command being typed over a shorter typo:** `:h` and `:he` used to suggest `:q` (one edit away, but `:q` quits the session) instead of `:help`. The did-you-mean now first matches a known command the input extends (`:quit!`) or starts (`:h`, `:he` → longest such command), and only then falls back to edit distance ≤ 2 with common-prefix tie-breaking (`:qu` → `:q`). Test `an_unknown_colon_command_is_a_repl_error_not_a_script_line` in `crates/gk-cli/tests/lang_repl.rs`; `docs/language.md` says so.

- **`gk lib` prints its degraded-run note on stderr:** `gk lib --clusters 100 src.wav out.wav` printed `note: degraded run: ...` on stdout while the script and lib notes go to stderr; the note now goes to stderr so stdout holds only the `wrote ...` line. Test `a_degraded_lib_run_prints_its_note_on_stderr` in `crates/gk-cli/tests/lib_limits.rs`; `docs/language.md` says so.

- **`gk --record` pre-check uses the requested take length and no longer refuses dense or long-cycle `pat` as "no placement":** `gk --record 1 -e 'pat x cyc 0.0003' take.wav` was refused before the mic with `the script placed no grains: add a placement` although the same script renders 6667 grains on a 1 s clip: `gk_eval::placement_error` always evaluated on a synthetic 10 s source (66667 slots, over the 65536 cap), so a dense placement that fits a short take was rejected. It now sizes the synthetic source from `--record SECONDS` (`placement_error_for_seconds`), keeps the evaluator's notes in the refusal, and treats a slot overflow or a `pat` cycle past the 16384-beat clamp as inconclusive (left to the real run's evaluator note) instead of "add a placement". Tests in `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` (`crates/gk-eval/src/lib.rs`) and `record_pre_check_uses_the_requested_length_for_dense_pat` (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.

- **`gk repl` reads classic-Mac (lone CR) line endings as line ends:** a CR-only session (`printf 'grid 2\r:q\rgrid 1\r' | gk repl src.wav out`) was read as one chunk by `read_until(b'\n')`, so `:q` reached the evaluator as the unknown operator `':q'` and the session rendered a second take instead of quitting. The REPL now reads records ending at LF or CR (CRLF works as before, with the LF skipped as an empty line), so `:q`, `:stop`, `:help` and script lines work per classic-Mac line; test `classic_mac_cr_line_endings_separate_repl_lines` in `crates/gk-cli/tests/lang_repl.rs`; `docs/language.md` says so.

- **`--list-inputs` works with `gk lib` and names its inline-value error:** `gk --list-inputs lib src.wav out.wav`, `gk lib --list-inputs` and `gk --list-inputs=1 lib` went through the lib flag parser, which did not know the global flag: the first two printed `unknown flag --list-inputs` and exited 2 instead of listing capture sources and exiting, and the inline form printed `unknown flag --list-inputs=1` instead of `--list-inputs takes no value`. `gk lib` now accepts `--list-inputs` in any position (with or without SOURCE/OUT, still validating the other lib flags first) and exits through the same listing as the other command forms, before resolving a source or writing output; `--list-inputs=1` gives the documented `--list-inputs takes no value`. Test `list_inputs_works_in_lib_and_refuses_an_inline_value` in `crates/gk-cli/tests/lang_flag_position.rs`; `docs/language.md` says so.

- **`gk --record` no longer refuses a sparse pattern whose first hit lands after 10 s:** `gk --record -e 'pat ....x cyc 30' take.wav` (also `pat ...x cyc 100`, or a `mix "pat ....x cyc 30"` layer) said `the script placed no grains: ...` and exited 2 before opening the mic, although the same script on a 2-minute source places 12 grains (`pat ...x cyc 100`, 3 grains): `gk_eval::placement_error` evaluated the pre-check only on a synthetic 10 s source (20 beats at 500 ms). It now looks one full cycle of the longest `pat` ahead (capped at 16384 beats, over two hours at 500 ms, past the one-hour recording limit and well under the 65536-grain cap); a `mute` that still removes every grain is still refused (`pat x cyc 30 | mute 1`). `gk_lang::max_pat_cycle_beats` walks `mix` layers too; assertions in `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` in `crates/gk-eval/src/lib.rs`; `docs/language.md` says so.

- **A non-UTF-8 line in `gk repl` is dropped with a note instead of ending the session silently:** `printf 'grid 2 \xff\ngrid 2\n' | gk repl src.wav out` used to exit 0 with no output, dropping the remaining lines after the invalid byte. The REPL now reads raw lines with `read_until`, prints `note: that line is not valid UTF-8; dropped (a script line must be UTF-8 text)` and keeps going, so the next line renders as `001.wav`; an I/O read error is reported and ends the session. Test `a_line_that_is_not_utf8_is_dropped_and_the_session_goes_on` in `crates/gk-cli/tests/lang_repl.rs`; `docs/language.md` says so.

- **`gk --record` refuses a script whose `mute` removes every grain before opening the mic:** `gk --record 0.1 -e 'pat x... | mute 1' take.wav` passed the placement pre-check (the placement parses), printed `● Recording 0.1s…`, created `recordings/` and recorded a take before failing with `mute removed every grain: nothing to write`. `gk_eval::placement_error` now evaluates the parsed script on a synthetic 500 ms beat and 10 s source; when it places nothing, the pre-check refuses with exit 2 and the same line the evaluator prints (`mute removed every grain: nothing to write`, or the existing `the script placed no grains: ...`). The `mute`-stripped check is shared with `run_script_window` (`mute_removed_everything`). Tests in `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` (`crates/gk-eval/src/lib.rs`) and `record_refuses_empty_out_dump_and_script_before_recording` (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.

- **`gk lib` refuses a slice shorter than one frame instead of writing empty audio:** on a low-sample-rate source (`gk lib rate400.wav out.wav --slice 1ms` or `gk lib rate1.wav out.wav`), the grain slot rounded to 0 frames and the run exited 0 after writing a 0-frame WAV and an MP3 with no audio. `lib_cmd::run` now checks the slot frame count after the slice clamp and refuses with exit 2 (`--slice 1ms is 1 ms, shorter than one frame at 400 Hz (2.5 ms); use a larger slice`) before planning or writing anything. Test `a_slice_shorter_than_one_frame_at_a_low_rate_is_refused_instead_of_writing_empty_audio` in `crates/gk-cli/tests/lib_limits.rs`.

- **`gk --record` refuses a take longer than one hour before spawning a recorder:** `--record 1e12` used to pass the overflow check (`Duration::try_from_secs_f64` accepts up to ~1.8e19 s) and open `pw-record` for a million years; `parse_seconds` and `gk_capture::record_take` now cap at `MAX_RECORD_SECONDS = 3600`, exiting 2 with `--record takes at most 3600 seconds (one hour), not "1e12"` (and `record length ... is too long (at most 3600 seconds)` from the capture crate) before a take directory or recorder is created. Tests `record_rejects_non_positive_or_non_finite_seconds` (new `absurd` case) in `crates/gk-cli/tests/lang_flag_position.rs` and `record_take_rejects_invalid_seconds_without_spawning` in `crates/gk-capture/src/lib.rs`.

- **Bad `grid` and `euclid` arguments name the offending word and suggest one working rewrite:** notes used to restate the grammar without saying what was wrong (`euclid takes hits and steps as two whole numbers ... (euclid 3 8)` for `euclid 3` or `euclid 3 99999999`; `grid takes a whole number of beats above 0` for `grid two`). `euclid` notes now say how many numbers were written (`euclid needs 2 numbers, hits and steps (you wrote 1 number); try euclid 3 8`), which of `hits`/`steps` is not a whole number or is out of range with the value written and a valid rewrite (`euclid steps must be between 1 and 1024 (you wrote 99999999); try euclid 3 1024`; `euclid hits must be between 0 and 8 (you wrote 9); try euclid 8 8`). `grid` notes quote the refused word and recognise spelled-out number words one to twenty and tens to ninety (`grid two` → `grid needs a whole number of beats, not the word 'two' (write grid 2)`), and name zero/negative values and extra words. Helpers `euclid_argument_note` and `grid_argument_note` with test `bad_euclid_and_grid_arguments_name_the_word_and_one_fix` in `crates/gk-lang/src/lib.rs`; `docs/language.md` says so.

- **An OUT named `.wav` or `.mp3` keeps that name and gets its partner:** `gk -e 'grid 2' src.wav .wav` wrote `.wav.wav` and `.wav.mp3` because Rust's `Path::extension` treats a bare dotfile as having no extension, though README and docs/language.md say an OUT ending in `.wav`/`.mp3` keeps that name and swaps the other extension. `output_paths` now maps OUT `.wav` to `.wav` + `.mp3` (and `.mp3` to `.wav` + `.mp3`) directly. Test `dotfile_wav_and_mp3_out_names_keep_their_name_and_swap_the_other` in `crates/gk-cli/tests/output_name.rs`.

- **`gk --record` pre-check no longer counts a `slice` after an empty placement:** `gk --record 0.1 -e 'euclid 0 8 | slice 200' out.wav` and `mix "" | slice 200` passed the placement pre-check because the `slice` looked placeable, recorded a whole take and then failed with `the script placed no grains` since the evaluator's implicit fill applies only when no placement statement survives. `gk_lang::can_place` now mirrors that rule: a `slice` counts only with no surviving placement statement, and empty placements still block it. Assertions in `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` (`crates/gk-eval/src/lib.rs`); `docs/language.md` says so.

- **`gk --record` refuses an empty `mix` layer and a zero-hit `euclid` before opening the mic:** `gk --record 0.1 -e 'mix ""' take.wav`, `mix "bogus 1"` and `euclid 0 8` passed the placement pre-check because any surviving `mix` or `euclid` statement was accepted, then printed `● Recording 0.1s…` and created `recordings/` before failing after the take. The pre-check now asks `gk_lang::can_place`: `euclid` counts only with hits > 0 and a `mix` only when its inner script can place (a placement or positive-hit `euclid`; a slice-only quote adds nothing), so these refuse with exit 2 and the same `the script placed no grains: ...` line the evaluator prints (`'euclid 0 8' has 0 hits ...` / `'mix ""' added no grains ...`) before `record_take`. `mix "grid 1"` and `mix "slice 200"` still record and render. Tests `placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes` (`crates/gk-eval/src/lib.rs`) and `record_refuses_empty_out_dump_and_script_before_recording` (`crates/gk-cli/tests/lang_flag_position.rs`); README and `docs/language.md` say so.

- **`gk --record` refuses a script that places nothing before opening the mic:** `gk --record 0.1 -e 'bogus 3' take.wav` (also `pick random`, `;`, and `run -` with such a script on stdin) printed `● Recording 0.1s…`, created `recordings/` and only failed after the take because the script can place no grain. The record branch now parses the checked script first and, when no surviving statement is a placement (`grid`, `euclid`, `pat`, `poly`, `mix`) or a `slice` (which with no placement fills an implicit two-beat grid), prints the parse notes and `the script placed no grains: add a placement (grid, euclid, pat, poly, ...); nothing written` with exit 2 before `record_take`. A dropped statement beside a placement is still noted by the evaluator after the take. `gk_eval::placement_error` and its unit test in `crates/gk-eval/src/lib.rs`; test cases in `record_refuses_empty_out_dump_and_script_before_recording` (`crates/gk-cli/tests/lang_flag_position.rs`); README and `docs/language.md` say so.

- **`gk --record` with a missing OUT no longer opens the microphone:** `gk --record -e 'grid 1'` (no OUT) parsed `-e` as the script text and `'grid 1'` as the output name, printed `● Recording 10s…`, created `recordings/` and would have rendered `grid 1.wav`; `gk --record run tresillo.gk` did the same with `run`. The `--record` shorthand script now refuses `-e` and `run` as a script, so a missing OUT prints `usage: gk --record [SECONDS] -e 'SCRIPT' OUT.wav` and exits 2 before touching the mic, while `gk --record 'grid 1' out.wav` still works. Test `record_missing_out_or_script_is_refused_before_recording` in `crates/gk-cli/tests/lang_flag_position.rs`; README and `docs/language.md` say so.

- **A bare `grid` replaced by a later placement says it had no effect:** `gk -e 'grid | pat tresillo'` printed the bare-grid note advising `write 'grid 1' for one grain per beat` even though the later `pat` replaced the grid's list, so rewriting to `grid 1` produced the same bytes. A later `grid`, `euclid`, `poly` or `pat` that replaces the list now rewrites the note to `'grid' with no number is 'grid 2' (two beats per window); a later pat replaces its list, so this grid has no effect` (and drops any prior long-window note); a dropped later pattern leaves the original advice. Test assertions in `a_grid_window_longer_than_the_source_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.

- **Removed front ends named after leading global options:** `gk --low-memory cut` and `gk --pick 2 amc` fell through to `usage: gk ...` instead of naming the removed cutter/`amc` command, because only the first raw word was checked for `cut` and only an exact command-word `amc` was checked without `cut`. Both checks now use the command word (`cut` or `amc`) before `--`, so the removal message prints after global options too, while `cut`/`amc` as a source, output, script or grain-log path stays an ordinary path and `gk -- cut ...` stays a path. Test extended in `crates/gk-cli/tests/amc_word_paths.rs`.

- **A leading single-dash unknown flag (`gk -x`, `gk -x -e ...`) is refused with `unknown flag -x`:** the `gk -e`, `gk run`, `gk repl` and `gk lib` parsers refused a stray `-x`, but a `-x` before the command word was silently skipped by the top-level flag parser, so `gk -x -e 'grid 2' src out` fell through to the wrong "missing -e" hint and `gk -x lib ...` was only caught by the lib parser. The top-level parser now refuses any single-dash word besides `-` and `-e` (`unknown flag -x`, exit 2), and the positional walk skips it so the command dispatch (help, mode and path hints) sees the real command word; `gk -e ... -- -x` still passes `-x` as a path. Test `leading_single_dash_unknown_flags_are_refused_with_the_script_hint` in `crates/gk-cli/tests/lang_flag_position.rs`.

- **No-value flags refuse an inline value, and `--play` is refused outside `gk repl`:** `--low-memory=1` was silently accepted as `--low-memory` in `gk -e`, `gk run`, `gk repl` and `gk lib` (and `--list-inputs=1` listed capture inputs instead of failing), while `--play=1 -e` reached the script parser as `unknown flag --play=1`; `--low-memory=1`, `--play=1` and `--list-inputs=1` now exit 2 with `<flag> takes no value` before resolving a source or writing output. `--play` with `gk -e`, `gk run` or `gk lib` (before or after the command word) now says `--play only applies to gk repl` instead of `unknown flag --play` or being silently ignored by `--record`; `gk repl --play` and `gk --play repl` are unchanged. Test `boolean_flags_refuse_inline_values_and_play_only_applies_to_repl` in `crates/gk-cli/tests/lang_flag_position.rs`; `docs/language.md` says so.

- **A single-dash unknown flag (`-x`) is refused instead of searched as a source or taken as a path:** `gk -e 'grid 2' -x out.wav` and `gk repl -x out` passed `-x` as SOURCE and queried YouTube for it (`Searching YouTube for “-x”…`), while `gk lib -x out.wav` refused it. `gk -e`, `gk run` and `gk repl` now refuse any unknown word starting with `-` before `--` (except `-`, the stdin script placeholder) with `unknown flag -x` and exit 2, matching their `--bogus` refusal and `gk lib`; after `--` a `-x` source, OUT or OUTDIR is still a literal path. Tests `unknown_flag_before_source_is_rejected` (`crates/gk-cli/tests/lang_script_errors.rs`) and `an_unknown_flag_is_rejected_before_the_source_is_read` (`crates/gk-cli/tests/lang_repl.rs`); `docs/language.md` says so.

- **`gk -e --help`, `gk run --help`, `gk repl --help` and `gk lib --help` print their own usage even with global options present:** the command-specific help branches in `lang::run`/`lang::repl` were unreachable because the top-level help scan ran first, so all three printed the global help, unlike `gk lib --help` which kept its own. The first fix only recognized a help word directly after the command word, so `gk repl --play --help` and `gk -e --low-memory --help` still printed the global help, `gk --play repl --help` exited 2 with `unknown flag --help`, and `gk --low-memory lib --help` / `gk lib --low-memory --help` also exited 2 with `unknown flag --help` because the lib check looked only at the first word. Any `-h`/`--help` before `--` after the command word now reaches that command's usage (global help still wins when `-h`/`--help` precedes the command word, `--record` keeps global help, and `gk lib -- --help` stays a literal path); tests `script_command_help_after_the_command_word_names_that_command` and `leading_help_wins_over_command_dispatch_but_lib_help_stays_lib` in `crates/gk-cli/tests/lang_flag_position.rs`.

- **A leading `--help`/`-h` prints global help before command dispatch:** `gk --help lib` printed the `gk lib` usage instead of the top-level help (`gk -h lib` already printed the top-level help), `gk --help some.gk` exited 2 with the "run it with gk run ..." hint, and `gk --help amc` / `gk --help cut` named the removed front ends; a `--help` before the command word now exits 0 with the top-level help for a non-command word (a known command gets its own usage, see `gk --help COMMAND` above), while a flag after the command word keeps its command meaning (`gk lib --help` still prints the `gk lib` usage, and `gk --tui` alone still names its removal). Test `leading_help_prints_the_named_command_usage_and_global_help_otherwise` in `crates/gk-cli/tests/lang_flag_position.rs`.

- **An over-unity `gain` or an extreme dB accent no longer clips or overflows f32 before export normalization:** `gk -e 'grid 1 | gain 2'` (or `gain 10`, `gain 1e30`) pushed the f32 mix past full scale, and the export's int16 clip before loudness normalization distorted the waveform (`gain 2` did not match `gain 1`); gains above f32 range (`gain 1e300`) overflowed to garbage, and a huge finite accent (`pat x acc 1000`) did the same. `gk-eval` now divides every grain's accent*gain factor, default-gain grains included, by one common scale (the largest factor in the list) when a `gain` makes it exceed 1.0, or any factor rises above f32 or falls below 1e-30 (subnormal factors included), and does the division in log10 space when the largest dB accent overflows even `f64::powf` (`acc 10000`): exports are loudness-normalized, which is scale-invariant, so relative balance is unchanged, a `gain` on the only layer is undone by normalization, and extreme finite gains and accents stay finite and audible instead of clipping to a square wave or vanishing. Scripts with no `gain` and ordinary dB accents keep exact samples. Tests `an_over_unity_gain_is_rescaled_so_it_does_not_clip_before_normalisation`, `an_extreme_gain_is_scaled_instead_of_overflowing_f32`, `an_extreme_accent_is_rescaled_instead_of_overflowing_f32` and `a_default_gain_grain_is_scaled_by_the_render_scale_too` in `crates/gk-eval/src/lib.rs`, and `over_unity_and_extreme_gains_leave_the_normalised_waveform_alone` in `crates/gk-cli/tests/gain_undone.rs`; `docs/language.md` `gain` and `acc` say so.

- **Classic-Mac (lone CR) line endings separate statements:** a script file or stdin script (`gk run -`, `gk -e -`) using CR-only line endings was read as one statement by `str::lines`, so `grid 1\rpat tresillo\r` failed with `grid takes a whole number of beats above 0` and a `#` comment swallowed the rest of the file; CRLF worked. `split_statements` and `parse` now normalize CRLF and lone CR to LF, matching LF scripts and keeping line numbers in file notes. Test `cr_and_crlf_line_endings_separate_statements_and_end_comments` in `crates/gk-lang/src/lib.rs`; `docs/language.md` says so.

- **A `pat` cycle much longer than the source keeps its first hit, and an overflowing cycle names the cycle:** `gk -e 'pat x cyc 1e290'` used to say `the script placed no grains: ... put no hits inside this 8000 ms source; nothing written` because the slot count subtracted an absolute `1e-9` from a ratio around `1e-289`, erasing the slot at 0 ms; the epsilon is now relative, so it writes 1 grain. A cycle so long that `cyc * beat` overflows `f64` (`pat x cyc 1e306`) printed the false `more than 65536 slots` note and kept the earlier list; it now says `the cycle is too long to represent at this tempo` and keeps the list. Tests `a_slot_longer_than_the_source_still_places_its_first_hit` in `crates/gk-lang/src/quantize.rs` and `a_cycle_longer_than_the_source_keeps_its_hit_and_an_unrepresentable_one_says_so` in `crates/gk-lang/src/lib.rs`; docs/language.md `pat` says so.

- **A source with no beat interval no longer claims a 65536-slot overflow:** a 0.1 s source (`gk -e 'pat tresillo'` or `gk -e 'grid 1 fill' short.wav out.wav`) printed `more than 65536 slots over this source` / `filled grid exceeds 65536 grains` before the real refusal `no beat was found in a 0.1 s source; nothing written`; those notes now print only when a beat interval exists and the placement really exceeds the cap. Test `a_short_source_with_no_beat_does_not_claim_a_slot_overflow` in `crates/gk-lang/src/lib.rs`.

- **`gk lib` accepts `--pick` and `--low-memory` in any position:** `gk lib "artist - track" out.wav --pick 2` was refused as an unknown flag, and a leading `gk --pick 2 lib ...` was parsed by the global scanner and then silently dropped, so search sources always used result 1; `gk lib ... --low-memory` was also refused although the top-level help lists it as accepted for compatibility. `lib` now parses both flags itself in either position (validating `--pick` like `-e`/`run`/`repl`) and passes the pick to source resolution; `--low-memory` is a no-op. Test `lib_accepts_global_pick_and_low_memory_in_any_position` in `crates/gk-cli/tests/lang_flag_position.rs`; `docs/language.md` says so.

- **`--pick` below 1 is refused at flag parsing:** `--pick 0`, `--pick=-1` and `--pick abc` used to pass parsing and fail later during source resolution; the global option now exits 2 with `--pick must be >= 1, not 0` (or `--pick takes a number, not "abc"`) before reading the source or writing output. Test `pick_rejects_non_positive_values_and_names_the_number_error` in `crates/gk-cli/tests/lang_flag_position.rs` (c02cf26).

- **`--` ends options in every gk form:** a source, output, OUTDIR or script whose name starts with `--` could not be passed before (`gk -e 'grid 2' -- --song.wav --out.wav` failed with `unknown flag --`). `gk -e`, `gk run`, `gk repl` and `gk lib` now stop option parsing at `--` and take every later word as a positional path, while an unknown `--flag` before `--` is still refused with exit 2. Test `dash_prefixed_source_and_output_work_after_double_dash` in `crates/gk-cli/tests/dashdash_paths.rs`; README and docs/language.md say so. The pre-parse scans for `-h`/`--help`, `--tui` and a stray `-e` also stop at `--`, so `gk -e 'grid 2' -- --help out.wav` reads `--help` as SOURCE instead of printing help and an OUTDIR named `-e` works in `gk repl`; test `dash_prefixed_source_named_like_flags_is_data_after_double_dash` in the same file. `gk lib` still scanned every word for `-h`/`--help` before parsing, so `gk lib -- src.wav --help` printed help instead of writing `--help.wav`/`--help.mp3`; help is now only the first word, like `-e`/`run`/`repl`.

- **A REPL take number that names the source is skipped instead of dropping the line:** with the source inside OUTDIR named `002.wav`, `gk repl OUT/002.wav OUT` rendered the first line as `001.wav`, then refused the second line with `refusing to overwrite the source ...` and dropped it (the next line jumped to `003.wav`). The take loop now skips any number whose WAV or MP3 path exists or is the source, so the line renders as `003.wav` and the source is untouched. Test `a_take_number_that_names_the_source_skips_to_the_next_free_number` in `crates/gk-cli/tests/lang_repl.rs`; README and docs/language.md say so.

- **An OUT trailing slash and `gk --record` argument checks:** `gk -e 'grid 2' src.wav newdir/` (missing `newdir`) wrote hidden `newdir/.wav` and `newdir/.mp3` after `fb72975`; `output_paths` now trims trailing separators before appending extensions, so it writes `newdir.wav` and `newdir.mp3` again (an existing folder still gets `out.wav`/`out.mp3` inside it). `gk --record 0.1 -e 'grid 2' ""` used to print `● Recording`, create `recordings/` and only then reject the empty OUT; the record branch now refuses an empty OUT, an empty `--dump-grains` path and an empty script (inline, comments-only, `run -` on empty stdin, or a script file) with exit 2 before opening the mic. Tests `missing_out_with_trailing_separator_writes_stem_not_hidden_files` in `crates/gk-cli/tests/output_name.rs` and `record_refuses_empty_out_dump_and_script_before_recording` in `crates/gk-cli/tests/lang_flag_position.rs`.

- **An empty SOURCE, OUT, OUTDIR or `--dump-grains` path is refused instead of writing hidden files:** `gk -e 'grid 1' song.wav ""` and `gk lib song.wav ""` wrote `.wav` and `.mp3` in the current folder (the empty name plus the appended extension) and exited 0; `gk repl song.wav ""` wrote `001.wav` in the current folder; `--dump-grains ""` accepted an empty path and failed only at the final rename with exit 3 after the audio had been written; an empty SOURCE searched YouTube for `""`. Each command now exits 2 with `SOURCE is empty: ...`, `OUT is empty: ...`, `OUTDIR is empty: ...` or `--dump-grains needs a PATH` before resolving, analysing or writing. Test `empty_out_dump_and_outdir_are_refused_without_writing` in `crates/gk-cli/tests/output_name.rs`; README and docs/language.md say so.

- **An OUT with a dotted name gets both extensions appended:** `gk -e 'grid 2' song.mp3 notes.txt` used to replace the extension and write `notes.wav`/`notes.mp3`, though README and docs/language.md promise `notes.txt.wav` and `notes.txt.mp3` ("any other name gets both extensions"). `output_paths` now appends both extensions for any name not ending in `.wav`/`.mp3`, keeps an existing folder's `out.wav`/`out.mp3` inside it, and still swaps the extension for `friend.mp3`; `gk lib` shares the helper. Test `crates/gk-cli/tests/output_name.rs`.

- **A path named `amc` is not the removed `amc` command:** `gk run amc song.wav out.wav` (a script file named `amc`), `gk -e 'grid 1' song.wav amc` or `--dump-grains amc` printed `the amc command line was removed` and exited 2 because any argument equal to `amc` triggered the removal message. The check now applies only when `amc` is the command word, so a script, output or grain log named `amc` renders normally while `gk amc ...` still names its replacement. Test `crates/gk-cli/tests/amc_word_paths.rs`.

- **`pick onset` inside a `mix` layer moves its grains:** `gk -e 'mix "pat tresillo | pick onset"' song.mp3 out.wav` used to leave the layer's grains at their own source times because onset detection ran only when the outer script had `pick onset`; the CLI now detects onsets for any quoted `mix` layer that asks (`gk_lang::needs_onsets`), so the mix layer is re-sourced like a top-level `pick onset`. Test `pick_onset_inside_a_mix_layer_moves_the_grains` in `crates/gk-cli/tests/lang_pick_onset.rs`.

- **An extreme `stretch` factor is named in scientific notation:** the pile-up note for `stretch 1e300` printed a 301-digit integer; factors `>= 1e12` or `< 1e-9` now print compactly (`stretch 1e300`). Assertion in `a_stretch_that_piles_grains_at_zero_says_so` (`crates/gk-lang/src/lib.rs`); `docs/language.md` `stretch` says so.

- **A script `speed` too large to leave any grain refuses instead of writing silence:** `gk -e 'grid 2 | speed 1e300'` (or `speed 1000000`) kept exit 0, printed `wrote ... (12 grains ...)`, and wrote a peak-0 WAV and MP3 because every stretched grain rounded to 0 frames and was skipped. The render now exits 2 with `speed is too large: every grain would round to 0 frames at R Hz (the first plays N input frames); use a smaller speed` and writes nothing, matching `gk lib --speed 1e300`; docs/language.md says so. Test `a_speed_that_rounds_every_grain_to_zero_is_refused_not_written_as_silence` in `crates/gk-cli/tests/lang_script_errors.rs`.

- **RF64 WAV files now render:** a WAV with an `RF64` header and `ds64` chunk (ffmpeg's `-rf64 always` output and large files over 4 GiB) used to exit 2 with `not a readable WAV (its content is not WAV audio, or it is truncated or damaged; the header or audio data is incomplete)`; the chunk-walk fallback now reads the 64-bit `data` size from `ds64` and the render matches the same audio as a RIFF WAV byte for byte. Unit test `rf64_wav_takes_its_data_size_from_ds64` in `crates/gk-audio/src/lib.rs`; README and docs/language.md list RF64.

- **8-bit G.711 A-law and μ-law WAV files now render:** `gk -e 'grid 2' voice.wav out.wav` (a WAV with format tag 6 or 7, as telephone recordings and old tools write) used to exit 2 with `not a readable WAV (truncated or damaged; the header or audio data is incomplete)`; the chunk-walk fallback now expands both to 16-bit PCM with the exact ITU tables ffmpeg decodes (all 256 codes checked), matching the Python reader. Unit test `eight_bit_g711_alaw_and_mulaw_wavs_decode_like_ffmpeg` in `crates/gk-audio/src/lib.rs`; README and docs/language.md list the codecs.

- **MS ADPCM WAV files now render:** a mono or stereo WAV with format tag 0x0002 (Microsoft ADPCM, written by older Windows and audio-editor tools) used to exit 2 with `not a readable WAV (truncated or damaged; the header or audio data is incomplete)`; the chunk-walk fallback now expands blocks to 16-bit PCM with ffmpeg's `adpcm_ms` header, coefficient, nibble and delta arithmetic (mono and stereo files at 8-44.1 kHz and crafted blocks match ffmpeg sample for sample, including a trailing partial block of at least the 7*channels header; a shorter remainder is dropped; more than two channels refused). Unit test `ms_adpcm_wavs_decode_like_ffmpeg` in `crates/gk-audio/src/lib.rs`; README and docs/language.md list the codec.

- **IMA ADPCM WAV files now render:** a WAV with format tag 0x0011 (common in telephony and older audio tools) used to fail the same way; the chunk-walk fallback now expands it to 16-bit PCM with ffmpeg's block and nibble decode (mono and stereo files at 8-48 kHz match ffmpeg's `adpcm_ima_wav` decode sample for sample, including a trailing partial block of at least the 4*channels header with complete 8-sample payload groups and a shorter remainder dropped). Unit test `ima_adpcm_wavs_decode_like_ffmpeg` in `crates/gk-audio/src/lib.rs`; README and docs/language.md list the codec.

- **A WAV below 8 kHz (4 kHz, 100 Hz, …) renders to both files instead of failing MP3 export:** LAME resamples such an input up to its 8 kHz minimum, but the MP3 output buffer was sized for the input's frame count, so `gk -e 'grid 2' low.wav out.wav` exited 3 with `cannot write …/out.mp3: unsupported audio: mp3 encode: flush: BufferTooSmall` and wrote no WAV either. `gk_audio::encode_mp3` now pins the MP3 output rate, sizes buffers on the resampled frame count, and linearly resamples inputs below 16 Hz to 8 kHz (LAME's own resampler gives the MP3 the wrong duration there: 12 Hz 1 s became 1.333 s, 3 Hz 2 s became 5.4 s). The WAV keeps the source rate; at native rates the MP3 bytes are unchanged. Tests `low_sample_rate_input_resamples_up_into_a_sized_buffer` in `crates/gk-audio/src/lib.rs` and `a_low_sample_rate_wav_renders_to_wav_and_mp3` in `crates/gk-cli/tests/source_formats.rs`; README, docs/language.md and docs/rust-port.md seam 1 say so.

- **A WAV header claiming 0 Hz or 0 channels no longer aborts the process:** such a file used to decode, then `gk -e 'grid 2'` divided by the zero rate in `analyse`, turned the duration into an unbounded floor grid and died with `memory allocation of ... bytes failed` (SIGABRT, exit 134) instead of an error. Decoding now refuses it like soundfile (`SF_INFO struct incomplete`) and ffmpeg do: `cannot read source ...: not a readable WAV: the header declares 0 Hz or 0 channels`, exit 2, nothing written. Unit test `zero_rate_wav_is_refused_instead_of_an_absurd_grid` in `crates/gk-audio/src/lib.rs`; CLI test `a_zero_rate_wav_is_refused_with_exit_2_instead_of_an_allocation_abort` in `crates/gk-cli/tests/source_formats.rs`; README and docs/language.md now list 64-bit float WAVs among accepted formats.

- **WAV layouts hound rejected now decode as Python's readers decode them:** a 64-bit float WAV (plain or WAVE_FORMAT_EXTENSIBLE, exported by some tools; previously `not a readable WAV` or `unsupported audio: Float 64-bit WAV`) and 32-bit PCM with an 18- or 40-byte WAVEFORMATEX `fmt ` chunk (previously `not a readable WAV`) now render; float64 becomes the port's f32 precision and the f64 render is byte-identical to the f32 source. The chunk-walk fallback also keeps its earlier odd-chunk and cut-data fixes. Unit tests `odd_chunk_tests` in `crates/gk-audio/src/lib.rs`; docs/rust-port.md seam 1 says so.

- **A `..` path through a missing folder cannot overwrite the source:** `gk -e 'grid 2' d/song.wav missing/../d/song.wav` (and `--dump-grains missing/../d/song.wav`) bypassed the overwrite guard because the parent folder did not exist yet; `create_dir_all` then created `missing`, resolved `..`, and replaced `d/song.wav` with the render. The guard now resolves every path component (existing prefixes canonicalised, symlinks followed, missing suffix handled lexically), so the command exits 2 with `refusing to overwrite the source ...`, creates no folder, and leaves the source bytes untouched. Test `crates/gk-cli/tests/lang_source_overwrite.rs::a_missing_folder_before_dotdot_cannot_launder_an_overwrite`; docs/language.md says so.

- **The browser page's operator cards and explainer match gk:** `grid` was taught as `grid DIV (1 = beats, 2 = halves)` (gk drops `grid DIV`; N is beats per window), `slice` was described as cutting windows instead of setting grain length, `mix` as a second source instead of a layered script, and `stretch` as whole-take timing instead of moving grain start times. The `gain` card was missing and the explainer called a valid `gain 0.5` an unknown operator and dropped it; `gain` now has a card and a plain explanation (and `gain 0` is called dropped). `web/test/operators.test.mjs` checks all 16 operator cards; the Pages workflow now runs the operator-card and examples/explainer node tests as well as the state test.

- **A file sitting where an output or grain-log folder must be says so:** `gk -e 'grid 1' song.wav blocker/out.wav` (and `--dump-grains blocker/log.tsv`, or `gk repl song.wav blocker/takes`) printed `the directory blocker could not be created: File exists`; it now names the blocking path: `blocker is a file, not a folder; remove it or choose another path` (grain log), `UNKNOWN: cannot write blocker/out.wav: blocker is a file, not a folder; remove it or choose another path` (exit 3), or `blocker is a file, not a folder; remove it or choose another folder` (REPL, exit 2). Tests `crates/gk-cli/tests/missing_out_dir_script.rs` (two cases: output and grain log).

- **`gk repl` with an OUTDIR that is a file says what is wrong:** `gk repl SRC some_file` printed `cannot create some_file: File exists (os error 17)`; it now prints `some_file is a file, not a folder; give a folder name or delete the file` (exit 2), and docs/language.md states OUTDIR must be a folder. Test `crates/gk-cli/tests/lang_repl.rs::an_outdir_that_is_a_file_says_so_without_the_os_error_suffix`.

- **A failed second audio move restores both files:** after staging, the MP3 and WAV were moved into place in sequence; on Windows a WAV locked after the MP3 move left a fresh MP3 beside the old or absent WAV. Existing targets are now moved aside first, and a failed backup or second move restores both originals and removes staging files. Unit tests `crates/gk-cli/src/lang.rs` (`a_failed_second_install_restores_both_existing_targets`, `a_failed_backup_restores_the_first_target`, `a_failed_second_install_leaves_an_absent_target_absent`, `a_successful_install_replaces_both_and_cleans_backups`); docs/language.md `gk -e`.

- **A failed MP3 write names the MP3 and leaves no WAV behind:** `gk -e`/`gk run`/`gk lib` wrote the WAV directly before encoding and writing the MP3; when the MP3 path was blocked (for example a directory named `out.mp3`), the error said `cannot write …/out.wav: Is a directory` even though the WAV had been written, leaving a fresh or overwritten WAV on a failed run. Both files are now encoded and staged beside the targets and moved into place only after both succeed, so the error names the failing path (exit 3) and an existing WAV is untouched. Tests `crates/gk-cli/tests/lang_dump_grains.rs::a_failed_mp3_write_names_the_mp3_and_leaves_the_wav_alone`, `::a_failed_audio_write_does_not_replace_an_existing_wav`, and `crates/gk-cli/tests/lib_limits.rs::a_failed_mp3_write_names_the_mp3_and_leaves_no_wav`; docs/language.md says so.

- **`gk --record --record-backend` refuses an unknown or empty name at parse:** `--record 1 --record-backend bogus` used to print `● Recording 1s…`, create `recordings/`, and only then exit 1 with `capture backend "bogus" not found on PATH`; `--record-backend ""` silently fell back to auto-detect. The CLI now exits 2 with `--record-backend takes one of pw-record, parecord, ffmpeg, arecord, not "bogus"` (plus `native` on macOS/Windows) before creating a take directory. Test `crates/gk-cli/tests/lang_flag_position.rs::record_rejects_unknown_or_empty_backend_before_recording`.

- **`gk --record` refuses a zero, negative, non-finite or absurdly large duration at parse:** `--record 0`, `--record -1`, `--record NaN` and `--record inf` used to start a recorder anyway (a negative or zero duration immediately produced a 0.0 s take that was then refused as too short), and a huge value such as `--record 1e300` would panic in `Duration::from_secs_f64` instead of reporting an error. The CLI now exits 2 with `--record takes a positive number of seconds, not ...` (or `--record seconds is too large`) before creating a take directory, and `gk_capture::record_take` rejects invalid or unrepresentable durations rather than panicking. Test `crates/gk-cli/tests/lang_flag_position.rs::record_rejects_non_positive_or_non_finite_seconds`; `--help` says positive.

- **A failed render no longer leaves a `--dump-grains` log behind, and a failed log no longer overwrites existing audio:** `gk lib`/`gk -e`/`gk run` wrote audio first and, when the grain log failed, removed the WAV/MP3 — destroying pre-existing files. The log is now staged beside its target before any audio is written, and the WAV/MP3 are staged and moved into place only after both encodings succeed; a blocked log names the log path and leaves existing audio untouched, and a failed audio write leaves no log and removes the staged log (exit 3). Tests `crates/gk-cli/tests/lib_limits.rs::a_failed_output_write_leaves_no_grain_log_behind`, `::a_failed_grain_log_write_leaves_no_audio_behind`, `lang_dump_grains.rs::a_failed_grain_log_write_does_not_replace_existing_audio`, `::a_failed_audio_write_keeps_an_existing_grain_log`, `::a_failed_audio_write_does_not_replace_an_existing_wav`; docs/language.md `--dump-grains` says so.

- **`gk lib` refuses an empty or sub-millisecond source instead of writing a padded silent grain:** a valid 0-frame WAV, or a source under 0.5 ms (such as 1 frame at 44100 Hz), used to exit 0 and write a 1 ms WAV/MP3 with a misleading `--slice 120 ms is longer than the source (0 ms)` note and a one-row grain log. An empty source now exits 2 with `the source has no audio (0 frames), so there is nothing to mix; nothing written`; a sub-millisecond source exits 2 with `the source is shorter than 0.5 ms (N frames at R Hz), so there is nothing to mix; nothing written`; neither writes output or a grain log, matching the script form's refusal of a 0.0 s source. Tests `crates/gk-cli/tests/lib_limits.rs` (`an_empty_source_is_refused_instead_of_writing_a_padded_silent_grain`, `a_sub_millisecond_source_is_refused_instead_of_writing_a_padded_grain`); docs/language.md `gk lib` says so.

- **`gk lib` rejects fractional/non-finite `--env` and names malformed flag words like the script:** `--env 8.5` was accepted (the script's `env` is a whole number 0-50) and `--env NaN`/`--env 1e400` said only out of range; `--env PCT` now requires a whole number and names a fractional or non-finite word with the script's reason. `--speed`, `--tempo`, `--backwards` and `--seed` now also use the script's wording for non-finite, malformed and out-of-range words (`--speed must be a finite value > 0, got 'NaN'`, `--speed must be above 0, got 0`, `--backwards must be a probability 0..1, got 1.5`, `--seed must be a finite non-negative whole number, got '1e400'`, `--seed is too large, not '...'`). All exit 2 before analysis or render and write nothing. Test `malformed_lib_operator_flags_name_the_reason_like_the_script` (`crates/gk-cli/tests/lib_limits.rs`); docs/language.md `gk lib` says so.

- **`gk lib` rejects a bad `--band` at flag parsing, naming the bad word:** `gk lib SOURCE OUT.wav --band abc def` says `--band frequencies must be numbers, got 'abc' and 'def'` (and `--band 100 abc` names `'abc'`), `--band NaN 1000` / `--band 100 Infinity` say a finite frequency is needed with `'NaN'`/`'Infinity'`, `--band 0 1000` says frequencies must be above 0 Hz, `--band 100 50` says `low < high`, and `--band 100` says it takes two frequencies in Hz with low < high; all exit 2 before analysis or render, matching the script's `band` notes; the script `band 0 3000` still drops the bad statement with a note and keeps the earlier band. Tests `crates/gk-cli/tests/lib_limits.rs`; docs/language.md `gk lib` says so.

- **`gk lib` refuses a `--slice` that is shorter than 1 ms:** `--slice /1000000` used to be silently raised to 1 ms (`.max(1)`), emitting hundreds of 1 ms grains and an enormous sequence on longer sources; it now exits 2 before rendering with `--slice /N is shorter than 1 ms, you wrote /1000000 (try --slice /4); use a larger slice` and writes nothing, matching the script's refusal of a zero-length `slice` (a non-whole `--slice *1e-300` is refused with the script's `needs N as a positive whole number` note). A non-finite form (`--slice /1e309`) says `--slice /N needs N as a positive finite whole number, got '1e309' (try --slice /4)`, and a huge positive all-digit `*N` names the written flag text in its clamp note instead of a saturated `9223372036854775807 ms`. Tests `crates/gk-cli/tests/lib_limits.rs` (`a_tiny_or_non_whole_relative_slice_is_refused_before_rendering`, `a_non_finite_slice_form_names_finiteness_and_huge_forms_keep_the_written_text`); docs/language.md `gk lib` says so.

- **`gk lib` bounds extreme `--slice`, `--speed` and `--tempo` values:** `--slice 999999999999` used to ask for an exabyte buffer and abort the process; a slice longer than the source now clamps to the source's end with a `note:` on stderr, like the script's `slice`. A tiny `--speed` (`0.000001`) or `--tempo` (`1e-300`) now exits 2 with `speed is too small` / `tempo is too small` before `change_tempo` sizes its buffers, using the script's stretch-work and render-frame limits. A huge `--speed` (`1e300`) or `--tempo` (`1e300`) that rounds every grain or the finished mix to 0 frames used to exit 0 and write a silent 0-frame WAV/MP3; it now exits 2 with `speed is too large` / `tempo is too large` before rendering. Test `crates/gk-cli/tests/lib_limits.rs`; docs/language.md `gk lib` says so.

- **A seed before a mix whose inner draw finds no grains names that draw:** `grid 1 | seed 7 | mix "euclid 0 8 | pick random"` said `no later operator uses the seed; put 'pick random' or 'backwards' after it` although the mix's inner `pick random` was there and drew no grains (empty list). The mix layer's seed fate now carries the drawless draw, so the note names it (`the later 'pick random' draws no grains ...`), as for a top-level draw; `mix "pick random | grid 1"` warns the same way because the earlier draw took nothing. Bytes unchanged. Test assertions in `a_seed_after_every_operator_says_it_changes_nothing`; docs/language.md `Evaluation order` says so.

- **A seed used by a mix's inner draw is not shadowed when the layer's grains are muted away:** `grid 1 | seed 7 | mix "grid 1 | backwards 0.5 | mute 1 2 3 4 5 6 7 8"` said seed 7 changes nothing, and with a later `seed 9 | grid 1` said seed 9 replaces it before any operator uses it, although the inner `backwards` really drew from seed 7. A mix whose inner draw runs before any inner seed now counts as using the enclosing seed even when its final list is empty; both scripts stay quiet. Bytes unchanged. Test assertions in `a_seed_after_every_operator_says_it_changes_nothing`; docs/language.md `Evaluation order` and README say so.

- **A seed before a mix whose inner draw finds no grains warns when an inner seed replaces it:** `grid 1 | seed 7 | mix "euclid 0 8 | pick random | seed 9 | grid 1"` kept seed 7 quiet because the inner `pick random` was counted syntactically although it drew nothing; the mix's seed fate now follows the real draw so seed 7 prints `'seed 7' (statement 2): a later seed replaces it before any operator uses it; remove one`. A mix whose inner draw runs still uses the enclosing seed (`grid 1 | seed 7 | mix "grid 1 | pick random | seed 9"` stays quiet). Bytes unchanged. Test assertions in `a_seed_after_every_operator_says_it_changes_nothing`; docs/language.md `Evaluation order` and README say so.

- **A seed before a draw that finds no grains says it changes nothing:** `euclid 0 8 | seed 7 | pick random` and `euclid 0 8 | seed 7 | backwards` kept seed 7 quiet because the draw operator was syntactically present, although an empty list (or a source with no whole ms for `pick random`) takes no draw. The seed now prints `'seed 7' (statement 2): the later 'pick random' draws no grains (the list is empty or the source has no length), so no seed is used; place grains before it`; a draw that actually runs keeps the seed quiet (`grid 1 | seed 7 | pick random`, `grid 1 | seed 7 | backwards`). Bytes unchanged. Test assertions in `a_seed_after_every_operator_says_it_changes_nothing`; docs/language.md `Evaluation order` and README say so.

- **A seed replaced before any draw says it changes nothing:** `grid 1 | seed 7 | seed 9 | pick random` and `grid 1 | seed 7 | mix "grid 1 | seed 9 | pick random"` kept seed 7 quiet although seed 9 replaced it before any operator used it. The shadowed seed now prints `'seed 7' (statement 2): a later seed replaces it before any operator uses it; remove one`; a mix whose inner draw runs before its own seed still uses the enclosing seed and stays quiet (`grid 1 | seed 7 | mix "grid 1 | pick random | seed 9"`). Bytes unchanged. Test assertions in `a_seed_after_every_operator_says_it_changes_nothing`; docs/language.md `Evaluation order` and README say so.

- **A `seed` before an empty or dropped `mix` or a zero-hit `euclid` says it changes nothing:** `grid 1 | seed 7 | mix ""` (also `mix "bogus 3"`, `euclid 0 8`) stayed quiet although no later operator used seed 7, because any syntactic operator after the seed suppressed the note. The seed note is now decided after evaluation and prints when no later operator places grains or is a transform that takes effect (`'seed 7' (statement 2) changes nothing: no later operator uses the seed; put 'pick random' or 'backwards' after it`); a working placement or `pick random`/`backwards`/`mix` that adds grains keeps it quiet. Bytes unchanged. Test assertions in `a_seed_after_every_operator_says_it_changes_nothing`; docs/language.md `Evaluation order` and README say so.

- **A `slice` between two placements no longer warns that it changes nothing:** `grid 1 | slice 100 | grid 2` used to print `'slice 100' (statement 2) comes after grid, so it does not change grid's grains; put slice before grid to change them`, although the slice does shape the later `grid 2` (bytes identical to `slice 100 | grid 2`). The position note now prints only when no later placement places grains; a later `euclid 0 8` or a `mix` whose inner script is dropped or empty consumes nothing and still warns (bytes unchanged in each case). Test assertions in `a_slice_after_a_placement_says_it_changes_nothing`; docs/language.md `grid` and README say so.

- **A `pat` option with no value names the option, and bare `pat` asks for a pattern:** `grid 1 | pat tresillo acc` (also `pat tresillo cyc`, `pat tresillo rot`) used to print only `bad pat option (dropped); check the pat options: ...` with no reason; it now says `bad pat option: 'acc' needs a value (acc K1,K2,...) (dropped); ...` (and `'cyc' needs a value (cyc C)`, `'rot' needs a value (rot N)`). `grid 1 | pat` now says `pat needs a pattern (dropped); use a name like tresillo or a slot string like "x..x" or +2,2,3` instead of only `pattern not understood`. The statements are still dropped and bytes unchanged. Test `a_pat_option_without_a_value_names_the_option_and_bare_pat_needs_a_pattern`; docs/language.md `pat` says so.

- **A `pat` option written without a pattern is named as an ordering mistake:** `grid 1 | pat acc 0,-6` (also `pat cyc 2`, `pat rot 1`) used to be dropped with `pattern not understood ... did you mean 'adi'?` (or `did you mean 'pat cyc | euclid 2'?`). Each now prints `pat options (cyc, rot, acc) need a pattern before them (pat SPEC acc 0,-6)` with that concrete rewrite; bytes are unchanged and the statement is still dropped. Test in `a_glued_operator_after_pat_is_named_instead_of_the_pattern`; docs/language.md `pat` says so.

- **`mirror` and `snap` after a mix-only script say there is no window:** `mix "pat x.x." | mirror` and `mix "pat x.x." | snap` used to leave the list untouched silently (a `mix` layer adds grains but sets no window for `mirror`/`snap`). Each now prints `'mirror' (statement 2): no window outside mix, so it changes nothing; put a placement (grid, euclid, pat or poly) before it, or write it inside the mix quotes`; bytes are unchanged. A placement outside the quotes or `mirror`/`snap` inside the quotes stay quiet. Unit test `mirror_and_snap_after_mix_only_say_there_is_no_window`; docs/language.md `mirror`, `snap` and the window paragraph say so.

- **A grain transform before a placement says it changes nothing:** `pick random | grid 1`, `backwards | grid 1`, `speed 0.9 | grid 1`, `gain 0.5 | grid 1`, `mirror | grid 1` and `snap | grid 1` used to drop the transform silently (there were no grains yet, and the later placement replaced the empty list). Each now prints `'pick random' (statement 1): no grains placed yet, so it changes nothing; put it after a placement (grid, euclid, pat, poly or mix)`; bytes are unchanged. A transform after a placement is quiet, and a transform between two placements stays silent as documented (`grid 2 | pick onset | grid 3` is still byte-identical to `grid 3`). Unit test `a_grain_transform_before_a_placement_says_it_changes_nothing`; docs/language.md Transforms and `gain` say so.

- **`slice` reaches `mix` layers, and a `slice` after a mix says it changes nothing:** `slice 200 | mix "pat tresillo"` used to render the quoted layer at the default one-beat grain length (the quoted script started with a fresh slice setting), and `mix "pat tresillo" | slice 200` was a silent no-op. The layer now inherits the enclosing `slice` length and taper unless it sets its own (`slice 300` inside the quotes), and a `slice` after a mix with no earlier placement prints `'slice 200' (statement 2) comes after mix, so it does not change mix's grains; put slice before mix to change them`. Test `slice_before_mix_reaches_the_layer_and_slice_after_mix_says_it_changes_nothing`; docs/language.md `mix` says so.

- **A `pat` slot string that is wrong says why:** `pat x..xy`, `pat ....` and `pat "x..x` (no closing quote) all used to give only `pattern not understood (dropped); use a name like tresillo ...`; the concrete reason from the slot parser (`'y' is not a slot character (hits "xX1#o", rests ".-_0")`, `pattern "...." has no hits — a silent cycle renders nothing`, `the pattern string has no closing quote`) was discarded. It now follows the note, and a spelling near a library name still gets `did you mean 'tresillo'?`. Unit test `quoted_pat_slot_string_is_the_same_pattern_and_a_bad_one_gives_a_note`; docs/language.md Errors says so.

- **A valid placement that places no grains names itself instead of asking for a placement:** `gk -e 'euclid 0 8'` (a documented valid rest, `0 <= hits <= steps`) used to exit with `the script placed no grains: add a placement (grid, euclid, pat, poly, ...)` although a placement was written; `pat .x.. cyc 1000` (hits past the source) and `mix "seed 7"` (an empty layer) said the same. Each now names the statement and why: `'euclid 0 8' has 0 hits (a rest; write hits > 0 for grains)`, `'pat .x.. cyc 1000' put no hits inside this N ms source`, `'mix "seed 7"' added no grains`. Only a script with no kept placement keeps the `add a placement` advice. Test `a_zero_hit_placement_is_named_instead_of_asking_for_a_placement`; docs/language.md Errors says so.

- **A UTF-8 BOM at the start of a script is ignored:** a script file saved by a Windows editor (`gk run FILE`)
  used to drop its first statement with `unknown operator '\u{feff}grid'` (the BOM printed invisibly, so it
  looked like `grid` was rejected); stdin and `gk repl` did the same. All three now strip a leading BOM and
  render the same bytes as without it. Test `a_leading_bom_is_ignored_in_script_files_and_stdin`; docs/language.md says so.

- **`pat ... acc` accepts spaces after commas and quotes, and a bad option no longer blames the pattern name:** `pat tresillo acc 3, -3` used to be dropped as "pattern not understood ... did you mean 'tresillo'?" because the shell-style split cut the map at the space; `pat tresillo acc "0, -6"` failed on the quote characters. Both now render the same bytes as their bare `acc` forms. A valid pattern with a malformed option now says `bad pat option: <reason> (dropped); check the pat options: cyc C, rot N, acc K1,K2,...` (e.g. `pat bembe cyc 0` names the cycle rule; `pat bembe acc 0, -6 extra` names the bad token) instead of `pattern not understood` and a pattern-name suggestion. Test `pat_acc_accepts_spaces_after_commas_and_bad_options_do_not_blame_the_pattern`; docs/language.md says so.

- **`GRAINNEUKELN_TARGET_DBFS` and `GRAINNEUKELN_PEAK_DBFS` actually tune the export** (novice PROGRAM #2734): both were documented as tunable but hard-coded to -16 / -1 dBFS, so `GRAINNEUKELN_TARGET_DBFS=-6` produced an identical file. Export now reads both (finite numbers; missing or invalid keeps the default), and docs say plainly that because the whole mix is loudness-normalized, a single-layer `gain` is undone on export while `gain` changes balance within a `mix`. CLI test `crates/gk-cli/tests/target_dbfs_env.rs`.

- **A peak-capped loudness target says so** (novice PROGRAM #2742): setting `GRAINNEUKELN_TARGET_DBFS` louder than the peak ceiling allows (`GRAINNEUKELN_PEAK_DBFS`, default -1 dBFS) silently produced the same bytes as the default. Now the export is unchanged (still the Python `min` formula, still no clipping) and gk prints one `note:` on stderr naming the target asked for, the RMS reached, and the peak ceiling that capped it, e.g. `note: GRAINNEUKELN_TARGET_DBFS=-6 not reached (RMS -13.0 dBFS): GRAINNEUKELN_PEAK_DBFS=-10 caps the peak at -10 dBFS; raise GRAINNEUKELN_PEAK_DBFS to allow more gain`. Test asserts the note appears only when the ceiling binds; docs/language.md, HOW_IT_WORKS.md and ALGORITHMS.md say so.

- **Bare `backwards` says it reverses the sound, not the order of hits** (novice LANGUAGE #2730): `grid 2 | backwards` now prints `'backwards' reverses each grain's sound, not the order of hits; add 'mirror' to the script to reverse the order of hits` and writes the same bytes. The wording names the script so a bot user's bare `mirror` reply is not mistaken for a command (bot-first-use finding, 2026-12-22). `backwards P` and a one-grain list stay silent. Test `bare_backwards_points_at_mirror_without_changing_the_list`; README and docs/language.md say so.

- **A path-like SOURCE is a file, never a YouTube search** (novice PROGRAM #2722): `notes.txt` and
  `nosuch.txt` used to print `Searching YouTube for "notes.txt"…` and start a download. An existing
  path, a path prefix (`./`, `/`, `~/`), a trailing slash, or a last component with any extension
  is now routed to the file reader; dotted or slashed free text with spaces such as `Mr. Brightside`
  or `AC/DC Thunderstruck` still searches. A missing file now reports `cannot read source …: no such
  file` whatever its extension instead of `unsupported audio`. Tests in `crates/gk-cli/src/source.rs`.

- **A grid after a `mix` layer reports the dropped list, and only a valid grid reports it** (a1e1824, c23f225): `mix "pat tresillo" | grid 1` places the layer then replaces it with the grid and now prints `your pattern was dropped: grid replaces the list placed by statement 1`; `pat tresillo | grid 1 | grid 2` prints that note once (the second grid replaces a grid, so it stays silent), and a dropped `grid 0` or malformed `euclid`/`poly`/`mix` is not a placement, so it earns no replacement note.

- **`poly` off-beat slots round like `mirror` and `mute`:** `poly_places` computed a stream hit as
  `(cycle + j * per_hit / lcm) * beat_ms`, which drifts from the canonical `(index / lcm) * beat_ms`
  used by `mirror`, `mute`, `pat` and `grid`. On a 1002.9 ms beat, `poly 3 against 4` placed slot 20
  at `1.6666666666666665 * 1002.9 = 1671.4999999999998 -> 1671` where `(20 / 12) * 1002.9 = 1671.5
  -> 1672`. It now builds the integer slot index and calls `slot_time_beats_ms`. Unit test
  `poly_off_beat_ties_match_the_canonical_beat_slot_form`.

- **`mirror` keeps filled slots contiguous when rounded slot widths differ:** a filled grain used to
  carry its old fill to the reflected point (`last - offset`), which on a 510 ms beat with
  `slice 32 | grid 1 fill` (16 slots, rounded widths alternating 32/31 ms) landed off the slot grid
  (`478 - 383 = 95` where the slot starts at 96) and left 1 ms gaps and overlaps in the reversed
  timeline. A filled grain now reflects by slot index onto the mirrored rounded boundary with that
  slot's width; mirror twice still returns the list. Unit test
  `mirror_keeps_filled_slots_contiguous_when_rounded_widths_differ`; `docs/language.md` says so.

- **Slot grids round beat starts like `grid 1` on a fractional beat (`poly`, `euclid`, `pat`, `grid N`, `grid N fill`, `mute`):**
  `poly_places` accumulated each beat with repeated `start += beat_ms`, so on a 604.3 ms beat 35
  cycles gave `21150.499999999985` (rounding to 21150) where `35 * 604.3` is `21150.5` (21151), 40
  additions stayed just under the source end and placed a grain at 24172 ms, and `mute 1` missed the
  differently rounded beat start. Multiplying `index * (beat_ms / lcm)` then still gave
  `60 * (604.3 / 12) = 3021.4999999999995 -> 3021` where `5 * 604.3 = 3021.5 -> 3022`, and
  `euclid 3 12` / `pat xxxxxx` had the same mismatch. Computing `(i / n) * cycle_ms` then still
  drifted on a multi-beat cycle whose slot count does not divide the beat count: a 12-slot `pat`
  over `cyc 3` at beat 25 was `(100 / 12) * (3 * 604.3) = 15107.5 -> 15108` where `25 * 604.3`
  is `15107.499999999998 -> 15107`. Slot times now compute in the beat domain,
  `(index * cycle_beats / slots) * beat_ms` (quantize `slot_time_beats_ms`), as `grid N`, `mute`
  and `mirror` do, so every beat start matches `grid 1` (`k * beat_ms`) and `poly 4 against 3 |
  mute 1` removes all 40 beat starts; a cycle at the source end is not placed. Unit tests
  `poly_cycle_starts_match_grid_beats_on_a_fractional_beat` and
  `pat_cycle_and_grid_beats_stay_on_the_grid_one_beat_product`; `docs/language.md` says so.

- **A silent grain at the source's end no longer appends trailing silence:** a fractional-cycle
  hit just before the end can round its `place_ms` to `total_ms` (on the 12 s click,
  `pat x.x. cyc 0.341` logs a hit at 12000 ms with source 12000 ms). The renderer skips that grain
  because it reads no source audio, but `planned_frames` still counted its place plus length, so
  the WAV grew by the grain's 510 ms of silence. The plan now ignores an edit whose source read is
  at or past the source's end, while a grain placed past the end that reads real source audio is
  still heard. Unit test `a_grain_at_the_source_end_whose_read_is_empty_does_not_lengthen_the_output`.
  `docs/language.md` says so.

- **`mute` matches a beat at a .5-ms tie the way the placement placed it:** on a 604.3 ms beat
  with a 2-beat cycle (`pat xxxxxxxx cyc 2 | mute 2`), cycle 7's beat-2 hit is slot 60,
  `60 * 151.075 = 9064.5 -> 9065`, but `mute` rebuilt it as `7 * 1208.6 + 604.3 =
  9064.499999999998 -> 9064` and kept that grain. `mute` now works in the slot domain the
  placements used (rounded cycle boundaries, exact slot index for an aligned beat), as `mirror`
  does. Unit test `mute_matches_a_half_ms_beat_tie_in_the_slot_domain`.

- **`mute` removes the beat in every cycle of a fractional-length cycle:** the beat window is
  matched at the rounded whole-millisecond beat time, and a cycle boundary rounded down stays
  in its own cycle. On a 395 ms beat, `pat jhaptal | mute 2` (2.5-beat cycle = 987.5 ms) used to
  keep the beat-2 hits of the odd cycles (at 1383, 3358, 5333 ms), and
  `pat x... cyc 1.001 | mute 1` kept 6 of 16 cycle-start hits; both now remove them all.
  Unit test `mute_matches_rounded_beat_times_on_a_fractional_cycle`; docs/language.md says so.

- **`mirror` reflects fractional-length cycles on their rounded slot endpoints:** with a cycle whose
  slots round unevenly (`pat x.x. cyc 0.333` at a 500 ms beat, or `cyc 1.001`), the reflection of a
  rounded offset drifted 1 ms on the second `mirror`, and a cycle-start hit rounded down at a .5-ms
  boundary landed in the previous cycle (`cyc 1.001`: 500 → 667 on the second mirror). It now works
  in the integer slot-offset domain between each cycle's rounded first and last slot, so mirror twice
  is the original list for any fractional cycle. Unit test
  `mirror_twice_is_the_list_back_for_fractional_cycles`; the lang pin is still 11/11 SAME.

- **`mirror` never lands a grain before 0 ms and never past the source end:** it reflects within the rounded cycle and wraps
  past the cycle's start, so a grain mixed from a layer with a different cycle
  (`grid 1 | mix "pat xx..x... cyc 4" | mirror`) no longer logs a negative `place_ms` that the
  renderer clamps to 0, and a cycle-boundary grain rounded down by up to 0.5 ms mirrors inside
  its own cycle. Dense slots (a 0.395 ms slot in `euclid 1000 1000` at a 395 ms beat) whose
  reflection rounded up to the next cycle's first millisecond used to leave the cycle, extend the
  render (6320 ms on a 6 s source) and drift on the second `mirror`; they now wrap inside their
  cycle, so mirror twice returns the original list and the length is kept. Unit test
  `mirror_dense_slots_stay_inside_their_cycle_and_double_back`; docs/language.md says so.
  A reflection that lands at or past the source end is now dropped (the same rule placements
  use; a filled grain's fill is clipped there), so a partial last cycle no longer extends the
  render: `pat tresillo | mirror` on 12 s at a 510 ms beat moved a hit to 12113 ms and wrote
  278336 frames (unmirrored 275514); it now ends at 11730 ms and writes 269891 frames, and
  `slice 300 | grid 2 fill | mirror` keeps every fill inside 12000 ms (264600 frames). Unit
  test `mirror_drops_reflections_past_the_source_end_and_clips_fill`.

- **`pat ... acc` picks the accent by the unrounded slot index:** with sub-millisecond slots
  (`pat x.x. cyc 0.006` at a 500 ms beat, 0.75 ms per slot) or slots rounding across a boundary,
  `place_ms / slot_ms` after millisecond rounding selected the neighboring accent entry, so hits
  meant to be unaccented were scaled by -9 dB (or the reverse). The slot index now comes from the
  unrounded grid, as the amc `render_q_edits` read it. The accent map is expanded over the
  pattern's slots before lookup, as the Python `resolve_pattern` did (oracle #2717 confirmed the
  modulo keying is a no-op: the map is cycled to the pattern length first); docs/language.md spells
  out the slot-modulo rule (`pat tresillo acc 0,-6,-12` is a no-op because its hits are slots 0,
  3, 6). Unit tests
  `pat_acc_uses_the_unrounded_slot_index_even_when_slots_are_sub_millisecond` and
  `pat_acc_sets_each_hit_accent_by_slot_and_rotates_with_the_pattern`.

- **`gain R` scales a placed grain's level** (oracle #2704/#2705): the 15th script operator sets a
  linear amplitude factor (> 0) on the grains already placed, last wins (`grid 1 | pat tresillo |
  gain 0.5`); inside `mix "..."` it changes only that layer (`mix "pat bembe | gain 0.5"`), and after
  `mix` it scales the whole merged list. Already-valid scripts render the same bytes at gain 1.0 and
  the eight mode pins stay exact. Malformed, zero, negative or non-finite `gain` is dropped with a
  note and the list is unchanged. Golden `tests/reference/gk_lang_gain_golden.tsv`
  (`crates/gk-lang/tests/gain_golden.rs`). Also decided (oracle #2704): per-stream `pr` band and
  `source2` are out of v1; the script has one render-wide `band LOW HIGH` (last wins, `band raw`
  clears it) and one source per script, while `gk lib --band` covers repeated-band renders.

- **A render never overwrites its source:** `gk -e 'grid 2' song.mp3 song.wav` writes `song.wav` and
  `song.mp3`, which used to replace the source MP3 silently; an OUT, `--dump-grains` path or REPL take
  that resolves to the source, or with `gk run` to the script file, is refused with exit 2 and
  nothing is written (tests `lang_source_overwrite.rs`). A `--dump-grains` path that names the
  render's own WAV or MP3 output is refused the same way; before, the grain log was written and
  then silently replaced by the audio (or replaced the script file).

- **Grain log paths:** `gk -e`/`gk run --dump-grains PATH` creates a missing folder for PATH and
  reports a write failure in plain words (no raw `(os error N)`); a second `--dump-grains` in one
  command is refused with exit 2 instead of silently keeping the last path (tests
  `lang_dump_grains.rs`).

- **The library mixer returns as `gk lib`** (c5f9bcd): the old `m lib`/`ls`/`lc` mixer is restored
  from the removed tree as a separate CLI tool next to `gk repl` (`gk lib SOURCE OUT.wav`), not a
  script operator. It clusters measured grain features over the whole source and walks them with
  `--policy sim|con|similarity|contrast`, `--clusters K`, `--seed N`, `--slice LEN`, `--env PCT`,
  `--speed R`, `--tempo R` (whole-track), `--backwards P`, repeatable `--band LOW HIGH` and
  `--dump-grains PATH`, and writes levelled WAV/MP3 like `gk -e`. The raw mono renders match the four
  m1 goldens exactly (`lib_render_goldens.rs`), and the levelled CLI output matches all five m1/stereo
  goldens byte-for-byte (`oracle-lib-goldens`, tests/reference/rust-oracle; former `compare_lib_goldens.py`, oracle 2026-12-17 on c5f9bcd,
  commit 2c08bcb: 5 of 5 exact). The four mono goldens were raw renders; oracle verified each raw
  full sha and added levelled `cli_*` views (Python's `_save_mix` levelled every export), so `gk lib`
  stays levelled like `gk -e`.

- **Legacy surfaces removed (2026-12-16):** the `amc` command line, terminal UI, cutter, phone remote
  (pult), Uxn control, series sweeps and the crates that served them (`gk-cutter`, `gk-feedback`,
  `gk-pult`, `gk-series`, `gk-tui`, `gk-uxn`, `uxn_ctrl/`) are gone. `gk` is the gk script
  language (`gk -e`, `gk run`, `gk repl`), the separate library mixer (`gk lib`), the source side
  (local file, YouTube URL or search, live mic) and the WAV/MP3 export; the browser build remains.
  Deleted legacy modes name their replacement with exit 2 instead of being parsed as a source and
  output.

- **gk runs in a browser** (9ff0fd6, b6a2b31): the static `web/` page loads a local WAV, analyses it once,
  evaluates gk scripts in a WebAssembly worker, plays the result, and downloads the WAV, grain log or script.
  Auto-preview renders only the take's start (about 16 beats, clamped to 8-20 s; the script still runs
  over the whole source, and the preview is labelled and not downloadable) after source/example load and
  debounced typing, while Run renders the whole track; share links carry only the script
  in the URL fragment. Takes keep their script and a SHA-256 prefix of the WAV (314a702). GitHub Pages builds and
  publishes `web/` on pushes that touch it. The page also loads MP3, OGG, FLAC, M4A and opus files and a video
  file's audio track (decoded in the browser; 7c7b9a8, also: a picture preview synced to the grains, a grain
  timeline, generated examples and a per-segment script explainer). A link input takes an `http(s)` URL:
  direct media that permits browser CORS loads in-page, and YouTube or non-CORS hosts go through an
  optional self-hosted grabber configured with `?grabber=<url>` (2b5fe9b; the repo carries only the
  client protocol, no yt-dlp/ffmpeg). A direct media response without a `Content-Type` header now loads
  too (9e06e48), and the picture preview wraps when the take outruns the video clip (62e1c7b).
  Still no mic in the browser build. Long sources consume substantial memory, and the page warns above
  five minutes.
- **Script output names both files; `fill` is a `grid` argument** (8de7445): `gk -e`/`gk run` prints
  the WAV and MP3 paths it writes (it writes both). `docs/language.md` says `fill` must follow `grid`
  on the same statement; a bare `fill` is dropped as an unknown operator.
- **Nested `mix` and quote handling** (f75c8c4): a dropped statement inside a quoted `mix` is located at
  its own statement, and `\"`/`\\` unescape correctly inside double-quoted strings. The mode-to-script
  hashes are now a permanent L2 test (`lang_mode_pins.rs`, 5626bdc).

- **Odd WAV headers decode.** A WAV with an odd-sized chunk before `data` (a pad byte the reader did not skip) now
  decodes (4025644).
- **ALAC in M4A decodes.** symphonia's `alac` feature is enabled, so an `.m4a` carrying Apple Lossless reads
  and renders at its own rate (3-second ffmpeg ALAC fixture: 132300 frames at 44100 Hz), not "unsupported audio codec".
- **Ogg Opus sources keep their exact length.** symphonia's Ogg reader returned every full 20 ms Opus packet,
  so a 5-second `.ogg` Opus file rendered 240960 frames instead of 240000, leaving the 6.5 ms OpusHead pre-skip
  at the start and 13.5 ms of tail padding. gk-audio now drops the pre-skip and trims to the last Ogg granule
  position, matching ffmpeg/pydub (unit tests `ogg_opus_tests`).
- **Multichannel MP3 input.** More than two channels are downmixed to stereo with ffmpeg's gains, the normalised
  matrix (73d772e, dffdaa2).
- **A cut WAV still renders.** A WAV whose data is shorter than its header claims (a cut download, a crash
  mid-write) now decodes the frames that are there, as Python's readers do, instead of refusing the file
  (`read_wav` corrects the header; tests `truncated_wav_corrects_the_header_to_the_bytes_present` and
  `truncated_wav_drops_a_partial_frame_and_refuses_no_frames`).
- **Odd sources are tested.** 0- and 1-frame WAVs, an 8-bit WAV, ogg/vorbis, ogg/opus, m4a/AAC and a minute of
  silence render under the quantized and library mixers (1f54546, 0c5b13b). The 20-minute mono case renders at full
  length under `q` and `lib` in about 30 s with about 600 MB peak memory on the release build (933b9f7; an ignored test, not run in CI).
- **Spaced or barred pattern slots parse** (0a6c74b): `x..x.x.. | x.x..x..` works, as in docs/language.md.
- **`pr` examples quote their `;`** in docs/language.md: unquoted, the shell ends the command at the `;` (`pr '4;3'`).
- **`--list-inputs` on macOS and Windows** names the native input (ae6d68a). The Linux-only capture tests are gated
  off there (826dbe7). Not yet run on a Mac or Windows machine.
- **Oracle rows verified:** 59 (no-source crash record) and 75 (pattern-render goldens) (ed251a3, e66ad1a).
- **gk run FILE SOURCE OUT.wav:** the gk language runs from the binary (`gk -e 'script'`, `gk run FILE`, `gk repl`,
  `--dump-grains PATH`); a bad statement is dropped with a note and the rest runs. The README documents all of these.
- **Script-form flag and short-source errors name their cause** (novice PROGRAM #2614/#2615): an unknown `--flag` anywhere in `gk -e`/`gk run` is rejected with `unknown flag --bogus` and exit 2, never taken as an output name; a source with no beat grid (under 1 s) says `no beat was found in a 0.2 s source; nothing written` instead of asking for a placement the user already wrote. Tests `lang_script_errors.rs` (5 cases).
- **gk repl SOURCE OUTDIR:** a line-by-line session over one source. Each script renders the next free `OUTDIR/NNN.wav` (a reopened folder keeps its earlier takes, and a missing OUTDIR is created); a bad line prints its note and the session goes on. A line starting with `:` is a REPL command, never a script statement: `:help` lists them, `:q` (or `:quit`) leaves, and `:stop` silences the `--play` preview; an unknown `:word` says it is not a REPL command, lists the real ones and suggests the nearest (`:qu` -> `:q`), instead of being parsed as an unknown operator and a script that placed no grains (novice #2765). `--play` (a terminal) auditions each render through the platform player, replacing the previous preview. `gk -e -` and `gk run -` read the script from stdin. Test `lang_repl.rs`.
- **quoted patterns:** `gk -e 'grid 1 | pat "x..x"'` now equals `pat x..x`; an unresolvable pattern is dropped with a
  note instead of silently (novice #1180/#1188; gk-lang).
- **env range:** `env` takes 0-50 and refuses other values (docs/language.md); it was never clamped, and `slice 250 env 80 %` with a spaced `%` now names the range and value too instead of only the slice form.
- **An unwritten grain log is named:** when a run writes nothing (a `mute` that removed every grain), `--dump-grains PATH` writes no log, and the message now says `(the grain log PATH was not written)` instead of leaving the path silently absent (novice #2263; test `the_unwritten_grain_log_is_named`).
- **A slice longer than the source is clamped, not just noted:** `slice 999999999999` on a 24 s file now gives the grains a 24 s length, so the output is the same as a slice that fits; before, the note said "it plays to the source's end" while the grains kept the huge length, and `slice 5000000 | grid 1` took a minute and 1.3 GiB for 24 s of audio (and `slice 999999999999 | grid 1` was refused as "stretch is too small", blaming stretch). Novice #2269; test `slice_longer_than_the_source_says_so_and_keeps_the_bytes`.

- **A final hit inside a partial slot is kept** (cb3c365): `pat xxxx` or `euclid` over a source whose length is not a whole number of slots lost its last hit (4.1 s source: 32 grains, now 33).
- **Bad arguments say so** (6abc6a2): `backwards 2`, `ss 0` and `mirror 3` are dropped with a note that says what stayed the same; before, they were silently ignored. The WAV is unchanged.
- **Malformed slice says so** (c459cd0): `slice 250%`, `slice 0` and `slice 250 env 200` are dropped with a note; the slice length stays as it was. Before, they were silently ignored.
- **Common wrong words get a hint** (12cc7e2): `slower`, `faster`, `speed` and `tempo` say "did you mean 'stretch'", and `reverse` says "did you mean 'backwards'". The dropped statement is unchanged. Cut words say what to write instead: `layer` -> `mix "..."`, `repeat` -> doubled slots, `shuffle`/`random` -> `seed N` / `pick random` (test `cut_words_say_what_to_write_instead`).
- **A mute past its window says so** (62cc6dc): `grid 1 | mute 2` (beat 2 is past a one-beat window) prints `note: 'mute 2': beat 2 is past the window ...` and the other beats still apply; before, the beat was silently ignored. A `mute` with no grid before it now says so too.
- **Malformed euclid, poly, mute, stretch and mix say so** (1671df7): `euclid x 8`, `poly 4 against x`, `mute x`, bare `stretch` and bare `mix` in a script are dropped with a note; before, they were silently ignored. The WAV is unchanged for the rest of the script.
- **README opens with the language** (dc2c738): one-liner, file example, the operator table with status, and the error behaviour. (The `amc` Shorthand section written then was removed with the legacy CLI on 2026-12-16.)
- **The REPL and stdin scripts** (fd872a9, fe832d7): `gk repl SOURCE OUTDIR` runs one script per line, `gk -e -` and
  `gk run -` read the script from stdin, and `--play` (a terminal) auditions each render. A reopened OUTDIR keeps its
  takes (the next free `NNN`).
- **The docs say what `euclid` counts** (47a3ca0): `euclid K N` is K grains in each beat window, not K in the file.
- **A grid after a placement says so** (e9f6456): `pat tresillo | grid 1` replaces the pattern with a grid; the script now
  notes it (docs: grid must come first). The bytes are unchanged.
- **A tiny `stretch` factor is kept** (d1810f1): the exact ratio is kept, so a very small positive factor is no longer
  called malformed and dropped.
- **Empty scripts and a leading `--seed` say so** (d499630): `gk -e ''` says the script is empty, and `--seed` in the
  script form is refused with "the script form has no --seed flag: write `seed N` in the script".
- **`snap` trims and pads like pydub** (0eebdb4): `snap_to_length` ports pydub's millisecond-based trim/pad branch.
- **An absurd pattern returns instead of hanging** (a8cd2d1): `pat +9999999999,1` used to build a ten-gigabyte
  slot vector and `pat x cyc 0.00001` used to place millions of grains for minutes; the pattern length is capped at
  1048576 slots and a placement at 65536 slots over the source, each with a note (or the usual "pattern not understood").
  The same 65536 placed-slot cap now applies to `euclid`, `poly` and `grid` over the source (e6906e9, d8c7f1e, and
  this release for `grid`), refusing the statement with a note naming the limit and leaving the list unchanged.
  The merged list a `mix` builds shares the cap: a layer that would push it past 65536 is refused with a note naming
  the statement, and the list before that `mix` stays.
- **A tiny `speed` is refused before the phase vocoder runs** (this release): `grid 1 | speed 0.0005` used to stretch
  every grain to millions of frames and hang; stretched-grain work is now capped at 4194304 frames (`MAX_STRETCH_FRAMES`,
  about 1.5 s release on the dev host), and the run fails in milliseconds with `speed is too small: the stretched grains
  total N frames ... past the 4194304-frame stretch-work limit; use a larger speed`. `speed 0.0005` still parses.
- **`sparse` is dropped with a hint** (a58b76b): the note says there is no `sparse` and points at a smaller euclid K,
  a longer `pat` cycle, or `mute`.
- **`band` in scripts** (ec7a6ab): `band LOW HIGH` band-passes every grain with the same pydub-order filter the legacy `amc c` used, `band raw`
  turns it off, and a malformed band is dropped with a note that says the band is unchanged. It changes the audio only;
  the `--dump-grains` log is the same with and without it.
- **An absurd `poly` count returns instead of hanging** (f3923bf): each stream count is capped at 1024 (`POLY_MAX_HITS`,
  like `euclid`'s steps); `poly 1000000007 against 3` was still building its list after five minutes, and is now dropped
  with a note naming the limit.
- **A dropped statement inside `mix` is noted** (4e520f0): `mix "grid 1 | bogus 3"` used to drop the inner statement
  silently, because the inner script's notes were not carried to the outer run; they are now, and a malformed inner
  argument says so too.
- **A trailing word on `euclid` is refused** (8f8d859): `euclid 3 8 xyz` used to place the list and ignore `xyz`; it is
  now dropped with the usual note and the list is unchanged.
- **A later `grid` replaces an earlier one silently** (5feb206, docs only): docs/language.md says so; a script that
  wants two grids layers them with `mix "grid N"`.
- **A script file without `run` is named** (bf8822e, be778fd, f04e33e): `gk FILE` (any argument count) says to write
  `gk run SOURCE OUT.wav`, never a bare path; the hint names SOURCE and an OUT.
- **`;` and a second `-e` say so** (859a161): `;` is named as a non-separator (a script is one line per `-e`), and a
  second `-e` is refused with a sentence instead of the last one silently winning.
- **A wrong operator name gets a hint** (f6ff2b3): `flip` says "did you mean 'mirror'" (novice LANGUAGE #2377).
- **The grid-replaces note leads with what was dropped** (ac1cd2d): the note names the dropped placement first.
- **`gk repl` rejects unknown flags too** (ce698ae): the same rule as `gk -e`/`gk run` — `gk repl SOURCE OUTDIR --bogus` says `unknown flag --bogus` with exit 2 instead of taking it as a positional.
- **Plain-render errors show a working command** (b1020e3, novice PROGRAM #2607): a bare render hint names the script form (the legacy `amc` hint was later replaced when `amc` was removed), and a `.WAV`/`.MP3` source matches case-insensitively (6e60e05, novice #2609).
- **Web page polish** (c0e1b75, bf41023, d8e841c, a5caa7a): long sources auto-preview only a snippet (the take start, labelled, not downloadable); settled edits re-preview; unchecking or Clear cancels it; the `backwards` card shows a probability, not an Nth grain (novice PROGRAM #2602); a full take can be used as a fresh source, re-decoded and re-analysed (new beat detection) as `mix-<id>.wav` (previews cannot). The page is no longer described as WAV-only (d3e3952).
- **A bare `grid` says it means `grid 2`** (5743e34): it still renders, but now notes the default instead of silently assuming it.
- **Releases are observed, not published** (2274175): a read-only check reports when the newest GitHub release is stale or diverged from `origin/master`; no tag or release is created by this repo's automation. The next release is cut by the operator after the owner's yes.
- **Mode-to-script table re-checked by hash** (bfdacd5, 2026-12-16, release 6e60e05; rows re-measured 2026-12-21 on the binary from 5c15531, docs 9ba4d5e): `rw`, `q` and `poly` scripts compared again; the table in `docs/language.md` states where they differ and why. The three remaining "sketch only" rows now carry the measured click-fixture counts and hashes for today's binary (`grid 1 | pat tresillo | snap`: 36 grains, seed 7 sha256 `e9e046cc…`; `grid 1 | euclid 3 8 | snap`: 71 grains, seed 7 sha256 `15b37086…`; `pat tresillo` vs `pat tresillo cyc 1`: 36 vs 71 grains), and the table heading says today's command instead of "sketch".
- **Phase vocoder is pinned within 4 LSB on every platform** (fa646a7): the accumulated phase is wrapped into [-pi, pi] before the phasor, so macOS ARM trig rounding no longer shifts a `snap` script render; the two snap rows of the mode-to-script pins compare frame count plus <=4 LSB against self-goldens (oracle accepted, 1fbfbd1).

- **A `grid` after a transform replaces it silently** (e9738e0, docs/language.md): `grid 2 | pick onset | grid 3` gives the same bytes and grain log as `grid 2 | grid 3` with no note, as docs now state; a `grid` after a placement still notes the dropped list.
- **Script-form flags work in any position** (181d6fe, 358d93d, e5cc482, 4a85537): leading `--dump-grains PATH` and `--play` before `-e`/`run`/`repl` no longer hide the script form; `--pick` and `--low-memory` are accepted by `-e`/`run`/`repl` (and `--pick` reaches source resolution); `--record` passes the script arguments, forwards `--dump-grains` and accepts `=PATH`; a failed run names the grain log path; a record device/backend given without `--record` anywhere is refused. Tests `lang_flag_position.rs`.
- **A collapsing `stretch` is named even when nothing places grains** (f66f808, 83c9848): `stretch 10000` on a source whose rounded length collapses to 0 ms says what collapsed instead of silently writing empty audio, and a sub-millisecond source with `stretch 1` is no longer blamed on stretch (novice #2677 edge).
- **A lone `seed N` says what it changes** (9941ab4): `seed 7` with no operator after it now says it "changes nothing on its own" and suggests `seed 7 | grid 1`; it no longer tells the user to move a seed that is already at the start (novice PROGRAM #2621).
- **`--dump-grains` keeps three columns** (15d8f14): the oracle settled open question 4 — no speed column; `speed` and `snap` leave the log unchanged on purpose, as `band` does.
- **The render summary counts grains in English** (test `render_summary.rs`): `gk -e 'grid 100000000' src.wav out.wav` printed `(1 grains, ...)`; it now prints `(1 grain, ...)` and keeps `N grains` for several (novice PROGRAM #2689). The stretch pile-up note likewise says `1 grain now starts` instead of `1 grain(s) ... start`.
- **A replaced grid no longer leaves a stale grain count** (novice PROGRAM #2702): `gk -e 'grid 999999999999 | pat tresillo'` printed a note saying `1 grain` beside the real count from `pat`; the grid note is now dropped when a later placement replaces the list (test `a_grid_window_longer_than_the_source_says_so`).
- **A clamped `slice` after the last placement says only that it is out of order** (novice PROGRAM #2718): `grid 1 | pat tresillo | slice 999999999` printed both "slice is longer than the source ... it plays to the source's end" and "comes after grid, so it does not change grid's grains". When no placement follows the slice, only the position note is printed; a malformed slice's note no longer adds `put slice before grid so it sets the grain length` (it claimed the wrong order for `slice 0 | grid 1` and a dropped slice cannot set the grain length). A run that ends with no grains (`slice 999999999999 | euclid 0 8`, `slice 999999999999 | grid 1 | mute 1`, `mix "euclid 0 8"`) also drops the length note: nothing plays to the source's end. Test `slice_longer_than_the_source_says_so_and_keeps_the_bytes` and `a_bare_or_unknown_pick_or_slice_says_so`.

- **The sparser/denser examples state the direction plainly** (docs only, novice DOCS #2861): `docs/language.md` now says larger K in `euclid K N` means more hits (smaller K fewer: `euclid 3 8` -> `euclid 2 8` is 71 -> 48 grains on the click fixture), gives a grid example that really shrinks (`grid 1` -> `grid 4`: 24 -> 6), notes that a `grid` before `pat` changes nothing because `pat` replaces its list (`grid 4 | pat x...` and `grid 2 | pat x...` both log 24), and corrects "a longer cycle for the same hits" to "same pattern".

- **An invalid `slice` length is named before its `env` value** (porter note-ordering audit): `slice 0 env 60` / `slice 0 env xyz` / `slice 1e400 env 99` / `slice /0 env 60` / `slice /abc env xyz` used to blame the later `env` value; they now name the first bad word, the length. A valid length with a bad env (`slice 250 env 60`) still names the env. Test `invalid_slice_length_is_named_before_env`; `docs/language.md` says so.

- **A ranged placement whose range is dropped says it was dropped, not that it put no hits inside its range** (porter probe): `gk -e 'grid 1 @ 25..25' src.wav out.wav` (also `@ 0..150`, `@ 5s..1s`, `@ 1..2` snapping empty, a bad `from 75..50`) drops the statement with its `range is empty ... (dropped)` note and then said `'grid 1 @ 25..25' put no hits inside its range in this 12000 ms source`, as if the placement had run; it now names it as dropped like any other dropped placement (`'grid 1 @ 25..25' was dropped above; fix it and run again`), while a valid range with no hit in it (`grid 4 @ 75..100` on a 2 s source) keeps the range line. `gk --record`'s pre-check also no longer rules a ranged placement out on its synthetic 500 ms beat (range snapping and the grid/pattern windows depend on the measured beat: on a 2 s take at a 400 ms beat `grid 4 @ 75..100` places a grain at 1600 ms though the synthetic beat snaps the range to nothing), and names a ranged statement as written in its refusal. Commit `2055f5e`; unit test in `crates/gk-eval/src/lib.rs` (`placement_error_refuses_scripts_without_a_placement_and_keeps_dropped_notes`), CLI test `a_ranged_placement_with_a_bad_range_says_it_was_dropped` in `crates/gk-cli/tests/lang_script_errors.rs`; `tools/gate.sh fast` green; `docs/language.md` Errors and `--record` pre-check paragraphs updated.

## What does not work yet

- **YouTube download is refused by a bot check for almost every video from this host** (2026-12-23
  18:29Z, debug gk from 153a11b):
  `gk -e 'grid 1' https://www.youtube.com/watch?v=jNQXAC9IVRw out.wav` exits 2 in 4.9 s with
  `LOGIN_REQUIRED: Sign in to confirm you're not a bot` from ANDROID, IOS and ANDROID_VR. A direct
  innertube probe from this host got the same answer for that video from every client tried (ANDROID
  and IOS old and new versions, ANDROID_VR, VISIONOS, IOS_PRODUCER, WEB, MWEB, TVHTML5,
  ANDROID_TESTSUITE, ANDROID_MUSIC, ANDROID_CREATOR), the watch page's own player response also says
  LOGIN_REQUIRED, and yt-dlp 2026.12.12 fails on it the same way, so that video returns no
  streamingData for any client today. Re-tested on 2026-12-24 02:25Z, 02:57Z and 13:54Z (release gk
  1739b22, 9bdc114 and 57a1b17, `-e 'grid 1'`): `jNQXAC9IVRw` (and `aqz-KE-bpKQ` on the first)
  still exit 2 in ~4 s with the same LOGIN_REQUIRED on ANDROID, IOS and ANDROID_VR
  (`docs/rust-port.md`). Re-tested on 2026-12-25 11:07Z (release gk from master ab4ac05,
  `-e 'grid 1'`): `jNQXAC9IVRw` again exited 2 in 5 s with LOGIN_REQUIRED on ANDROID, IOS and
  ANDROID_VR, while `dQw4w9WgXcQ` still downloaded and rendered (exit 0 in 122 s; 408 grains,
  10242432 frames at 48 kHz). Not literally host-wide: the same probe and release gk on
  `dQw4w9WgXcQ` got plain-url audio from the existing ANDROID/IOS/ANDROID_VR clients and downloaded
  the 3433755-byte webm (the stream was throttled to ~108 s for 3.4 MB); release gk rendered it
  locally (`-e 'grid 1'`: 408 grains, 10242432 frames at 48 kHz). A 12-23 18:58Z sample of 14 public
  videos (ANDROID_VR 1.65.10 and IOS 20.10.4, fresh watch-page visitor data each) refused 13 of 14:
  only `dQw4w9WgXcQ` played; `jNQXAC9IVRw`, `aqz-KE-bpKQ`, `9bZkp7q19f0`, `kJQP7kiw5Fk`,
  `RgKAFK5djSk`, `JGwWNGJdvx8`, `OPf0YbXqDm0`, `fRh_vgS2dFE`, `09R8_2nJtjg`, `hT_nvWreIhg`,
  `CevxZvSJLk8` and `pRpeEdMmmQ0` got `LOGIN_REQUIRED` on both clients (`XqZsoesa55w`: UNPLAYABLE on
  ANDROID_VR, LOGIN_REQUIRED on IOS). No code regression; practically YouTube now refuses almost every
  video from this host with a bot check, and the PO token stays out of scope per the 12-08 ruling.
  Earlier, on a live re-test of 2026-12-22 (00:49Z, release gk from 07274fb):
  `gk -e 'grid 1' https://www.youtube.com/watch?v=jNQXAC9IVRw out.wav` exits 0 in 13.5 s and writes both
  `out.wav` (843412 frames at 44.1 kHz, 3373692 bytes, sha256 `92262f15…`) and `out.mp3` (767999 bytes,
  sha256 `f13ad01e…`), the same bytes as 2026-12-21 (14:41Z, release gk at 6433e0b, 14 s; 09:28Z), 2026-12-20
  (13:11Z), 2026-12-19 (01:36Z, release gk at 5a22f2b) and 2026-12-17 (22:15Z, debug build at 912b1ad). The earlier 12-17/12-19 notes wrote `pick 1`, which is not a valid pick form and is
  dropped with a note; `grid 1` alone gives the same bytes. Pass the full watch
  URL: a bare 11-character id is search text, as in the Python reference, and downloads an unrelated hit. The two
  per-video 403s (`aqz-KE-bpKQ`, `9bZkp7q19f0`) were re-run on 2026-12-18 with release gk at 71ec8e7, again
  on 2026-12-20 13:12Z with debug gk at cc099e7, and `9bZkp7q19f0` again on 2026-12-21 14:41Z with release gk
  at 6433e0b; `9bZkp7q19f0` still answers `403 Forbidden` on every candidate url
  (exit 2), so a blocked video can still fail, and this remains a sample, not a clean-machine proof. Standing
  commitment (docs/rust-port.md).
- **Parity:** all 143 rows in `docs/parity-matrix.md` are verified or dispositioned (oracle `0179636`,
  2026-12-22). The Uxn panel (65), pattern-run output file name (88) and the Sasha Vnov / Obscura / Gong / yyCZ /
  YouTube / World / Ethnic grind batches (236, 238-243) are marked dropped, citing the 2026-12-16 owner removal of
  amc, the TUI, cutter, pult, Uxn and series; release binaries per target (255) is verified with host
  `release_smoke` evidence plus CI runs, with macOS/Windows execution left to CI/cross-target.
- **Frame count, settled as reference behaviour:** a 16000-frame source at 8000 Hz writes 16992 frames
  (2.124 s). The Python reference (python-final 77cd1b0) gives the same ~124 ms tail past the 2.0 s end, in its
  11025 Hz units (057b3cb). Not a bug.
- **Long sources (issue #986):** the renderer holds the whole source and the whole render in memory, so time
  and memory grow with the source length. Keep sources modest on the 5 GiB plant; the bot already trims
  sources to 25 minutes.
- **Cross-target builds:** the host lacks the C cross toolchain, so the musl, Windows and macOS checks are UNKNOWN
  locally. CI is the authority.

## Bot (not part of the release binary)

- The Telegram bot (@grainneukeln_bot) speaks English and Russian, by the sender's language setting.
- Video bitrate is sized to the length: a 5-minute video is about 40 MB at worst (471c65f). Measured: a 60-second
  clip is 3.9 MB; a 5-minute high-motion test clip at the 900 kbit/s maxrate is 39,976,653 bytes (99e207b in gk-bot;
  the bot's own repo, not gk).
- **gk -e / gk run --dump-grains PATH:** writes the script's edit list as `place_ms source_ms reversed` lines (the grid modes' columns), so the release build can be diffed against the `gk_lang_*_golden.tsv` files (55aa434).
- **gk --help lists the script forms** (`gk -e`, `gk run`) with a note that a script without `seed N` is seed 0; `--seed` has no place in the script form (porter, novice #1233/#1234). Help text only; the flag set is unchanged.
- **A mute that removes every grain says so** (872b14e): `grid 2 | mute 1,2` prints `mute removed every grain: nothing to write` (was the 'placed no grains' line). `mute K` does nothing on a window shorter than K beats; docs/language.md and README say so.
- **Write errors read plainly** (8a4b8ed): a file that cannot be written prints `UNKNOWN: cannot write PATH: is a directory` style text without the raw `(os error N)` suffix; exit 3 is documented in the README Errors section (novice PROGRAM #1288). `docs/language.md`: `stretch R` divides times by R (summary fixed, novice DOCS #1289); a `slice` after `grid` changes nothing (novice DOCS #1292).
- **A script's output folder that cannot be made is named** (8b50c03): `gk -e` now says `UNKNOWN: cannot write PATH: the directory DIR could not be created: ...` (was only `permission denied` on the file; novice #1004 on the script path). Test `missing_out_dir_script.rs`.
- **`pick onset` works from the command line** (5079f9f): `gk -e` and `gk run` passed an empty onset list, so `grid 2 | pick onset` left every grain where it was (README said it works). The CLI runs the onset detector when a script has `pick onset`. Test `pick_onset_from_the_cli_moves_the_grains`.
- **`pat SPEC rot N`** rotates a pattern's cycle left by N slots (negative goes right), as the legacy `amc rot` did (e.g. `grid 1 | pat tresillo rot 1`). Test `pat_rot_rotates_the_cycle_left_and_a_bad_rot_leaves_the_list_alone`; docs/language.md and README pattern row.
- **`pat SPEC acc K1,K2,...`** sets per-hit accents in dB (7b5986d, golden c58e05b): the hit's slot index picks the entry, cycled over the map; a library name brings its own map (`pat bembe`). The accent is a gain on the grain, so the grain log is unchanged. Golden tests `crates/gk-lang/tests/acc_golden.rs`; oracle added the short-map cycle golden on 2026-12-17 (5b1206a).
- **`pick` and bare `slice` say when they are dropped** (c0a761f): `grid 2 | pick 0`, `pick random 2`, bare `pick` and bare `slice` used to change nothing without a word; now they give a note (`pick takes random or onset ...`; extra words after a valid form name the first extra word: `pick random 2` says `pick random takes no argument, got '2' (write pick random)`) or the slice message, and the rest of the script runs. Test `a_bare_or_unknown_pick_or_slice_says_so`.
- **`euclid`, `grid` and `seed` say when their arguments are wrong** (1a3f416): `euclid 3 0`, `euclid 9 8`, `grid 0`, `grid x` and `seed x` used to empty the list or keep the old seed without a word; now they give a note and the rest of the script runs. `euclid 0 8` (a rest) stays valid. Test `a_degenerate_euclid_grid_or_seed_says_so`.
- **The docs say what `mute` matches** (d8fbad6, 7b97ea6, 9e3ed45, 88af7e9): only grains that start exactly on a
  listed beat of the window the last placement set (`pat` keeps its own cycle), so a hit between beats stays
  (`grid 1 | pat xxxxxxxx | mute 1`: 189 grains become 165 on a 120 BPM click); a one-hit-per-beat pattern
  (`pat x.......`) is emptied by `mute 1` (`mute removed every grain: nothing to write`), not one beat.
- **A mute that removed nothing says so** (690d835): `grid 2 | pat tresillo | mute 2` and `grid 2 | mute 2` printed
  nothing when no grain started on that beat; they now say `'mute 2': no grain starts on that beat, so nothing was
  removed (the window has beats 1 to 2; a hit between beats stays)`. docs/language.md `speed R` now says it slows only
  each grain (measured 275514 / 286760 frames with `speed 0.5`) and points to `stretch 0.5` for a slower mix (539783).
- **A script that forgot `-e` gets the fixed command** (novice PROGRAM #2693): `gk 'grid 2 | pick random' ../sample.wav t.wav` used to suggest `gk -e 'grid 2 | pick random' grid 2 | pick random ../sample.wav` (script duplicated, source swallowed); three or more words with no `-e` now print `gk -e 'grid 2 | pick random' ../sample.wav t.wav` with the script the user typed. A plain two-word `gk SOURCE OUT` still gets the scriptless-render hint. Test `script_without_e_names_the_real_command`.
- **Dropped-statement notes print before the success line** (novice PROGRAM #2732): `gk -e 'pat tresilo | grid 2'` printed `wrote ...` before the `note: ... (dropped)`, so a one-line script read as success; the note now comes first (same in `gk repl`). Test `a_dropped_statement_note_comes_before_the_wrote_summary`.
- **`gk run -e 'SCRIPT' SOURCE OUT` says to drop `run`** (novice PROGRAM #2797): it used to print the duplicate-script hint `write both statements in one script, joined with | or a newline` even when the script was already joined; it now says `run takes a script file path, not -e: -e already holds a script, so drop run`. `gk -e ... run ...` says to use one or the other. Test `run_with_e_says_drop_run_not_join_statements`.
- **A bad `env` says the range** (novice LANGUAGE #2813): `slice 250 env 80` used to say only `slice takes a length ... with an optional env PCT (slice 250 env 8)`; it now says `env is 0-50; you wrote 80 (try env 8); ...` and the slice stays unchanged. `docs/language.md` `slice` row updated; test `a_malformed_slice_says_so_and_the_slice_stays`.
- **Two statements without `|` are named** (bot finding #2812): `slice /2 grid 2` is one malformed slice statement; its note now says `slice is one statement: separate statements with '|' or a newline (e.g. 'slice /2 | grid 2')`, and the bot's mix-failure reply keeps gk's `note:` lines before the last line instead of showing only `add a placement` (gk-bot repo). Test `a_malformed_slice_says_so_and_the_slice_stays` and `test_gk_refusal_names_dropped_statements_before_the_reason`.
- **A spaced suffix is not called two statements** (porter probe after #2812): `slice 250 ms` and `slice 250 env 12 %` got the `separate statements with '|' or a newline` note even though they are one malformed slice; they now say to attach the suffix (`slice 250ms`, `env 12%`), while `slice 250 foo` keeps the ordinary form note. The two-statement note is now given only when the extra word is an operator or `seed`. Test `a_malformed_slice_says_so_and_the_slice_stays`.
- **A grain log that differs only in case from the render's WAV/MP3 is refused on Windows and macOS** (porter probe): `--dump-grains out.MP3` beside OUT `out.wav` passed the collision check on case-insensitive volumes and then replaced the just-written MP3 (or WAV). The check now folds case on Windows/macOS and stays exact on Linux; unit test `case_only_spelling_is_one_file_only_on_case_insensitive_targets`.
- **`--pick` with a number too big to fit says so** (porter probe): `--pick 99999999999999999999999999999999999999999` printed `--pick takes a number, not ...` in both `gk -e` and `gk lib`; an all-digit overflow now says `--pick is too large, not ...`, and a huge negative says `--pick must be >= 1, not ...` (shared `parse_pick` in `crates/gk-cli/src/lib.rs`). Test `pick_rejects_non_positive_values_and_names_the_number_error`.
- **`gk lib` integer flags too big to fit say so; an overflowing positive `--slice` clamps** (porter probe): `--clusters` and `--seed` with an all-digit overflow now print `--clusters/--seed is too large, not ...` instead of `takes an integer`; a negative overflow for `--slice` prints `--slice length must be above 0, not ...` like a small negative value, while a positive all-digit overflow (`--slice 999999999999999999999999`, with or without `ms`) is clamped to the source with the same `note:` as the script's `slice` instead of being called too large; the same `integer_word_negative` check backs `--pick`. Tests `lib_reports_out_of_range_integer_flags_as_too_large` and `an_overflowing_all_digit_slice_clamps_like_the_script`.
- **`gk lib --slice` names why a bare length is bad** (porter probe): `--slice 1e400`, `--slice nan` and `--slice inf` used to print only the generic `--slice takes LEN ms, /N or *N`; they now say `--slice length must be a finite whole number of ms, got ...`, `--slice 2.5` and `--slice abc` say a whole number of ms, and `--slice 0` / `--slice -5` say `--slice length must be above 0, not ...` (still exit 2), matching the script's `slice` notes. Test `a_malformed_slice_length_names_the_reason_like_the_script`.
- **Bad argument words name themselves** (porter probe): `gain abc`, `stretch abc`, `speed abc`, `backwards x`, `slice abc`, `pick foo` and `band abc def` used to print only the generic form note; each now names the bad word (and `band abc def` both words), even when extra words follow (`gain abc foo`, `backwards x y`, `pick abc def`, `band abc def foo`), matching the rest of the dropped-argument notes.
- **Short unknown operators get no nonsense suggestion** (porter probe): `zz`, `98`, `qq`, `中文` and `аа` suggested `ss` (two edits from a two-letter name), and `x` suggested `mix`. Two edits now need the longer of the two names to be at least four characters, so `sli` still suggests `slice` and `pik` suggests `pick`, while those short words get no `did you mean` hint. Test `two_edits_do_not_suggest_a_unrelated_two_letter_operator` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.
- **The REPL's unknown-command list names `:quit` like `:help` does** (porter probe): `:quit` already worked and `:help` listed `:q or :quit`, but `:foo` printed only `:q (quit)` in the command list. Same list now; test assertion in `an_unknown_colon_command_is_a_repl_error_not_a_script_line` (`crates/gk-cli/tests/lang_repl.rs`).
- **Short unknown REPL commands get no nonsense suggestion** (porter probe): `:zz`, `:98`, `:中文` and `:аа` suggested `:q` (two edits from a two-character command). The REPL now shares the operator rule (`gk_lang::close_enough_to_suggest`), so two edits need the longer name to have at least four characters; `:qu` still suggests `:q`, `:he` suggests `:help`. Test cases in `an_unknown_colon_command_is_a_repl_error_not_a_script_line`; `docs/language.md` says so.
- **A binary file passed as the script says it is not text** (porter probe): `gk run take.wav SOURCE OUT` (audio in the script slot) and `gk -e -` with binary stdin printed Rust's raw `stream did not contain valid UTF-8`; they now print `cannot read script PATH: it is not UTF-8 text (a script is text; pass audio as SOURCE, not as the script)` (and `the script from stdin` for `-`) with exit 2. Test `a_binary_script_file_or_stdin_says_it_is_not_text`.
- **A slice-only `mix` quote fills no implicit grid:** `grid 2 | mix "slice 100"` used to add a filled-grid layer because the quoted `slice` fell back to the implicit two-beat fill; a mix adds the quoted script's placements and slice is not a placement, so it now adds no grains, prints the grainless-mix note, and renders like `grid 2`. `mix "slice 100"` adds nothing (and `gk --record` / `placement_error` refuse it via `can_place`), while top-level `slice 100` still fills the implicit grid and `mix "slice 300 | pat tresillo"` still uses the slice length. Test `a_slice_only_mix_quote_adds_nothing_and_keeps_top_level_slice_fill`; docs/language.md `mix` says so.
- **An empty or grainless `mix` says it changed nothing** (porter probe): `grid 2 | mix ""` (also `grid 2 | mix "euclid 0 8"`, `grid 2 | mix "grid 1 | mute 1"`) printed only the `wrote ...` line, as if the mix had been accepted; it now prints `'mix ""' (statement 2): the quoted script is empty, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix "pat tresillo")` (or `the quoted script placed no grains`). An inner note (a dropped statement, an unused seed) or a whole-mix `stretch`/`band` the mix changed keeps its existing output; test `an_empty_or_grainless_mix_says_it_changes_nothing` (`crates/gk-lang/src/lib.rs`); `docs/language.md` says so.
- **A cut chained Ogg file keeps its complete earlier links** (porter probe): a chained Vorbis/Opus file whose second link is truncated or damaged used to fail with `Decode(...)` and write nothing; gk now drops the failed later link and decodes the complete earlier links, as ffmpeg 6.1.1 does (a half-cut second F1.ogg link adds 0 frames alone; the chain decodes the first link's 70560). A damaged first link is still an error. Test `a_cut_later_chained_ogg_link_keeps_the_complete_earlier_links`.
- **A filled grid stretched below one frame is refused instead of writing empty audio** (porter probe): `grid 1 fill | stretch 1e9` divided every filled slot to 0 ms and wrote a 44-byte zero-frame WAV and its MP3 with exit 0. It now exits 2 with `stretch is too large: the filled timeline rounds to 0 frames at R Hz (every filled slot is shorter than one frame); use a smaller factor`, mirroring `speed is too large`; a moderate stretch still renders the shortened filled timeline. Test `a_filled_timeline_stretched_below_one_frame_is_refused_not_written_empty` (`crates/gk-eval`).
- **The bot no longer calls YouTube's server-side bot check a private video** (gk-bot `3b9a067`): yt-dlp's `Sign in to confirm you're not a bot` is mapped to the new `link_blocked` message (English and Russian), saying YouTube is asking for a sign-in or bot check for this server and to try another link or send the file; the `link_private` text stays for genuinely private, age-restricted or members-only videos. Test `LinkErrorTests` in `test_self.py` (99 tests OK); `gk-bot.service` restarted and active.
- **`--record` takes are saved beside OUT, and docs/language.md now says so** (porter probe):
  the record docs described the take folder as `./recordings`; with `OUT=sub/out.wav` gk checks
  and creates `sub/recordings/` (and `OUT/recordings` when OUT is an existing folder), so a
  `recordings` file in the current folder does not block it (`sub/recordings` as a file refuses
  with `Record failed: sub/recordings is a file, not a folder; remove it or choose another folder`,
  exit 1), and a read-only `sub/recordings` refuses with `cannot write in sub/recordings: permission
  denied; choose a writable folder`. Docs corrected; no code change.
- **PATH lookups require an executable file** (porter probe): `gk repl --play` and
  `gk --list-inputs` treated any regular file named `ffplay`, `pw-record`, etc. as a usable tool,
  so a non-executable file on PATH was picked as the player/recorder and failed on every use
  (`cannot start ffplay: Permission denied`) instead of falling through to the next backend. Both
  lookups now check the executable bit (Unix) and skip non-executable files; commit 22b408c, test
  `a_non_executable_file_on_path_is_not_a_player`.
- **A folder in the script slot says it is a folder** (porter probe): `gk run . SOURCE OUT.wav` (or a
  symlink to a folder) opened the directory on Unix and failed on the first read with the raw OS
  phrase `cannot read script .: Is a directory` (Windows would say permission denied). It now says
  `cannot read script .: it is a directory, not a script file; give a script file path (gk run FILE
  SOURCE OUT.wav)` and writes nothing; test
  `a_directory_in_the_script_slot_says_it_is_a_directory_not_a_script` (`crates/gk-cli/tests/lang_script_errors.rs`).
- **A pipe/FIFO, device or socket in the script slot is refused instead of hanging** (porter probe):
  `gk run pipe.gk SOURCE OUT.wav` on a FIFO with no writer blocked forever in `File::open` (the
  same for `gk --record run`); a script file now must be a regular file and is refused before
  opening with `cannot read script …: it is not a regular file (a pipe, device or socket), not a
  script file; give a script file path or read the script from stdin (gk run - SOURCE OUT.wav)`,
  exit 2, before the source is resolved and without writing output. `gk run /dev/zero` gets the
  same refusal before being read up to the 16 MiB cap (piping `/dev/zero` to `-` or `gk repl` still
  hits the cap); a symlink to a regular script still works. Test
  `a_fifo_in_the_script_slot_is_refused_instead_of_blocking_the_open`
  (`crates/gk-cli/tests/lang_script_errors.rs`); README and `docs/language.md` updated.
- **A `gk repl` URL or search source downloads into `OUTDIR/downloads/` beside the takes**
  (porter probe): the REPL passed OUTDIR to `source::resolve` as if it were an output file, and
  the resolver takes that path's parent, so the source landed in the parent of OUTDIR
  (`takes/downloads/` for `gk repl URL takes/run`) instead of inside the folder the user chose;
  a writable OUTDIR with a read-only parent could then not download at all. The REPL now resolves
  against `OUTDIR/out.wav` so downloads go to `OUTDIR/downloads/`; test
  `a_repl_url_source_downloads_inside_the_outdir` (`crates/gk-cli/tests/lang_repl.rs`) runs a
  localhost server and pins the location. README and `docs/language.md` say so.
- **`gk --help` and source-directory errors name direct URL sources:** help said SOURCE is a
  "YouTube URL" and the directory errors said "give a file, a YouTube URL or search words",
  though README and `docs/language.md` document any `http(s)://` URL as a source (YouTube links
  are downloaded directly, other links are fetched as audio files). Help now says "a YouTube or
  direct `http(s)://` audio URL", and both error messages say "a file, a URL or search words".
- **`gk --list-inputs` refuses a partial command instead of listing over it** (porter probe):
  `gk --list-inputs song.wav`, `gk --list-inputs -e 'grid 1' song.wav`,
  `gk --list-inputs -e 'grid 1'`, `gk --list-inputs run s.gk song.wav`,
  `gk --list-inputs repl song.wav`, `gk --list-inputs lib song.wav` and
  `gk --list-inputs --record 1 -e 'grid 1'` listed the capture backends and exited, silently
  ignoring the incomplete positional words (only extras past OUT were refused). A partial form
  now exits 2 before the listing, with the same missing-argument message the command itself prints
  (`... SOURCE is missing OUT.wav ...`, `gk repl is missing SOURCE and OUTDIR ...`, the plain
  form's usage line, `gk --record`'s usage line, `gk lib SOURCE is missing OUT.wav ...`); no
  positionals and the full SOURCE/OUT pair still list (including `gk lib` and `--record` with a
  `.gk` file). Test cases in `list_inputs_refuses_extra_words_past_out_in_every_command_form`
  (`crates/gk-cli/tests/lang_flag_position.rs`); `docs/language.md` says so.
- **Bare `gk --list-inputs run` / `gk --list-inputs -e` print that command's own usage line**
  (oracle note on the previous fix): they printed the short `gk -e` list form while plain `gk run`
  prints `usage: gk run FILE SOURCE OUT.wav   (FILE - reads stdin)` and plain `gk -e` prints
  `usage: gk -e 'SCRIPT' SOURCE OUT.wav   (SCRIPT - reads stdin)`. Both now match exit 2; test
  cases added in `list_inputs_refuses_extra_words_past_out_in_every_command_form`.
