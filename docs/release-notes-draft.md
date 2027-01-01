# Release notes draft: what is new since rust-rc6

Draft for the owner to decide on. Nothing here is published or tagged. Each line names its evidence.
`rust-rc6` (pre-release) was cut by the operator at commit `ed74404`, published 2026-12-31T12:37:08Z;
the previous draft (what is new since rust-rc5, ending with the ranges wave and CI run 52957768228)
is what that release carried. This file starts again from `ed74404`.

## New since rust-rc6

- **Range-end snapping docs match the implementation** (`docs/language.md`): `100%` snaps to the
  nearest beat like any other edge; it clamps to the track end only when that beat is past the
  end. On a 4 s track with a 499 ms beat, `@ 0..100` ends at beat 8 (3992 ms), so a grain there is
  outside the half-open range while un-ranged `grid 1` places it; the unit test now pins both the
  clamp case and the inward-snap case.

- **Telegram bot runs the current gk (rebuild from master `dbc5e67`)** (gk-bot commit `d6a91f0`):
  the bundled binary was built from `9e7cc9e` before the inner-mix note ordering and `@`-before-`from`
  fixes, so a bot reply to `grid 1 | mix "grid 1 @ 0..0 | bogus 1" | grid 1 @ 0..0` reported inner
  statement 2 before statement 1. The rebuilt binary prints inner statement 1 then 2 (checked via
  `sandbox.sh ... bot.py --local`, `mix.mp3` 97846 bytes); `test_recipe_audio` 2 tests passed;
  `gk-bot.service` restarted active.

- **Notes inside `mix "..."` print in the inner script's written order** (`crates/gk-lang`):
  inner parse notes (an unknown operator) were appended before inner evaluation notes (an empty
  range), so `mix "grid 1 @ 0..0 | bogus 1"` reported inner statement 2 before statement 1,
  unlike top-level scripts. Both lists are now merged and sorted by statement number the same
  way `gk-eval` does for the top level; regression in `notes_are_reported_in_statement_order`.

- **`from` written before `@` is dropped instead of accepted** (`crates/gk-lang`): the range
  clause parser accepted `grid 2 from 0..25 @ 25..50` although the syntax is `@ A..B from C..D`.
  It now drops that statement with the existing `from needs a range before it (write grid 1 @
  0..25 from 50..75)` note; `docs/language.md` states the order and
  `bad_or_misused_ranges_drop_the_whole_statement_with_a_note` covers it.

- **GitHub Pages rebuilds when `crates/gk-lang` (or any crate) changes**
  (`.github/workflows/pages.yml`): the Pages workflow listed only `gk-web`, `gk-eval` and
  `gk-audio`, so the two `gk-lang`-only range-note commits stayed off the live wasm page. The
  trigger now covers `crates/**`, so the page cannot trail master on an unlisted crate.

- **A bad `from` range also keeps its own note on sources with no beat grid** (`crates/gk-lang`):
  with `grid 1 @ 0..50 from 0..200` on a 0.1 s beatless file, the valid `@` range's
  "the source has no beat grid to snap the range to" hid the bad `from` range. The evaluator now
  checks the beat-independent refusals of `from` (bounds, order, emptiness) before the `@`
  range's missing-grid error, while a bad `@` range still comes first; a valid `from` still
  reports the missing grid. Covered in
  `bad_from_range_reports_its_own_reason_without_a_beat_grid`.

- **Bad ranges keep their own note on sources with no beat grid** (`crates/gk-lang`):
  `resolve_range` returned "the source has no beat grid to snap the range to" before checking
  bounds, order or emptiness, so on a 0.1 s beatless file `grid 1 @ 0..120`, `@ 50..50` and
  `@ 2s..-5s` all blamed the missing grid. It now validates the beat-independent refusals first
  and reports the real reason (`outside the track (0..100%)`, `range is empty`, ...); a valid
  range on a beatless source still reports the missing grid. Covered in
  `resolve_range_checks_bounds_order_and_snaps_to_the_beat`.

- **`gk --record` refuses a ranged placement whose range is already outside the take**
  (`crates/gk-lang`, `crates/gk-eval`): `gk --record 10 -e 'grid 1 @ 0s..100s'` used to record
  the take and only then drop the statement, because the pre-check deferred every ranged
  placement to the measured beat. Ranges that fail bounds, order or emptiness against the
  requested take length for every beat now refuse before opening the mic, quoting that length
  (`outside the track (0..10.0s)`); a range that can fit for some beat (`@ 75..100` on a 2 s
  take) still defers to the measured beat. Regression test
  `ranged_placements_outside_the_requested_take_refuse_before_recording` in `gk-eval`.

- **A ranged statement that can never place no longer opens the mic on `gk --record`**
  (`crates/gk-lang`, `crates/gk-eval`): `has_ranged_placement` treated `euclid 0 8 @ 25..50` and
  `mix "euclid 0 8" @ 25..50` as ranged placements, so the pre-check bailed out and `--record`
  captured a take before refusing. It now counts only statements that can actually place; both
  scripts are refused before capture (`has 0 hits` / `added no grains`), while a ranged `grid`
  still defers to the measured beat. Regression test
  `ranged_placements_that_cannot_place_still_refuse_before_recording` in `gk-eval`.

- **Transform-only ranged scripts are no longer diagnosed against the synthetic pre-check source**
  (`crates/gk-lang`, `crates/gk-eval`, commit `54cf67d`): `gk -e` rejects a script with no
  placement that can place before reading SOURCE, by evaluating it on a synthetic 10 s / 500 ms
  track. A range clause needs the real track length and beat grid, so that evaluation leaked false
  notes: `gk -e 'backwards 0.5 @ 0s..100s'` on a 12 s track printed `outside the track (0..10.0s)`,
  and `backwards 0.5 @ 0..100` on a 0.1 s no-beat source printed `no grains start in that range`.
  `gk_lang::evaluate_with_notes_ignoring_ranges` now runs the pre-check with range clauses
  ignored (including inside `mix`), so the false synthetic range notes are gone while other
  notes are kept: `mix "bogus 1" @ 25..50` still names the unknown inner operator and a ranged
  transform before any placement still says it changes nothing; the refusal still says a
  placement is missing. Covered by
  `transform_only_ranges_are_not_resolved_against_the_synthetic_source` and
  `ranged_scripts_that_cannot_place_keep_their_non_range_notes` in `gk-eval`, and
  `transform_only_ranges_do_not_report_the_synthetic_precheck_track` in `gk-cli`.

- **Time stretch no longer panics on tiny grains at rates like 1.4** (`crates/gk-stretch/src/lib.rs`):
  `grid 1 | pat habanera | pick onset | speed 1.40` on the click fixture panicked at
  `stretch_stream` (`phase vocoder reads analysis frames in order`, exit 101): the time-step count
  with `ceil(n_frames / rate)` can add a step whose frame index rounds to the frame one past the
  spectrogram (`n_frames = 21`, `15 * 1.4 = 21`). The vocoder now reads the zero pad frame librosa
  uses at that step, so the script renders (47 grains, 269494 frames, exit 0); regression test
  `last_step_past_the_last_frame_reads_silence` in `gk-stretch`.

- **Web "An example" no longer generates a dropped slice or no-op ranges** (`web/examples.js`):
  the slice list included `*0.5`, which gk drops (`slice *N needs N as a positive whole number`),
  and a generated range could land on a `slice` before its placement or on a `grid` that a later
  `pat`/`euclid`/`poly` replaces, giving a range that changes nothing. `*0.5` is gone and ranges
  go only on statements that act; `web/test/examples-explain.test.mjs` covers both.

- **`docs/language.md` no longer shows `pat +g,g,g` as a literal script**: the operator summary
  wrote the additive-meter placeholder in a code span, so a reader copying it got gk's note
  `unknown pattern "+g,g,g": "g" is not a group size`. It now reads `pat +G,G,G` (whole-number
  group sizes), matching the real example `pat +2,2,2,3` and `gk patterns --help`.

- **Script notes print in written statement order** (gk-eval `notes_in_statement_order`, commits
  `67b85e0` and `bda385b`): parse notes (unknown operator, malformed or unsupported range, `from`
  misuse) were prepended to the run's notes, so an evaluation-time drop of an earlier statement
  printed after a later parse drop. `gk -e 'grid 2 | grid 2 @ 0..0 | bogus 1'` reported statement 3
  before statement 2; now statement 2 prints first, and notes without a statement number (a
  `stretch` pile-up, the note-cap summary) stay after the per-statement notes. `bda385b` closes
  two remaining order gaps: an inner-mix note (`statement N's inner mix: <inner note>`) sorted by
  the inner statement number instead of the outer `mix` statement N, and written text containing
  `(statement ` could win over the note's own suffix; the wrapper's outer number now wins and the
  note uses its last `(statement N` suffix. Documented in `docs/language.md` "Errors and notes";
  unit test `notes_are_reported_in_statement_order` in `gk-eval`, extended for inner mix and
  quoted text. Rust CI run 52999893699 (bda385b) and Pages run 52999893590 passed.

- **Telegram bot runs the current gk (rebuild from master `778e24e`)** (gk-bot commit `e287ff5`):
  the bundled binary was built from `8a4caa8` before the statement-order fixes above, so a bot
  reply to `grid 2 | grid 2 @ 0..0 | bogus 1` printed statement 3's note before statement 2's;
  the rebuilt binary now prints them in written order (checked with `bot.make_mix`: notes for
  statements 2, 3, then the inner mix of statement 4). `test_recipe_audio` now accepts ranged
  recipes that move only the grains inside their range (`pick random @ 25..50` changes only those
  grains, not all of them), while un-ranged recipes still must move 90% of grains; `test_self`
  111 tests and `test_recipe_audio` 2 tests passed; `gk-bot.service` restarted active.

- **Telegram bot keeps an edit copy command whole under the 256-character copy limit** (gk-bot
  commit `f15db76`): a result's edit button is a copy-text button, and Telegram caps `copy_text` at
  256 characters. `commands.py` accepts scripts up to 300 characters, so for a long user script
  (e.g. 238 characters before the edit) `edit_command` was 255+ characters and `copy_button` cut
  it at 256 in the middle of the statement, losing the edit entirely; `script_edit` now offers an
  edit only when the full `gk: … | edit` command fits in 256 characters (trying the shorter
  `stretch 0.8` when `backwards 0.25` does not fit, and offering no edit otherwise). Verified:
  the 11-statement script whose backwards edit is 259 chars gets `stretch 0.8` and its copy text
  ends `| stretch 0.8`; an even longer script gets no edit button; sandboxed `bot.py --local`
  renders the long script (289689-byte `mix.mp3`, `dropped []`); `test_self` 110 tests OK (new
  test `test_edit_is_never_cut_by_the_copy_text_limit`); service restarted active.

- **Telegram bot suggestions keep a full-track `grid` when using ranges** (gk-bot commit
  `1b80393`): `suggestions.scripts()` could put `@ 25..50` / `@ 50..100` on `grid`, the only
  placement in a suggested script, and on a short source (e.g. a 1.2 s clip) the range snapped to
  an empty range and was dropped, so the suggested button's script placed no grains and failed;
  6 of 116 unique generated suggestions failed on a 1.2 s source. Ranges now go on `pick` /
  `backwards` (the grid stays whole-track), and the `ranges` exploration shows `@` and `from` on
  `pick random @ 50..100 from 0..50`; `how_ranges` says "placement or pick". Verified on the
  1.2 s source: all 132 generated suggestion and exploration scripts render (0 failures); the
  sandboxed `bot.py --local` run of the new exploration writes a 30137-byte `mix.mp3` with
  `dropped []`; `test_self` 109 tests OK (new test keeps the grid unranged).

- **Telegram bot fills a ranged plain `grid` like any other plain grid** (gk-bot commit
  `7e4bb49`): `commands.fill_grids` only matched `grid` / `grid N`, so a script typed on Telegram
  with a range, `grid 4 @ 75..100`, stayed unfilled and placed no grains on a short source (the
  whole-track `grid 4` became `grid 4 fill`). The bot now inserts `fill` before `@ …` / `from …`
  as well; verified with `bot.py --local` in the sandbox: `grid 4 @ 75..100` is sent as
  `grid 4 fill @ 75..100` and writes a 78411-byte `mix.mp3`. `test_self` covers ranged grids
  (closed, open from, attached `@`) and leaves already-filled statements alone.
- **Telegram bot accepts standalone `pick random`, `pick onset` and `band raw` scripts** (gk-bot
  commit `ef3f86c`): those argument words were missing from `COMMAND_WORDS`, so a single statement
  without `|` such as `pick random @ 25..50` fell through the legacy reader and was reported as
  not understood instead of reaching gk. Now `commands.script_words` keeps them whole (with or
  without a range or `from`), and `test_self` covers the single-statement ranged forms.
- **Telegram bot keeps a single-statement script with an inline `#` comment** (gk-bot commit
  `a75ccc7`): `grid 4 @ 25..50 # last quarter` failed the command-word check because the comment
  words were read as arguments, so the statement was dropped and the bot ran a default
  `grid 1 fill` instead. Comments outside quotes are now stripped before the check (`pat "x#x#"`
  keeps its hits); verified with `bot.py --local` in the sandbox, and `test_self` covers both.

- **Telegram bot keeps decimal and exponent numbers in single-statement scripts** (gk-bot
  commit `25e105b`): the command-token check only accepted digits-then-dot numbers, so a lone
  statement such as `backwards .5`, `speed .9` or `gain .5` fell through to the legacy reader
  and became a full `slice *1 | grid 2 | pick random | backwards 0.5` preset, while
  `grid 2 @ .25..50` silently became `grid 1` with its range dropped. The reader now accepts
  every number form gk parses (`.5`, `1.`, `5e-1`, signed values, attached `ms`/`%`/`s`/`b`
  units, `/N` and `*N` even when gk will refuse them with its own note); verified with
  `bot.py --local` in the sandbox: `grid 2 @ .25..50` is sent as `grid 2 fill @ .25..50`,
  drops nothing and writes a 145493-byte `mix.mp3`; `test_self` covers the forms, 105 tests OK.
- **Telegram bot no longer crashes on a comment-only caption** (gk-bot commit `31222dd`): a
  file or link sent with a caption that is only a `#` comment (for example `# icon`) left
  `looks_like_command` with no words after stripping comments and raised `IndexError` in the
  upload handler. It now returns `False` for an empty stripped caption, so the upload is queued
  for analysis like any other prose caption; reproduced through `guest.Guest.on_message` before
  the fix and verified after (`test_self` covers `# icon`, `#` and leading spaces, 104 tests OK).

- **Telegram bot keeps `0` rest slots in single-statement patterns** (gk-bot commit `faf485e`):
  `0` is one of gk's rest glyphs in a slot string (`. - _ 0`), but the bot's command token check
  listed only the other pattern characters, so a standalone `pat x0.. @ 25..50` fell through to
  the legacy reader, which kept `pat x0..` and silently dropped the range (running the whole
  track), while a quoted pattern with a space (`pat "x0.. x..0"`) lost the statement entirely.
  The token check now includes `0`; verified with `bot.py --local` in the sandbox:
  `pat x0.. @ 25..50` is sent as `pat x0.. @ 25..50` with `dropped []` and writes a 289689-byte
  `mix.mp3`; `test_self` covers unquoted, quoted, ranged and `cyc` forms (106 tests OK).

- **Telegram bot accepts `pat list`** (gk-bot commit `33869ca`): `docs/language.md` documents
  `pat list` as a statement gk answers with the built-in pattern table, but the bot's command
  token check lacked `list`, so the message was treated as a prose caption and never reached gk.
  `list` is allowed as a statement token without joining the leading-word vocabulary, so a
  caption starting with "list" stays a caption; `test_self` covers both (107 tests OK) and the
  service was restarted.

- **Telegram bot accepts quoted slot patterns with rest-only groups** (gk-bot commit `8a669cf`):
  gk ignores spaces and separators inside a slot string, so `pat "x.. ..."` is valid (`...` is a
  rest-only group), but the bot's command token check required a hit glyph in every token, so a
  single-statement script fell through to the legacy reader and the statement (or its range) was
  lost. Rest-only slot tokens now stay in the script; verified with `bot.py --local` in the
  sandbox: `gk: pat "x.. ..."` runs as `pat "x.. ..."` with `dropped []` and writes a 300974-byte
  `mix.mp3`; `test_self` covers quoted groups with spaces, separators and ranges (108 tests OK).

- **Telegram bot keeps a single `mix` statement with escaped inner quotes** (gk-bot commit
  `6a000ca`): gk accepts a quoted mix script whose inner quotes are escaped, such as
  `mix "pat \"x..\""`, but the bot's command token check rejected the backslash and treated the
  lone statement as prose, so the bot queued the audio instead of rendering the mix. Escaped
  quotes are now unescaped before the token check; verified with `bot.py --local` in the sandbox:
  the script runs as `mix "pat \"x..\""` with `dropped []` and writes a 300974-byte `mix.mp3`;
  `test_self` covers single-statement mixes with escaped quotes and a quoted prose caption (111
  tests OK), and the service was restarted.

## Open for the owner

- **Ranged `stretch` rule** (owner answer pending; proposed in `docs/language.md` "Open questions for
  operator", not built): scale the start times of grains in the range about the range start
  (`t' = A + (t - A) / R`), leaving grains outside the range untouched; gaps or overlaps can appear
  at `B` and the output does not grow past the source. The alternative is a splice-like stretch that
  shifts everything after `B` and changes output length. Ranged `stretch` stays dropped with a note
  until the operator answers.
- **Ranged `slice` semantics** (operator to confirm; pinned as a transform on already-placed grains):
  `slice 250 @ 25..50 | grid 1` sets length only on grains starting inside the range and does not set
  a slice for the later `grid` (the ranged slice selects no grains there, and the grid uses the
  earlier slice setting). The alternative is per-range slice settings for later placements.

## What does not work yet

- **YouTube download** still fails for some videos from this host; last re-tested 2026-12-31 on the
  release binary built from code HEAD `be9d51d`: `jNQXAC9IVRw` now downloads and renders (exit 0 in
  12.6 s, `Me at the zoo.m4a`, 75 grains) and the search `me at the zoo` with `--pick 1` downloads
  and renders (exit 0, `me at - the zoo.webm`), while `9bZkp7q19f0` exits 2 with
  `download of 9bZkp7q19f0 failed: ANDROID: GET https://…/videoplayback…`. Earlier: 2026-12-25
  `jNQXAC9IVRw` exited 2 in 5 s on ANDROID, IOS and ANDROID_VR while `dQw4w9WgXcQ` worked (122 s),
  and a 12-23 sample of 14 public videos refused 13. No code change between the two `jNQXAC9IVRw`
  results; the refusals are YouTube-side. The PO token stays out of scope per the 12-08 ruling.
  Standing commitment (`docs/rust-port.md`).
- **Long sources (issue #986):** the renderer holds the whole source and the whole render in memory,
  so time and memory grow with source length; keep sources modest on the 5 GiB plant (the bot already
  trims sources to 25 minutes).
- **Cross-target builds:** the host lacks the C cross toolchain, so musl, Windows and macOS checks
  are UNKNOWN locally; CI is the authority (run 52957768228 for `6c1f12b` passed all five targets).
- **Parity:** all 143 rows in `docs/parity-matrix.md` are verified or dispositioned (oracle
  `0179636`, 2026-12-22); no open row.
