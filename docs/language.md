# gk language: reference (v1, rev 5)

Status: implemented v1 reference, revised after oracle's skeptic review (973d480). Every operator below runs
through `gk -e`, `gk run` and `gk repl`. Ranges (`@ A..B`, `from C..D`) are a section below
(2026-12-25): ranged placements (`grid`, `euclid`, `pat`, `poly`, `mix`), ranged transforms
(`pick`, `backwards`, `speed`/`ss`, `snap`, `gain`, `mute`, `mirror`, `slice`), `from C..D`
material windows and ranged `band` (a per-grain override) are implemented; ranged `stretch` is
dropped with a note pending the operator's rule. The legacy `amc` command line, TUI and cutter were removed on
2026-12-16; the script language, REPL and browser build are the whole program. Decided points are marked
**decided**; the earlier open questions and their resolutions are listed at the end.

## The model

A script takes one source and produces one **edit list**: a sequence of grains, each with

- `out_ms`: where it lands in the output,
- `src_ms`: where it is read from in the source,
- `reversed`: whether it plays backwards,
- `speed`: per-grain speed, 1.0 unless `speed` (legacy alias `ss`) or `snap` sets it,
- `gain`: per-grain amplitude factor, 1.0 unless `gain` sets it.

`--dump-grains` logs the edit list for every script: one line per grain, no header, three
space-separated whole numbers `place_ms source_ms reversed`, where `reversed` is `0` for forward and
`1` for backwards (checked on the release binary from HEAD 6f4eeda, 2026-12-25: `grid 1 | pat tresillo`
writes `0 0 0`, `383 383 0`, ...; `| backwards` writes `... 1`). The log is a
projection of the render plan; it keeps three columns (oracle, 2026-12-15, "Open questions"), so `speed`,
`snap`, `band`, `acc` and `gain` change the render without changing the log.

**One edit list, one renderer (decided 2026-12-09; current after the 2026-12-16 amc removal).** A script
evaluates to `gk_lang::Edit` (place/source time, reverse, grain length and taper, speed, accent, gain) and
`gk_eval::render` plays that list; `gk -e`, `gk run`, `gk repl` and the wasm `gk-web` build share it. `gk lib`
is a separate tool with its own slot grid: it builds `gk_grains::Edit` rows and `gk_mix::render_lib` plays
them, because the walk needs measured clusters and its own reverse stream. The removed legacy amc modes
(`rw`, `q`, `poly`) are no longer rendered; `gk_grains::plan_rw` remains only for the hallucination-grid test.

**Channels:** one edit list is shared by all channels. Each grain reads the same source position on every
channel (`gk-mix/src/lib_plan.rs`: every channel reads the same position), and its `out_ms`, `src_ms` and
`reversed` do not depend on the channel. The legacy per-channel draw (`gk_grains::plan_rw_channels`) is no
longer called by any mode; the removed 2026-12-16 `rw` mode was its only user.

## Common wishes (quick answers)

What to write for the things people ask first (novice LANGUAGE/DOCS #2736):

- **Slower** (hits further apart, longer output): `stretch` below 1 (`stretch 0.5` is half speed).
  `stretch R` is the speed factor, not a length factor: **R > 1 is faster and shorter, R < 1 is slower
  and longer** (`stretch 2` is twice as fast).
  `speed 0.5` changes only each grain's playback (pitch kept), not the hit times: `speed 0.5` makes grains
  sound longer, `stretch 0.5` makes the mix slower. For slower *and* longer grains, use both.
  `stretch` never changes the grain count: it moves the same grains further apart (or closer). For
  fewer hits change the placement (see **Sparser**); different placements have different counts on
  the same source (`grid 2 | pick random` is 12 grains on the click fixture, `euclid 2 8` is 48).
- **Faster**: `stretch 2` (whole mix) or `speed 2` (per grain).
- **Sparser** (fewer hits; larger K = more hits, smaller K = fewer): smaller K in `euclid K N` (`euclid 3 8`
  -> `euclid 2 8`: fewer hits per cycle), a longer `grid N` window when no later
  placement replaces it (`grid 1` -> `grid 4`: a quarter as many grains), a longer cycle for the same pattern
  (`pat x... cyc 2` halves `pat x...`), or `mute 1` to drop beat 1 of each cycle
  (`grid 2 | pat tresillo | mute 1`). A `grid` before `pat` changes nothing because `pat` replaces its list
  (`grid 4 | pat x...` and `grid 2 | pat x...` produce the same grains).
  The absolute counts quoted in this section are for the committed 120 BPM click fixture
  (`tests/reference/seam2_click_120bpm_22050.wav`, ~12 s): there `euclid 3 8` -> `euclid 2 8` is 71 -> 48,
  `grid 1` -> `grid 4` is 24 -> 6, `pat x... cyc 2` is 24 -> 12, and `grid 2 | pat x...` is also 24
  (the grid before `pat` adds nothing: `pat` replaces its list).
  A longer source has more beats and therefore more grains, but the ratios stay the same; compare a script
  with itself on one source, not its counts with another's.
  There is no `sparse` operator; `sparse` is dropped with a note saying the same (see `euclid` and `pat` below).
- **Denser** (more hits): larger K in `euclid K N` (`euclid 5 8`: 118 grains on the click fixture), a shorter
  cycle (`pat tresillo cyc 1`), a shorter `grid N` window (`grid 1`), or `grid 1 fill` to pack grains across
  each beat window.
- **Longer or shorter grains**: `slice LEN` before the placement, e.g. `slice 400 | grid 1`.
- **Louder (that sticks)**: every export is loudness-normalized, so a `gain` on the only layer is undone on
  export. To make the file itself louder or quieter, set the normalization target in the environment:
  `GRAINNEUKELN_TARGET_DBFS=-6 gk -e 'grid 1' song.mp3 out.wav` (default -16 dBFS RMS); the peak ceiling is
  `GRAINNEUKELN_PEAK_DBFS` (default -1 dBFS, finite numbers only, invalid values keep the default). The peak
  ceiling wins when it cannot give enough headroom: the target is not reached, and gk prints a `note:` on
  stderr naming both variables and the RMS it did reach (raise `GRAINNEUKELN_PEAK_DBFS` to go louder). There is
  no `volume` or `louder` script operator. `gain` is for balance inside a mix or between grains, e.g.
  `grid 1 | pat tresillo | mix "pat bembe | gain 0.5"`.
- **Reverse the sound, not the rhythm**: `backwards` (each grain plays backwards, hits stay); `mirror`
  reverses the order of hits.
- **Two rhythms at once**: `mix "pat bembe"` (layers add up, same time doubles) or `poly 4 against 3` (phasing).
- **Band-pass / fit-to-slot** (rarely wanted, listed for completeness): `band LOW HIGH` filters every grain;
  `snap` stretches each grain to its slot.
- **Different grinds in different parts**: add `@ A..B` to a statement (`grid 1 | pat tresillo |
  grid 4 @ 75..100 | backwards 0.5 @ 25..50` keeps the tresillo opening, makes the last quarter
  sparser and reverses grains starting in the second quarter). `@ A..B` is percent of the source
  unless the edges carry `s` (seconds) or `b` (beats); edges snap to the beat grid. Material
  operators can add `from C..D` to read another part: `grid 1 @ 0..25 from 50..75`. A bad range
  drops the whole statement with a note. See **Ranges** below.

## Syntax

- A script is statements separated by `|` (one line) or by newlines (a file). `#` starts a comment to the
  end of the line. **decided:** no braces and no nesting in v1; the one place a script sits inside another is
  the quoted argument of `mix`, which is one level deep. Every statement is one
  line of the form `operator arguments`.
- `;` is not a separator outside a quoted slot string: a statement holding one is dropped with the
  note "';' is not a separator", and the rest of the script runs. Write `grid 2 | pat tresillo`, not
  `grid 2; pat tresillo`. Inside a quoted slot string `;` is one of the ignored separators instead
  (see below).
- A leading UTF-8 BOM (Windows editors often save one) is ignored in script files, on stdin (`gk -e -`,
  `gk run -`) and in `gk repl`, so the first statement is not dropped as an unknown operator. Windows
  (CRLF) and classic-Mac (lone CR) line endings separate statements and end comments exactly like LF,
  in script files and on stdin; `gk repl` also reads CRLF and lone CR as line ends, so `:q` on a
  CR-separated line quits rather than being evaluated as a script line.
- A NUL byte is not script text: `gk -e -`, `gk run FILE` and `gk run -` refuse a script containing one
  with exit 2, naming its line (`the script contains a NUL byte on line 2: a script must be plain text ...`)
  before resolving SOURCE or writing anything; `gk repl` drops that line with a note and goes on, like a
  line with invalid UTF-8 (test `a_nul_byte_in_a_script_is_refused_as_text_naming_its_line` in
  `crates/gk-cli/tests/lang_stdin.rs`).
- A `|` inside a double-quoted string does not separate statements. Quote a slot string only when it has a
  space or a `|`: `pat "x..x | x.x."` needs the quotes (one pattern, two bars), `pat x..x..x.` does not.
- Inside a double-quoted string, `\"` is a literal quote and `\\` a literal backslash; both the outer script
  and the quoted argument of `mix` use this escaping, so `mix "grid 1 | mix \"pat bembe\""` stays one script
  and the inner mix is refused as a nested mix rather than split at the quote (f75c8c4). A quote escaped
  by an odd trailing backslash does not close the string: `pat "x..x\"` and `mix "grid 1\"` are reported
  as having no closing quote, while `mix "grid 1\\"` is closed and its inner script is `grid 1\`. An
  unescaped quote earlier closes the string too, so `pat "x..x"x"` and `mix "grid 1"x"` leave the final
  quote opening a new string and are reported as having no closing quote (2026-12-22).
- Inside a quoted slot string `#` is a hit, not a comment: `pat "x#x#"` is four hits, while
  `pat x..x # x..x` is the pattern `x..x` followed by a comment. Hits are `x X 1 # o`, rests
  `. - _ 0`; spaces, `|`, `,` and `;` are ignored there as bar or group separators, so
  `pat "x..x | x.x."` is one 8-slot pattern (two bars) and `pat "+2;2;3"` is the same meter as
  `pat +2,2,3`. A quoted slot string holding only those separators is dropped with `has no slots`
  (the same separators list `gk patterns --help` prints).

```
grid 2 | pick random | backwards 0.2 | stretch 0.9
```

```
slice 250 env 8      # ONE statement (not two): 250 ms grain, 8 % taper; env is not a setting of its own, so write it after slice; put this line BEFORE grid/poly/euclid so it reaches them
grid 1
euclid 3 8
```

**Numbers are bare (decided, answers LANGUAGE #1099).** `slice 250` is 250 ms, `env 8` is an 8 % taper,
`seed 42` is a plain integer. `/2` and `*2` are beat fractions (half a beat, twice a beat). The bare number is the form
to write: `slice 400` and `env 12`. The program also accepts the suffixes `slice 400ms` and
`env 12%`, so an old habit runs as meant; the suffix is attached, and `slice 400 ms` or `env 12 %` is
dropped with a note to attach it. The docs do not promise them: write the bare number.
A malformed `slice` (`slice 250%`, `slice 0`, `slice 250 env 200`) is dropped with a note that says the slice is
unchanged (before this it was dropped silently, novice finding 2026-12-10). Extra words after a complete slice
followed by another operator (`slice /2 grid 2`) are two statements missing a separator, and the note says to write
`slice /2 | grid 2` or put them on separate lines; other extra words after a valid slice setting
(`slice 250 foo`, `slice /2 40`, `slice 250 env 8 foo`) name the first extra word and suggest the
valid rewrite (`write slice 250`), and a bad length or `env` before them still names that word
(`slice 250 env abc foo`).
A length word that is non-numeric, non-positive, fractional, non-finite, or an unusable `/N` is named before the `env` value (`slice abc env 200`, `slice 0 env 60`, `slice 1e400 env 99`, `slice /0 env xyz`).
A `slice` longer than the source (`slice 999999999999` on a 24 s file) is clamped to the source's length, so it
plays to the source's end, the same bytes and the same output length as a slice that fits, and the run says so with a
note. A positive all-digit length too large for a 64-bit integer (`slice 999999999999999999999999`,
`slice 999999999999999999999999ms` or `slice *999999999999999999999999`; `*N` takes the number as a
prefix, so `slice 999999999999999999999999*` is dropped as malformed) is such a long slice, clamped the
same way, not a malformed form. A relative
`slice /N` that is unusable says why rather than the ordinary form note: `N` not above 0
(`slice /0`, `slice *0`) or not a whole number (`slice /abc`), and a `/N` too tiny to round to 1 ms
(`slice /2001`, `slice /999999999999999999999999`) says it is shorter than 1 ms. The 1 ms check uses the beat
actually in effect: the parser validates `/N` against a 1000 ms unit (so `/1021`..`/2000` survive parsing), and
the run drops a `/N` that rounds to 0 ms at the real beat (e.g. `slice /1500 | grid 1` at a 510 ms beat) with
the same note instead of silently keeping the old length; a slice dropped there leaves the grain length alone
and, on its own, places nothing (no implicit filled grid). An `env` value too large
for a 64-bit integer is named with the 0-50 range like any other out-of-range `env` (novice findings PROGRAM #1442, 2026-12-11, and #2269: the note was printed but the grains kept the huge
length, so `slice 5000000 | grid 1` on 24 s took a minute and 1.3 GiB before it finished). That length note is only
printed when the slice is before a placement or a later placement that places grains consumes it; a clamped
slice after the last placement prints only the position note that it comes after the placement (PROGRAM #2718).
A script that ends up placing no grains (a zero-hit `euclid 0 8`, a `mute` that takes every grain, a `mix`
that adds none) prints no length note either, since nothing plays to the source's end. A `mix` whose inner script is dropped or empty does not consume the slice, so the position note still prints
and the bytes stay the earlier placement's. The position note names the placement whose list actually plays:
`grid 2 | pat tresillo | slice 250` says the slice comes after `pat` (which replaced the grid's list), and
`pat tresillo | grid 2 | slice 250` after `grid`. A zero-hit `euclid 0 8` is a real placement that empties the
list: it prints the position note and the run stops with "the script placed no grains: 'euclid 0 8' has 0
hits (a rest; write hits > 0 for grains); nothing written".
`stretch R` takes a plain speed factor: R > 1 is faster and shorter, R < 1 is slower and longer
(`stretch 0.5` is half speed, 0..1 and above), and `backwards` takes a plain
probability (`backwards 0.2` is 20 %, 0..1): neither is ms or %. The operator table says this for each row.
`stretch` moves grains later but never shortens them: the output is as long as the source or the last
grain, whichever ends later, so nothing placed past the source's end is silently lost (space is padded
with silence). The one exception is a list made only of filled slots (`grid 1 fill`), whose length is
the fills' own: they follow `stretch`, so that output is exactly the filled timeline.

The first L3 step runs: `gk -e 'SCRIPT' SOURCE OUT.wav` evaluates a one-line script and `gk run FILE SOURCE OUT.wav`
runs a script file; both write OUT.wav and OUT.mp3 and print a note for each dropped statement, before the `wrote ...` summary so the note is not hidden under a success line (novice PROGRAM #2732). An OUT ending in `.wav` or `.mp3` (case-insensitively: `Friend.WAV` gives `Friend.WAV` and `Friend.mp3`) keeps that name for the matching file and replaces the extension for the other (`friend.mp3` gives `friend.mp3` and `friend.wav`); an OUT that is an existing folder (including `existing/` and `existing/.`) gets `out.wav` and `out.mp3` inside it; any other OUT name gets the two extensions (a folder-style OUT that does not exist yet is not created as a folder: its trailing separator or `/.` is trimmed and the name gets the extensions, so `newdir/`, `newdir//` and `newdir/.` write `newdir.wav` and `newdir.mp3` beside the would-be folder, and `a/b/` writes `a/b.wav` and `a/b.mp3` creating `a/`; write `newdir/out.wav` if you want the folder created). A missing folder before `..` resolves lexically too: `missing/../out.wav` writes `out.wav` and creates no `missing`, and the folder-style `missing/../victim.wav/` still refuses an existing `victim.wav` as a file instead of replacing it. A missing parent folder of the output file is created automatically, so a misspelled folder name is created rather than reported as an error (check the `wrote ...` paths if you did not mean to make a folder). A folder-style OUT ending in `..` (`newdir/..`) resolves lexically to the folder it names (`newdir/..` is `.`): an existing folder gets `out.wav`/`out.mp3` inside it and no `newdir` is created, while a missing one gets its stem (`newdir.wav`), instead of writing `newdir/...wav`. An OUT written as a folder (a trailing separator, `/.` or `/..`) that names an existing file or broken symlink (`out.wav/`, `out.wav/.`, `out.wav/..`, `broken/`) is refused with exit 2 (`out.wav is a file, not a folder; remove it or choose another name`) before any audio is written or replaced, in `gk -e`, `gk run`, `gk lib` and `gk --record`. An output path that can only fail (a file or broken symlink where the output folder must be, a directory at OUT.wav or OUT.mp3, or a read-only output folder or nearest existing ancestor) is refused with exit 3 (`UNKNOWN: cannot write PATH: ...`) before SOURCE is resolved in `gk -e`, `gk run` and `gk lib`, and before the mic opens in `gk --record`, so a download, search or render does not run first; a read-only output folder says `permission denied; choose a writable folder`.
`--dump-grains PATH` to either to write the edit list as `place_ms source_ms reversed` lines (the grid modes' columns),
which is what the golden files in `tests/reference/gk_lang_*_golden.tsv` are diffed against. A missing folder
for the grain log is created, and a grain-log path naming a folder (`--dump-grains dumps/`, `dumps/.`, `dumps/..`, `.` or `..`), an existing directory, or a path under a file or broken symlink is refused before the source is resolved and before any audio is written or replaced because it names a folder, not a file (write `dumps/log.tsv`; a missing folder before `..` resolves the same way, so `missing/../log.tsv` writes `log.tsv` and creates no `missing`); a read-only folder is refused with `cannot write grain log PATH: permission denied; choose a writable folder`, and a missing folder whose nearest existing parent is not writable is refused with `cannot write grain log PATH: folder DIR does not exist and cannot be created because PARENT is not writable; create the folder first or choose a writable folder`, exit 3; the checks run before reading the script in `gk -e`/`gk run`, before resolving SOURCE in `gk lib` (so a search or download does not run), and before opening the mic in `gk --record`. The output names are chosen before the grain log's folder is created (`OUT take --dump-grains take/out.wav` writes `take.wav`/`take.mp3` and the log inside `take/`), and a grain log path that names an output file, lies inside one (`--dump-grains take.mp3/log.tsv`) or would contain one (`OUT dir/out.wav --dump-grains dir`) is refused with exit 2 before anything is created (`refusing to overwrite the output ...`). A second `--dump-grains` in one command is refused with exit 2 (one log per run).
The WAV and MP3 are written to hidden staging files beside the targets and moved into place only after both
encodings succeed; existing targets are moved aside first and restored if the second move fails (for example
a locked WAV on Windows), so a blocked path names that path and neither file is replaced (exit 3); a folder component that is a file or a broken symlink is named (a broken symlink says where it points). An existing FIFO, device or socket at OUT.wav/OUT.mp3 or at the grain-log path is refused with exit 3 (`cannot write ...: it is not a regular file (a pipe, device or socket); remove it or choose another path`) before any audio is written: the staging rename would otherwise replace the FIFO with a regular file or report the device's parent folder as a permission problem, and a FIFO or device is left untouched (also checked before `gk --record` opens the mic).
The grain log is staged beside its target before any audio is written: a blocked log path names the log and
leaves existing audio untouched, and a failed output write leaves no log and removes the staged log (exit 3).
Example:
`gk -e 'grid 1 | pat tresillo | snap' song.mp3 out/tres.wav`. **Decided out of v1 (oracle, 2026-12-17):** per-stream band ratios (`pr` bands) and a second source (`source2`): one render-wide `band LOW HIGH` (last wins, `band raw` clears it, shared with `mix`), one source per script. The legacy `amc` command line was removed on 2026-12-16, so the script forms in the table below are the only surface.
Both also read the script from stdin when the argument is `-`: `gk -e - SOURCE OUT.wav` and `gk run - SOURCE OUT.wav`
(the same holds with `--record`: `gk --record -e - OUT.wav` and `gk --record run - OUT.wav` read the script before the mic opens, so a bad script refuses before a take is recorded)
(checked 2026-12-12: `printf 'grid 1 | euclid 3 8\n' | gk run - …` writes the same 71 grains as the inline script).
A script file, stdin script or `gk repl` line is capped at 16 MiB (`MAX_SCRIPT_BYTES`): a larger file or line (including an endless device such as `/dev/zero` piped to `-` or the REPL) is refused with exit 2 (`cannot read script …: the script is larger than 16 MiB …`, or `cannot read the script line: the line is larger than 16 MiB …` in the REPL), before the source is resolved and without writing output (the REPL writes no take for the refused line). A script file must be a regular file: a pipe/FIFO, device or socket is refused before opening with `cannot read script …: it is not a regular file (a pipe, device or socket), not a script file` (exit 2, before the source is resolved), so `gk run` on a FIFO with no writer no longer blocks forever in the open (use `-` to pipe a script), and `gk run /dev/zero` is refused the same way instead of being read up to the cap. A run keeps at most 100 notes per source (`MAX_SCRIPT_NOTES` in `gk-lang`), counting dropped-statement notes and evaluation notes together: after the first 100 a single final note says `N more note(s) not shown: the script has more than 100 notes; fix the first ones or split the script`, while every statement is still counted for statement numbers and dropped-statement checks. A script of many statements is scanned once (a transform-before-placement note does not rescan earlier statements), so a 1 MiB script of repeated statements no longer takes quadratic time. Statements are streamed from the script text without building a list of strings first, so even a 16 MiB script of junk statements stays bounded by the input's own size (about 41 MB peak RSS) and still ends with the note cap and the no-grains refusal. A script may keep at most 100,000 valid statements in total (`MAX_SCRIPT_STATEMENTS` in `gk-lang`), counting the statements of each quoted `mix` script together with the outer statements: the next valid statement makes the whole script refused with exit 2 (`the script has more than 100000 statements; split it or use fewer statements; nothing written`) before the source is resolved and without writing output, including `gk --record` (before the mic opens) and a `gk repl` line (no take written), instead of keeping millions of parsed statements in memory (a 16 MiB single-line script of `mirror|` repeated was 2.4 million statements and peaked at 868 MB after a 60 s timeout). Each note's text is capped at `MAX_NOTE_BYTES` (8192 bytes): a note that would quote a huge statement or argument keeps its start and its diagnosis at the end with `… [N bytes omitted] …` between them, so long lines cannot flood the output.
Extra words past the expected positionals (`gk -e 'grid 1' SOURCE OUT extra`, `gk run FILE SOURCE OUT extra`, `gk repl SOURCE OUTDIR extra`, `gk lib SOURCE OUT extra`, `gk --record 0.1 -e 'grid 1' OUT extra`, `gk --record 0.1 SCRIPT OUT extra` and a plain `gk SOURCE OUT extra`) are refused with exit 2 and name the extra words (`unexpected extra word after OUT: 'extra' ...; gk takes one SOURCE and one OUT` or `after OUTDIR` for `gk repl`, with `gk --record takes one SCRIPT and one OUT.wav`), instead of printing only the bare usage line or calling `SOURCE` a script; for `gk -e`/`gk run` an unquoted script with spaces (`gk -e grid 1 SOURCE OUT`) lands there too and the message says a script with spaces must be quoted. A three-positional plain command (`gk 'grid 2' SOURCE OUT` or `gk grid 2 SOURCE OUT`) gets the missing `-e` hint only when its first word parses as a script; a bare script and OUT (`gk 'grid 2' out.wav`) says it is missing SOURCE and shows `gk -e 'grid 2' SOURCE out.wav` instead of calling the script a source. A script passed where SOURCE goes (`gk lib 'grid 2' out.wav`, `gk repl 'grid 2' takes`, and the script-only `gk lib 'grid 2'` / `gk repl 'grid 2'`) is refused with exit 2 before any YouTube search or download: it says the command takes a SOURCE, names the script, and shows the `gk -e 'grid 2' SOURCE OUT.wav` form (with the given second argument as OUT when there is one, and `OUTDIR/out.wav` for `gk repl`; `gk repl` scripts are typed one per line after it starts). A word counts as a script only when it parses to a valid script statement or pipeline (`grid 2`, `pat tresillo`, `seed 7`), so ordinary search text (`Mr. Brightside`, `pat benatar`, `grid of thrones`) still searches, and an existing file named `grid` stays a source path. A single non-script positional (`gk lib SONG.wav`, `gk repl SONG.wav`) says OUT.wav/OUTDIR is missing and shows the two-argument command instead of printing bare usage; with no positionals `gk lib` still prints its usage line and `gk repl` names the missing SOURCE and OUTDIR.
A script with no SOURCE or OUT (`gk -e 'grid 2'`, `gk -e 'grid 2' song.wav`, `gk run FILE`, `gk run FILE song.wav`) is refused with exit 2 and names the missing argument(s) with the finished command (`gk -e 'grid 2' is missing SOURCE and OUT.wav: ...` / `... SOURCE is missing OUT.wav`), instead of printing only the bare usage line; a bare `gk -e` or `gk run` still prints usage. A lone SOURCE to `gk lib` or `gk repl` likewise names the missing OUT.wav/OUTDIR, and `gk repl` with no positionals names the missing SOURCE and OUTDIR; when `--play` was given it stays in the printed hint (`gk repl --play SONG out`). A script word is recognised by parsing it (so a source filename with spaces, `gk "my song.wav" out.wav`, stays a source path and gets the `needs a script` refusal); a real script file passed as SOURCE to `gk lib`/`gk repl` (a `.gk` file, or a small text file whose contents parse) is refused as a script and the hint shows `gk run FILE`, while an audio file named like an operator stays a source. Suggested commands shell-quote path words that need it (spaces, quotes, shell metacharacters), so `gk "my song.wav" out.wav` suggests `gk -e 'grid 2 | pick random' 'my song.wav' out.wav`, which runs as printed, and unquoted plain paths stay bare.
`--` ends options in `gk -e`, `gk run`, `gk repl`, `gk lib` and `gk --record`: every word after it is taken as a
positional path or script word, even one that starts with `-` (`gk -e 'grid 2' -- --song.wav --out.wav`),
and in `gk --record` a `-e`/`run` after `--` is not the command word (so `gk --record 1 -- -e 'grid 2' out.wav`
is a usage error, not a recording). A `.gk` file first given after `--` still gets the `gk run` hint (with `--` in it when the path starts with `-`, e.g. `gk run -- -typo.gk SOURCE OUT.wav`), except with `--record`: there a `.gk` file is the script shorthand (`gk --record 0.1 FILE.gk OUT.wav`, with or without `--`), and any other first positional starting with `-` prints the plain usage line rather than the `gk -e '-x' ...` suggestion, which could never run as printed. An
unknown flag (a word starting with `-` other than the `-` stdin placeholder) before the
command word or before `--` is still
refused with exit 2 (`unknown flag -x`, `unknown flag --bogus`). Flags that take no value
(`--low-memory`, `--play`, `--list-inputs`) refuse an inline value with `--low-memory takes no value`
(exit 2), and `--play` is a `gk repl` option: `gk -e`, `gk run` and `gk lib` refuse it with
`--play only applies to gk repl`. A single-valued flag given twice (`--pick`, `--record`,
`--record-device`, `--record-backend`, `--dump-grains`) is refused with exit 2 and names the flag
(`--pick given twice`), before a mic is opened or any output is written, as `gk lib` already did.
A malformed `--pick` word (global, shared by `gk -e`, `gk run`, `gk repl` and `gk lib`) names why:
`--pick 1.5` and `--pick 1e2` say it must be a whole number >= 1 (`got "1.5"`), `--pick NaN` and
`--pick 1e400` say it must be a finite whole number >= 1, `--pick -1.5` (below 1) says `must be >= 1`,
and an empty `--pick=` or `--pick ""` says `--pick needs a number >= 1 (e.g. --pick 2)`; the
already-pinned `--pick abc` (`takes a number, not "abc"`) and all-digit overflow (`is too large`)
notes are unchanged.
A value-taking flag takes the next word verbatim, even when it looks like a flag or the terminator:
`--dump-grains --help` writes the grain log to a file named `--help` (it does not print help), `--dump-grains -`
writes a file named `-` in the current folder (it is not stdout; the `-` stdin placeholder applies only to the
script), and
`--record-device -- -e 'SCRIPT' OUT.wav` uses `--` as the device name and still reads `-e` as the
script command; use `--flag=VALUE` when the value starts with `-`.
`--list-inputs` lists capture backends and sources and exits,
with or without the command's SOURCE/OUT words, before or after the command word in every rendering
form (the plain form, `gk -e`, `gk run`, `gk repl`, `gk lib` and `gk --record`); backends are listed
best first, with the native cpal input first on macOS and Windows (the rung `--record` picks by
default when no source or backend is pinned) before any recorder found on PATH; extra words past OUT
(or OUTDIR for `gk repl`) are refused with exit 2 (`unexpected extra word after OUT: 'extra' ...`)
before the listing runs, in the plain form too, and a partial command (a lone SOURCE, or a script
form with no SOURCE or no OUT) is refused with the command's own missing-argument message
(`... SOURCE is missing OUT.wav ...`, `gk repl is missing SOURCE and OUTDIR ...`, the plain form's
usage line, `gk --record`'s usage line, and the bare `gk -e`/`gk run` usage line for `--list-inputs
-e` / `--list-inputs run`) instead of listing over it; only no positionals or the full
SOURCE/OUT pair lists. An empty `--dump-grains` path (or `--dump-grains=`) is
refused with `--dump-grains needs a PATH` before the listing too, as `gk lib` already did.
`gk patterns` takes no options, so it refuses
`--list-inputs` like any other option.

A command-line argument that is not valid UTF-8 (a script, path, option value or flag word) is refused with exit 2 and names its position and lossy text (`argument 2 is not valid UTF-8: 'grid 1�' (gk takes UTF-8 script text, paths and options)`), instead of a Rust panic (exit 101) from `std::env::args()`; this differs from the REPL, which drops a bad line and goes on (test `non_utf8_argument_is_refused_cleanly` in `crates/gk-cli/tests/argv_utf8.rs`).

SOURCE is read as a local file when it exists or looks like a path (path prefix `./`, `/`, `~/`, a
trailing slash, or any file extension such as `notes.txt`); a leading `~/` (or a bare `~`) in
SOURCE, OUT, OUTDIR, a `run` script FILE or `--dump-grains` is expanded to the user's home folder
even when quoted (`'~/song.wav'`), repeated slashes after `~` stay inside home (`~//song.wav` is `~/song.wav`), while `~user` is left literal; a path-like source is never searched on
YouTube and a missing or non-audio one stops with `cannot read source …`. A source must be a regular file: a pipe/FIFO, device or socket is refused with `cannot read source …: it is not a regular file (a pipe, device, socket or folder); gk reads audio from regular files` (exit 2) before any open, instead of blocking forever when the WAV reader reopens a FIFO. Only other text is an
`artist - track` search. YouTube `http://` and `https://` URLs (`youtube.com`/`youtu.be` `watch?v=`,
`/shorts/`, `/embed/` and `/live/` forms) are downloaded by gk into `downloads/` beside the
output files (an existing-folder OUT gets `OUT/downloads/`; for `gk repl`, `OUTDIR/downloads/`
beside the takes) (named
after the video title or id); any other `http://` or `https://` URL is fetched directly as an audio
file into `downloads/` beside the output files, named from the URL's last path segment (percent-decoded and
sanitised; its stem is capped at 150 UTF-8 bytes on a character boundary before the extension is attached) or, when that has no audio extension, from the container's magic bytes (WAV, Wave64, FLAC,
Ogg/Opus, MP3, AAC (ADTS), M4A, WebM, AIFF); a URL whose path names an accepted source extension (including `.w64` and `.aifc`) keeps it when the body is the same format or has no recognised magic, while a body whose magic names a different container (a `.mp3` link serving FLAC, including an ID3v2-prefixed one) is saved under the body's extension so the extension-based decoder reads it, and a WMA/ASF body is refused as unsupported; a URL returning an HTML page or unrecognised content stops with
`download from HOST failed: …` without saving anything (an HTML page is refused even when the URL
path ends in an audio extension); a response body over 512 MiB (a larger `Content-Length` or a
stream that reaches 512 MiB) is refused with `response is too large` instead of being buffered in
memory and nothing is saved. Decoding also expands compressed audio to f32 samples in memory
(duration × rate × channels × 4 bytes), so a decoded source is separately capped at 2^26 = 67,108,864
interleaved f32 samples (256 MiB, `MAX_SOURCE_SAMPLES`): a source that decodes past it is refused
before its sample vector grows past the cap (WAV/W64 ADPCM and G.711 expansions, and the WAV rebuild path
for WAVE_FORMATEXTENSIBLE/64-bit/float layouts, also check the decoded count before allocating an expanded
PCM buffer or copying the data chunk), with `cannot read source …` naming the sample count,
channels and the 67,108,864-sample limit (exit 2, nothing written). A header sample rate above
768,000 Hz (`MAX_SAMPLE_RATE`, the highest standard PCM audio rate) is refused at decode time with
`cannot read source …: the header declares N Hz, above the 768000 Hz (768 kHz) maximum sample rate gk
supports` (exit 2, nothing written): the beat tracker's 8-second tempogram window is `8 s * rate / hop`
frames, so a WAV declaring 13 MHz hung beat tracking and a near-u32::MAX rate would allocate huge FFT
buffers. A local source file over 513 MiB on
disk (512 MiB of 64-bit samples at the cap plus 1 MiB headroom, `MAX_SOURCE_BYTES`) is refused from its
metadata before any decoder buffers it, with `cannot read source …: the source file is too large: …`. A cut WAV/AIFF/W64 whose header
claims more than the file is measured against the data actually present, and M4A edit-list/WebM/Ogg
Opus trims count only the samples returned. This is a deliberate divergence from the Python reference
(which reads unbounded): a 25-minute mono 44.1 kHz source fits, while the boundary is 12.68 minutes
stereo at 44.1 kHz (the bot's largest gk input, 10-minute stereo 44.1 kHz, is 52,920,000 samples);
the bot also trims sources with ffmpeg before gk. A YouTube
host URL that is not a video URL
still stops with `not a YouTube video URL: …`. Accepted source
formats are WAV (8- to 32-bit PCM, 32/64-bit float, G.711 A-law/μ-law (tags 6/7, one byte per sample regardless of declared width), IMA ADPCM or mono/stereo MS ADPCM, RF64 with a `ds64` chunk, one or more channels; a leading ID3v2 tag is skipped), Wave64 (`.w64`, same layouts as WAV; a leading ID3v2 tag is skipped; a malformed `fmt ` chunk reads its body size from the low 32 bits like ffmpeg and is refused when that body extends past the file), AIFF/AIFC (`NONE`/`twos`/`sowt`/`in24`/`in32` PCM, 8-bit unsigned `raw `, `fl32`/`fl64` float, 8-bit μ-law/A-law, `ima4` IMA4 ADPCM, `ADP4` Westwood IMA ADPCM, `CBD2`/`SDX2` DPCM, `MAC3`/`MAC6` MACE, `G722` G.722 (mono), `G726` G.726 (mono), `GSM ` GSM 06.10 13 kbit/s (mono), `Qclp` QCELP (mono), `QDMC` QDesign Music 1 and `QDM2` QDesign Music 2 (mono or stereo from its `wave` chunk); `.aiff`, `.aif`, `.aifc`), MP3, OGG (Vorbis or Opus; `.ogg`, `.oga` or `.opus`; a chained Ogg file's links are decoded and joined in order),
FLAC, M4A, AAC (ADTS, `.aac`) and WebM; the WAV render keeps the source's sample rate and the MP3 uses the nearest MP3
rate (8–48 kHz; a source below 8 kHz is resampled up to 8 kHz in the MP3 only). The decoder is chosen by the extension, not the content: a file with no extension or another extension stops with `cannot read source …` naming the accepted extensions (rename the file if its content is one of these); a file whose accepted extension does not match its content also stops with `cannot read source …`, saying why that extension's decoder could not read it (a WAV whose chunk walk finds no `fmt `/`data` chunk and stopped at another chunk that declares more bytes than the file names that chunk: `chunk 'LIST' at byte 12 declares 9999 bytes but the file is only 22 bytes`).


The REPL (`gk repl SOURCE OUTDIR`)
is the terminal form of the same loop, one line at a time; it numbers its takes from the next free `NNN` (a reopened
folder is never overwritten (any entry at a take name, including a broken symlink, is skipped), a number whose WAV or MP3 path is the source is skipped so the line renders as the next free take, a missing OUTDIR is created after trailing separators and `/.` are trimmed (`newdir/` and `newdir/.` both create `newdir`), a missing folder before `..` resolves lexically so `missing/../takes` creates `takes`, not `missing`, and a trailing `..` resolves lexically to the folder it names (`newdir/..` is `.` and creates no `newdir`), and an OUTDIR that is an existing file is refused with a message saying it is a file, not a folder (a broken symlink there is named as such, never the raw `File exists`, and a read-only OUTDIR is refused at start with `cannot write in OUTDIR: permission denied; choose a writable folder`, while a missing OUTDIR under an unwritable parent names both (`folder OUTDIR does not exist and cannot be created because PARENT is not writable; create the folder first or choose a writable folder`), exit 2); OUTDIR is checked before SOURCE is resolved, so an unusable folder refuses before any YouTube search or download and creates no `downloads/` folder) and `--play` (a terminal) auditions each render, replacing the previous preview
(`:stop` silences it). A line starting with `:` is a REPL command, not a script statement: `:help` lists the commands, `:q` (or `:quit`) leaves and `:stop` silences the preview. Any other `:word` is reported as an unknown REPL command with the command list and a did-you-mean for a near miss (`:qu` suggests `:q`, `:he` suggests `:help`); the same close-name rule as unknown operators applies, so two edits need a name of at least four characters and short unrelated commands (`:zz`, `:98`, `:中文`) get no hint; it renders nothing and does not end the session. A line that is not valid UTF-8 is dropped with a note and the session goes on (unlike `gk -e -` and `gk run -`, which refuse a non-UTF-8 stdin script with exit 2).

## Evaluation order (decided)

Statements run left to right. Each one is a setting, a placement, or a transform:

- **Settings** (`seed`, `slice`) affect later statements. Put `slice` before the placement it shapes.
  A `seed` after an operator warns that it changes nothing unless a later operator takes effect: a later
  placement that places grains, a `pick random`/`backwards` that actually draws (the list has grains; `pick random`
  also needs a source of at least 1 ms), or a `mix` that adds grains keeps it quiet; a later empty or dropped
  `mix`, zero-hit `euclid`, or draw on an empty list does not, and the seed note still prints (naming the draw that
  found no grains). A later
  `seed` replaces an earlier one before any operator uses it, so the shadowed seed warns
  (`seed 7 | seed 9 | pick random`; also a later `mix` whose quotes set a seed before its own draw:
  `grid 1 | seed 7 | mix "grid 1 | seed 9 | pick random"`). An inner draw that finds no grains does not count as
  using the earlier seed (`grid 1 | seed 7 | mix "euclid 0 8 | pick random | seed 9 | grid 1"` warns); an inner
  draw that runs counts even if its grains are later muted away or a later outer seed follows
  (`grid 1 | seed 7 | mix "grid 1 | backwards 0.5 | mute 1 2 3 4 5 6 7 8"` stays quiet). A mix's
  inner draw that finds no grains is named in the note like a top-level one
  (`grid 1 | seed 7 | mix "euclid 0 8 | pick random"` says the later `pick random` draws no grains).
  **`grid N`** places one grain at the start of each N-beat window and reads it from that position in
  the source at speed 1.0. A later placement (`pat`, `euclid`, `poly`) replaces the grid's list, so
  `grid 1 | pat tresillo` and `grid 999999 | pat tresillo` behave exactly like `pat tresillo` (the
  grid's grains are discarded silently; a long-window note is rewritten to say the later `pat`, `euclid` or `poly` replaces its list, so the huge window is not left looking accepted (novice PROGRAM #2868), while another `grid` drops it silently like any grid replacing a grid (novice PROGRAM #2784)). `N` is optional: a `grid` with no number is `grid 2` (two beats per window) and says so in a note ("'grid' with no number is 'grid 2'…; write 'grid 1' for one grain per beat"); `grid fill` with no number is `grid 2 fill` (a filled two-beat window, not `grid 2`) and says so in its own note ("'grid fill' with no number is 'grid 2 fill'…; write 'grid 1 fill' for one window per beat"). When a later placement replaces that list, the note is rewritten to name the replacement ("…; a later pat replaces its list, so this grid has no effect"), keeping the fill wording for `grid fill`, instead of advising `grid 1` (novice PROGRAM #2793). When the grain is shorter than the window, the remaining time is a rest.
  Add `fill` after the number to fit grains across the whole window: `fill` is an argument of `grid`, not a
  statement of its own (`grid 1 fill` works; a bare `fill` is dropped with "unknown operator 'fill'"). A script with `slice` and no placement uses a
  filled two-beat grid. The implicit grid belongs to `slice`: a script whose only statement is dropped
  (`env 8`, `bogus 3`) has no `slice` and places nothing, so it exits 2 with `the script placed no
  grains`; write `slice 250 env 8` (or `slice 250 | env 8`) instead. A dropped statement beside a
  surviving `slice` keeps the implicit grid (`slice 250 | env 8` renders as `slice 250`).
  A `grid` after another placement replaces its grains and reports that in a note that starts with
  `your pattern was dropped` when the list it replaces is non-empty. A placement that leaves the
  list empty (`euclid 0 8`, a `pat` whose hits fall past the source, a `mute` that took every
  grain, an empty or dropped `mix` with no earlier list) has no list to replace, so a grid after
  it is silent; if an earlier placement's list is still there (a `mix` that adds nothing to it),
  the note names that earlier statement.
  A later `grid` also replaces an earlier `grid` silently (no note: both are `grid`): `grid 2 | grid 4` is
  byte-identical to `grid 4` (checked on the 120 BPM click: sha256 6d838efe…, 6 grains). Transforms in
  between do not change that: `grid 2 | pick onset | grid 3` is also silent and its grain log is
  byte-identical to `grid 3` (checked: sha256 28858018…, 5 grains on `real_rhythm_100bpm.wav`).
- **Placements** (`euclid`, `pat`) replace the list with grains on the pattern's slots. Their cycle is their
  own, not the grid's: `pat` uses the pattern's cycle (tresillo: 2 beats, `x...`: 1 beat); `cyc C` sets it in
  beats, so it only changes a pattern whose own cycle differs (`pat tresillo cyc 2` changes nothing, it is
  already 2; `pat x... cyc 2` halves the density). So `grid 1 | pat tresillo`, `grid 2 | pat tresillo` and `pat tresillo`
  give the same grains (checked by grain-log hash, #1213). `grid 1 | pat tresillo cyc 1` plays tresillo over a 1-beat cycle. `poly` does the
  same with phasing streams.
  Example (#1207): on `tests/reference/hallucination/real_rhythm_100bpm.wav`, `grid 1 | pat tresillo` logs 20
  grains and `grid 1 | pat tresillo cyc 1` logs 40. Halving the cycle doubles the hits over the same source.
  Where `grid` does matter: when the list is kept (transforms, below), the window size sets how many grains there are.
  On the same file, `grid 1 | pick random` logs 14 grains, `grid 2 | pick random` 7 and `grid 4 | pick random` 4
  (checked, #1235). `slice` changes the length of each grain, not the count. Placements and `poly` replace the list,
  so `grid` does not change their count (`grid 1 | poly 4 against 3` and `grid 2 | poly 4 against 3` both log 79).
- **Transforms** (`pick`, `backwards`, `speed`, `snap`, `gain`, and `mirror` which re-times slots) take the list and set one field
  per grain: `src_ms`, `reversed`, `speed`, `gain`. (`ss` is the legacy bot flag name; the word
  is `speed`, and `ss` still works as an alias.) A transform written before any placement has no
  grains to change and says so in a note (`'pick random' (statement 1): no grains placed yet, so it
  changes nothing; put it after a placement (grid, euclid, pat, poly or mix)`) instead of being
  dropped silently; after a placement it is quiet. A transform between two placements still runs on
  the intermediate list, and the later placement replaces it silently as described above.
- **Whole-mix** (`stretch`) divides every `out_ms` by R once at the end, so `stretch 0.5` doubles the times (checked on the 510 ms click fixture, `grid 2 | pick random` starts at 0, 1020, 2040 ms; with `| stretch 0.5` they start at 0, 2040, 4080). It commutes with the other statements.

Identity source means `src_ms` equals the grain's own slot time in the source, until `pick` changes it.

### Worked example

`slice /2 | grid 1 | euclid 3 8 | stretch 0.5`, at 120 BPM (one beat = 500 ms), so one window is 500 ms,
`/2` gives 250 ms grains, and the 8 slots are 62.5 ms apart. `euclid 3 8` hits slots 0, 3, 6.

| place_ms | source_ms | reversed |
|---|---|---|
| 0 | 0 | 0 |
| 376 | 188 | 0 |
| 750 | 375 | 0 |

Edit times are whole milliseconds (i64). Rounding happens once per placement, before `stretch`, half a
millisecond away from zero: the hit at slot 3 is 187.5 ms, stored as 188. So the placements are 0, 188 and 375 ms.
A slot grid computes slot `i` of `n` over `cycle_beats` beats in the beat domain first,
`(i * cycle_beats / n) * beat_ms`, not `i * (cycle_ms / n)` and not `(i / n) * cycle_ms`:
an exact beat start then stays on `k * beat_ms`, the product `grid 1` uses, and rounds the same way
at a .5-ms tie. On a 604.3 ms beat, 5 beats is `5 * 604.3 = 3021.5 -> 3022`, while
`60 * (604.3 / 12)` was `3021.4999999999995 -> 3021`; on a 12-slot `pat` over `cyc 3`, beat 25
is `(100 * 3 / 12) * 604.3 = 25 * 604.3 = 15107.499999999998 -> 15107`, while
`(100 / 12) * (3 * 604.3)` was `15107.5 -> 15108`. `euclid`, `pat`, `poly`, `grid N`,
`grid N fill`, `mute` and `mirror` all use this canonical form; a filled window that grew to an
arbitrary grain length has no beat grid and uses `(i / slots) * window_ms`.
Then `stretch 0.5` doubles each `out_ms` (0, 376, 750). `src_ms` is not stretched: it stays 188 and 375.
No random numbers are drawn, so no seed is needed.
The numbers above are for a 500 ms beat. On the committed click fixture
(`tests/reference/seam2_click_120bpm_22050.wav`) the engine measures 510 ms (the detector's rounding),
so the same script places 0, 382, 766 there (oracle, debug gk 2026-12-13: pre-stretch 0, 191, 383;
`stretch 0.5` gives 0, 382, 766). `gk_lang_stretch_golden.tsv` is the 500 ms case, because the test
passes the beat by hand.

## Operators (15 in v1)

The fifteen operators are `grid`, `slice`, `pick`, `euclid`, `pat`, `poly`, `mute`, `backwards`, `mirror`,
`mix`, `speed`, `snap`, `stretch`, `band` and `gain` (`ss` is a legacy alias for `speed`, not a
sixteenth operator). `seed` is a setting, not an operator (it is the RNG seed, the `seed 42`
line above). The history (rev 3: `backwards` renamed from `reverse`,
`mirror` and `mix` added from novice findings LANGUAGE #949 and #950; rev 4: `mute` added and `poly` written
`poly 4 against 3` from oracle's and novice's review; the ten-operator count was rev 2; rev 5:
`gain` added, oracle decision 2026-12-17 #2704):

Each operator has three short parts: what it does, an example, and its status (what gk-lang runs today).
Two are easy to confuse: `backwards` reverses the **sound**, `mirror` reverses the **order of hits** (the rule of thumb is repeated after the table).

**`grid N`** (argument: beats per window, default 2) makes the list from the source's beat grid; replaces `w`.
Example: `grid 2`. Status: written in gk-lang for constant tempo: each window of N beats holds one grain at its start,
read at its own time. A window at least as long as the source gives one grain at 0 ms and a note ("the window is longer than the source; 1 grain") when that grid is the list that plays; a later `pat`, `euclid` or `poly` replaces the list and rewrites the note to name the replacement ("…; a later pat replaces its list, so this grid has no effect") instead of printing the stale "1 grain" or dropping it silently (novice PROGRAM #2702/#2868), and another `grid` replaces it silently (both are `grid`), so `grid 1 | pat tresillo` and `grid 999999 | pat tresillo` render the same bytes as `pat tresillo` (the huge grid still prints its rewritten note; novice PROGRAM #2784) — keep `grid` first only when a transform such as `pick` or `backwards` uses its list or no later placement follows; any N is accepted. A grid that would place more than 65536 grains over the source (a tiny detected beat or a very long source) is refused with a note and the list is unchanged, like `pat`, `euclid` and `poly`. Its length and taper are the `slice` setting in effect when `grid` is written: a `slice` placed after `grid` does not change its grains (checked: `grid 2 | slice 100`, `grid 2 | slice 2000` and `grid 2` give the same bytes), so put `slice` before `grid`. A `slice` after one placement and before a later placement shapes the later one (`grid 1 | slice 100 | grid 2` is byte-identical to `slice 100 | grid 2`), so gk prints the position note only when no placement follows the slice. Non-uniform beats: open question.

To pack several short cuts into each beat, use a pattern with a hit in each slot.
`slice /4 | pat xxxx | pick random` puts four quarter-beat grains in each beat and picks a source position for each.

**`grid N fill`** chooses enough grains to cover each N-beat window and fits them evenly, without
a tiny leftover cut at the end of the window. `fill` must follow `grid` on the same statement: a bare
`fill` is dropped with "unknown operator 'fill'". A grain longer than the window sets the spacing itself.
Source picks in a filled grid fit the whole grain inside the source. Use `grid N` for one cut per
window, or `pat` to write the rests yourself.
Filled slots follow `stretch` as the output timeline moves. A cut made shorter by `speed` reflects
at its edges to cover its slot. A longer cut ends at the slot boundary. These rules cover the planned
timeline. Quiet material within the source and explicit rests are still audible as quiet.
Golden: tests/reference/gk_lang_fill_golden.tsv (5 scripts x source lengths, 45 rows: place, length and
reserved fill time, including a grain longer than the window and an uneven tail), checked by
crates/gk-lang/tests/fill_golden.rs.


**`slice LEN [env PCT]`** sets grain length and edge taper for the grains that follow (`l`, and `env` moved here). `env` is only an argument of `slice`: a statement of its own (`slice 200 | env 8`) is dropped with "unknown operator 'env'", so write `slice 200 env 8` (novice LANGUAGE #2270).
Examples: `slice 250`, `slice /2` (half a beat), `slice 250 env 0` (no taper). `env` takes a whole number 0-50, the same range as the removed amc's `env`: an out-of-range value is dropped with a note that says `env` is 0-50 and names your value (e.g. `env is 0-50; you wrote 80 (try env 8)`), while a fractional number is dropped as a non-whole value (`slice 250 env 12.5` says `env takes a whole number 0-50, got '12.5'`). A bare length that is fractional, non-numeric or not above 0 is dropped with a note naming your word: `slice 2.5` says `slice length must be a whole number of ms, got '2.5'`, `slice 0` says `slice length must be above 0, not 0`, and `slice 1e400` says `slice length must be a finite whole number of ms, got '1e400'`. Status: written in gk-lang.
Adjacent slices compound their relative lengths. `slice /3 | slice *2` takes a third of a beat and
doubles it, then fills the default grid with three grains across each two-beat window. An absolute
length resets that calculation.

**`pick random`** / **`pick onset`** set the source position of each grain.
Example: `pick random`. Status: `pick random` is written (`seed N`, default 0, one whole-ms draw per grain, uniform over
the source). `pick onset` is written: the grain starts at the first sharp attack at or after its own source time; a grain
with no later onset keeps its own time. When the source has no detected onsets at all (silence or no sharp attacks), every grain keeps its own source time and the run prints a note (`'pick onset' (statement N): no onsets were detected in the source ... so the grains keep their own source times`). The same note appears with the onsets variant (`... no onset at or after any grain's source time could be used, so the grains keep their own source times`) when onsets exist but none serves any grain — all lie before every grain's source time, or a filled grain would run past the source's end. A later placement that replaces that list drops the note with it; so does a later `pick random` (it re-sources every grain: `grid 1 | pick onset | pick random` prints no `pick onset` note) or a second `pick onset` (only the later statement's note is kept: `grid 1 | pick onset | pick onset` prints one note, for statement 3).

**`euclid K N`** places one grain on each of K hit slots of a euclidean pattern over N slots per beat window.
Example: `euclid 3 8` gives 3 grains in each beat window, so a 24 s file at 120 BPM has about 140 grains, not 3 (novice on their sample: 132 = 44 beats x 3; porter on a click track: 145). The N-K rests are silence. `pat tresillo` is 3 hits per 2-beat cycle, so it is half as dense as `euclid 3 8`. N is at most 1024: a larger N is refused with a note (`euclid` takes hits and steps ... and 1 <= steps <= 1024`) and the list is unchanged, because placement cost grows with N (`euclid 1000 1000` already takes seconds). The total hits over the source are also capped at 65536 (`euclid 1024 1024` over 20 minutes is 2.4 million slots): past that the statement is refused with a note and the list is unchanged. A bad first word is named before a later bad second word: `euclid abc inf` says `euclid hits must be a whole number, not 'abc'`, `euclid 99999999999999999999 inf` says `euclid hits must be a whole number, 99999999999999999999 is too large` (and a negative overflow says `too small`), and `euclid abc 99999999999999999999` names `'abc'`; two malformed words keep the combined note. Status: written in gk-lang. No fill and no `cyc` in v1.

**`pat NAME`**, **`pat SLOTS`** or **`pat +G,G,G`** (an additive meter: whole-number group sizes) places grains on a named or explicit cycle.
Examples: `pat tresillo`, `pat x..x..x.`, `pat +2,2,2,3` (the 9/8 aksak). Status: written in gk-lang: hits tile the cycle over
the whole source, so a slot string repeats every cycle (`cyc`, default 1 beat): `pat x...` and `pat x.......` place
the same one hit per cycle (14 grains each on `real_rhythm_100bpm.wav`), and density comes from hits per cycle, e.g.
`pat x... cyc 2` is half as dense (7 grains), not from writing more dots. To play a pattern twice in time, write
its slots twice and double the cycle: `pat x..x..x.x..x..x. cyc 2` (16 slots over 2 beats) is `pat x..x..x.` twice;
the same doubled slots without `cyc 2` put those six hits in 1 beat instead, doubling the density. `pat SPEC cyc C` sets the cycle in beats: it only changes a pattern whose own cycle differs from C (tresillo is already 2 beats, so `pat tresillo cyc 2` changes nothing; `x...` is 1 beat, so `cyc 2` halves it). `grid 1 | pat tresillo cyc 1` is the 1-beat form. Replaces the list; a malformed
name, slot string, `cyc`, `rot` or `acc` leaves the list alone, and an option without a pattern
(`pat acc 0,-6`) says the options need a pattern before them. A bare `pat` says it needs a pattern;
an option with no value (`pat tresillo acc`, `pat tresillo cyc`, `pat tresillo rot`, or an option
word where a value belongs, e.g. `pat tresillo cyc rot 1`) names that
option (`'acc' needs a value (acc K1,K2,...)`, `'cyc' needs a value (cyc C)`) in its `bad pat option` note.
When several options are wrong, the first bad option in the statement is named: `pat tresillo cyc 0 rot abc` names `cyc` (`cyc must be a finite value > 0, got 0`), `pat tresillo acc x cyc 0` names the accent map (`"x" is not a dB number`), and `pat tresillo cyc 0 extra` or `pat tresillo cyc 0 mute 1` names `cyc` rather than the extra word or glued operator.
An operator glued after the options (`pat tresillo cyc 2 mute 1`) names the missing `|` and shows the
rewrite `pat tresillo cyc 2 | mute 1`. `cyc`, `rot` and `acc` are
options on `pat`, not standalone operators: `grid 2 | rot 1` is dropped with a note pointing at `pat`
(`rot is a pat option: pat tresillo rot 1`), likewise `cyc` and `acc`. `pat SPEC rot N` rotates the
cycle left by N slots, as the removed amc `rot` did, e.g. `grid 1 | pat tresillo rot 1`. `pat SPEC acc K1,K2,...`
(spaces after commas and surrounding quotes are fine, e.g. `acc 3, -3` or `acc "0, -6"`; a bad token is named on its own, `acc 0, -6 extra` says `"extra" is not a dB number`, and two numbers with no comma say `entries need commas between numbers, got "1 2"`) scales each hit by its accent in dB (negative is quieter): the map is expanded over the
cycle's slots first (slot k takes map entry K[k mod map_len]), then each hit takes its own slot's
entry, before millisecond rounding. So a map whose length divides every hit's slot spacing can be a
no-op: `pat tresillo` hits slots 0, 3 and 6 of 8, so `acc 0,-6,-12` picks entry 0 for all three
(same bytes as no acc; `acc 0,-6` alternates 0 and -6). A library name brings its own map when none is written (`pat bembe`). The accent is a gain
on the grain, so the `--dump-grains` log is the same with and without it, like `band`. A very large finite dB accent (or one whose factor falls below 1e-30) is divided by one common scale across the grains before mixing, exactly like `gain` below, so it keeps the relative balance instead of overflowing f32 (or vanishing) before export normalisation. That is the full `acc` reference.
A pattern and a placement are capped so an absurd script returns instead of hanging: an additive meter
summing past 1048576 slots (`pat +9999999999,1`) is not understood, and a `pat` that would place more
than 65536 slots over the source (`pat x cyc 0.00001`) is refused with a note and the list is unchanged.
A cycle much longer than the source still places its first hit at 0 ms (`pat x cyc 1e290` places 1
grain); a cycle whose length in ms overflows is refused with a note naming the cycle (`pat x cyc 1e306`)
and the list is unchanged, and when it leaves the script with no grains the closing line says
`'pat x cyc 1e306' was refused: its cycle is too long to represent at this tempo; nothing written`
rather than claiming it put no hits inside the source.
The same 65536-grain cap applies to the placed slots of `euclid`, `poly` and `grid` over the whole source
(`poly` on a 20-minute source with many streams, or `grid` on a very long source), with a note naming the
limit and the list unchanged. When that refusal leaves the whole script with no grains, the closing line
says the statement was refused at the cap (`the script placed no grains: 'pat x cyc 0.00001' was refused at
the 65536-grain cap; nothing written`) instead of falsely claiming it put no hits inside the source.
The built-in pattern names are below (38 entries; cycle in beats, slot skeleton, hits/slots, and
whether the pattern carries its own accent map). `gk patterns` (or `:patterns` in the REPL) prints
the same table with each pattern's one-line description and the slot characters; in a script,
`pat list` is dropped with that table as a note because it places no grains. `gk patterns` takes no
arguments or options (`gk patterns extra` or `gk patterns --pick 2` exits 2 instead of ignoring
them; a source file named `patterns` is rendered with `gk -e 'SCRIPT' patterns OUT.wav`) and
`gk patterns --help` (or `gk --help patterns`) prints its one-line usage. A help word before a known
command prints that command's own usage (`gk --help run`, `gk --help -e`, `gk --help repl`,
`gk --help lib`, `gk --help patterns`, the same as `gk run --help`); with `--record`, `gk --record
[SECONDS] --help` and `gk --record [SECONDS] -e --help` print the record usage instead. Any other
word keeps the top-level help (`gk --help`, `gk --help some.gk`).

| name | skeleton | hits/slots | cycle (beats) | acc |
|---|---|---|---|---|
| `adi` | `x...x.x.` | 3/8 | 2 |  |
| `aksak5` | `x.x..` | 2/5 | 1.25 |  |
| `aksak7` | `x.x.x..` | 3/7 | 1.75 |  |
| `aksak9` | `x.x.x.x..` | 4/9 | 2.25 |  |
| `bell6` | `x.xx.x` | 4/6 | 2 |  |
| `bembe` | `x.xx.x.xx.x.` | 7/12 | 4 | acc |
| `bossa` | `x..x..x...x..x..` | 5/16 | 4 |  |
| `buleria` | `..x..x.x.x.x` | 5/12 | 4 | acc |
| `cinquillo` | `x.xx.xx.` | 5/8 | 2 |  |
| `clave23` | `..x.x...x..x..x.` | 5/16 | 4 |  |
| `clave32` | `x..x..x...x.x...` | 5/16 | 4 |  |
| `colotomic` | `x.x.x.x.x.x.x.x.` | 8/16 | 4 | acc |
| `dadra` | `xxxxxx` | 6/6 | 1.5 | acc |
| `freylekhs` | `x..x..x.` | 3/8 | 2 |  |
| `gnawa` | `xxxxxxxxxxxx` | 12/12 | 4 | acc |
| `habanera` | `x..x.x.x` | 4/8 | 2 | acc |
| `huayno` | `x.xx` | 3/4 | 1 | acc |
| `jajinmori` | `x..x..x..x..` | 4/12 | 4 | acc |
| `jhaptal` | `xxxxxxxxxx` | 10/10 | 2.5 | acc |
| `jig` | `x..x..` | 2/6 | 2 | acc |
| `keherwa` | `xxxxxxxx` | 8/8 | 2 | acc |
| `khandachapu` | `x.x..` | 2/5 | 1.25 |  |
| `maqsum` | `xx.xx.x.` | 5/8 | 2 | acc |
| `misrachapu` | `x..x.x.` | 3/7 | 1.75 |  |
| `polka2` | `x.x.` | 2/4 | 1 | acc |
| `polska` | `x..x.x..` | 3/8 | 2 |  |
| `reel` | `x...x...` | 2/8 | 2 | acc |
| `rumba32` | `x..x...x..x.x...` | 5/16 | 4 |  |
| `rupak` | `xxxxxxx` | 7/7 | 1.75 | acc |
| `sesquialtera` | `x..xx.x.xx..` | 6/12 | 4 | acc |
| `sheshohasht` | `x..x.x` | 3/6 | 2 | acc |
| `shiko` | `x...x.x...x.x...` | 5/16 | 4 |  |
| `soukous` | `x..x..x...xx....` | 5/16 | 4 |  |
| `surdo` | `xx` | 2/2 | 1 | acc |
| `tarantella` | `xxxxxx` | 6/6 | 2 | acc |
| `teental` | `xxxxxxxxxxxxxxxx` | 16/16 | 4 | acc |
| `tresillo` | `x..x..x.` | 3/8 | 2 |  |
| `waltz3` | `x..` | 1/3 | 1 | acc |
To get fewer hits (there is no `sparse` operator): use a smaller K in `euclid K N`, a longer cycle for the same
pattern (`pat x... cyc 2` instead of `pat x...`), or `mute` the beats you do not want (`grid 2 | pat tresillo | mute 1`).
Writing `sparse` is dropped with a note that says the same (novice LANGUAGE #2708).

**`poly A against B …`** runs streams at different rates: `poly 4 against 3` plays 4 grains in the time 3 would play them.
Example: `poly 4 against 3 against 5`. Status: written in gk-lang: each stream divides every beat into its count of hits,
the streams are merged, and hits on the same time are one grain. A slash is not used: `pr`'s band colon is a band, not a
ratio. Replaces the list; a malformed statement leaves it alone with a note naming what is wrong: `poly 4 against` says `poly needs a count after 'against'`, `poly 4 3` says `poly separates counts with 'against'`, a complete statement with an extra word (`poly 4 against 3 foo`) says `poly takes counts joined by 'against', got extra word 'foo' (poly 4 against 3)`, a wrong separator word is named even when more counts follow (`poly 4 foo 3 against 2` and `poly 4 against 3 foo against 2` say `poly joins counts with 'against', got 'foo'`, while a number where `against` belongs, `poly 4 5 6`, says `poly separates counts with 'against'`, a comma or slash between whole-number counts (`poly 2,4`, `poly 2/4/6`, `poly 4 against 3,5`) says `poly joins counts with 'against', got ',' in '2,4'` (or `'/' in '2/4/6'`) instead of blaming the token as a malformed count; a glued operator such as `poly 4 against 3 mute 1` adds `'mute' is an operator, put it after '|': 'poly 4 against 3 | mute 1'`), a fractional count says `poly counts must be whole numbers between 1 and 1024, got '4.5'`, and an out-of-range count says `poly count must be between 1 and 1024, got 1025`. A bad count in the prefix is still named before a trailing word (`poly 0 against 3 foo` says `got 0`). The count is checked before its separator, so `poly abc 3`, `poly 0 3`, `poly 4.5 3` and `poly 4against 3` name the bad count (`got 'abc'`, `got 0`, `got '4.5'`, `got '4against'`) instead of saying `poly separates counts with 'against'`; `poly 4 3` still says `poly separates counts with 'against'`. The first bad word is named in argument order: `poly abc 1e400` names `'abc'` and `poly 0 1e400` names `0` instead of the later non-finite word, while a non-finite count says `poly counts must be finite whole numbers between 1 and 1024, got '1e400'` (`poly 1e400`, `poly 4 against 1e400`). Each count is 1 to 1024 (`POLY_MAX_HITS`, the same
kind of cost cap as `euclid`'s 1024 steps) and a statement takes at most 64 streams (`POLY_MAX_STREAMS`): a larger
count or more streams is dropped with a note naming the limit. The merged placement is also capped at 65536 placed
slots over the source (counting every stream before equal times are merged): a long source with dense streams is
refused with a note and the list is unchanged, instead of allocating hundreds of millions of grains.
The merged streams sit on the beat's lcm slot grid, computing slot `index` as `(index / lcm) * beat` (the
canonical slot form above), the same grid `mirror` and `mute` use, so on a fractional beat (e.g. 604.3 ms)
a stream's beat starts equal `grid 1` (`k * beat`) and hits round the same way instead of drifting by a
millisecond from repeated beat additions or from `index * (beat / lcm)`; a cycle at the exact source end is
not placed.

**`mute K,K …`** removes the grains that start on the listed 1-based beats of each window; the rest of the rhythm stays.
Example: `grid 1 | pat tresillo | mute 1` plays tresillo without its first hit. Status: written in gk-lang (golden:
tests/reference/gk_lang_mute_golden.tsv). Spaces around commas are ignored (`mute 1, 2` is `mute 1,2`). A leading,
trailing or doubled comma is refused with a note (`mute 1,` says the beats are separated by commas), and when a list
has several faults the first bad beat is named (`mute 0 nan` says `mute beats start at 1, got 0`). A word that is not a beat number of 1 or more leaves the list alone.
A grain is removed only when it starts exactly on one of those beats: a hit between beats stays. A beat that falls between milliseconds (a 2.5-beat cycle on a 395 ms beat) is matched at its rounded millisecond, and a cycle boundary rounded down stays in its own cycle, so `mute 1` drops every cycle's beat-1 hit and `mute 2` drops every cycle's beat-2 hit. On a dense pattern that is few grains: `grid 1 | pat xxxxxxxx | mute 1` removes one of the eight hits per beat (measured on a 120 BPM click: 189 grains become 165), so the rhythm still sounds nearly unchanged; to empty a beat on purpose, pattern hits on the beats you keep, not on it: `pat x.......` has its one hit on beat 1, so `mute 1` empties the whole file (`mute removed every grain: nothing to write`), not just a beat. A window shorter than K beats has no beat K, so `mute K` does nothing there, and gk says so (`note: 'mute 2': beat 2 is past the window (it has beats 1 to 1); that beat is ignored`; a `mute` with no grid, euclid, poly or pat before it gets its own note and leaves the list alone).
The window is the one the last placement set: `grid N` and `euclid K N` and `poly` are measured in beats (`grid 2` is 2 beats), while `pat` keeps the cycle of its pattern in beats (`pat xxxxxxxx` is 1 beat, `pat tresillo` 2, `pat xxxxxxxx cyc 2` 2). `grid 2 | mute 2` changes nothing (one grain per 2-beat window, at its start), while `grid 2 | pat xxxxxxxx cyc 2 | mute 2` removes the beat-2 hits (measured on a 120 BPM click: 95 grains become 83). `mix` adds layers but does not change the window: `mirror`, `mute` and `snap` after it keep the window of the last placement written outside the quotes (`grid 1 | mix "pat x... cyc 2" | mute 2` still has a one-beat window, so beat 2 is past it), and a script whose only placement is inside `mix` has no window, so `mute` says it needs one and `mirror`/`snap` say `no window outside mix, so it changes nothing; put a placement (grid, euclid, pat or poly) before it, or write it inside the mix quotes` and leave the list alone.
When `mute` removes every grain, gk writes nothing and says so: `mute removed every grain: nothing to write`.
With `--dump-grains PATH`, that failed run writes no grain log either, and the message names the path (`... (the grain log PATH was not written)`) so the missing file is not mistaken for a bug.

**`backwards [P]`** each grain plays in reverse (the sound runs backwards); the hits stay where they are. Probability P (0..1, default 1).
Examples: `backwards` (every grain), `backwards 0.2` (about a fifth). Status: written in gk-lang: one draw per grain from the
`seed` stream; the hits keep their order. P outside 0..1 or not a number leaves the list alone.
A bare `backwards` on a list of two or more grains also prints a note saying it reverses the sound, not
the order of hits, and to add `mirror` to the script to reverse the order of hits (novice LANGUAGE #2730);
the bytes are unchanged. The note names the script (not just `mirror`) so a bot user who replies with a bare
`mirror` message knows it must be a statement in the gk line.

**`mirror`** the hits change places in time (the first becomes the last); each grain keeps its own direction. It re-times the hits, so it does not keep the rhythm: do not use it to play sounds backwards (write `backwards` for that).
Example: `mirror` turns tresillo `x..x..x.` into `.x..x..x`. Status: written in gk-lang; mirror twice gives the list back when its cycles fit the source, including fractional-length cycles whose slots round unevenly (e.g. `pat x.x. cyc 0.333` at a 500 ms beat). Each grain reflects inside the list's cycle (the last placement's cycle, rounded to whole ms), not a cycle carried per grain, so a grain added by a `mix` layer with a different cycle wraps inside the last placement's cycle instead of landing before 0 ms (test `mirror_stays_inside_the_cycle_for_a_mixed_layer_with_another_cycle`). A dense slot whose reflection rounds up to the cycle's next first millisecond (e.g. `euclid 1000 1000` at a 395 ms beat) wraps inside the cycle rather than moving into the next one, so `mirror | mirror` still returns the list and the render keeps its length. A reflection that lands at or past the source's end is dropped (placements place only hits before the end) and a filled grain's fill is clipped at the end, so a partial last cycle cannot extend the render (`pat tresillo | mirror` on 12 s at a 510 ms beat used to move a hit to 12113 ms). A filled grain (`grid N fill`) reflects as its whole slot: it lands on the mirrored rounded slot boundary and takes that slot's width, so the reversed filled timeline stays contiguous even when adjacent rounded slot widths differ (at a 510 ms beat `slice 32 | grid 1 fill | mirror` used to leave 1 ms gaps and overlaps); mirror twice still returns the original list. With
nothing placed yet, with an argument, or with a `mix` layer as the only placement (no window: the note says so), it leaves the list alone.

**`mix "SCRIPT"`** adds the placements of a quoted script to the current list, sorted by output time. It is a plain union: two grains on the same time both play (that spot is louder), unlike `poly`, where hits on the same time are one grain. One level only: a `mix` inside the quoted script is refused with a note that names the inner mix, and the list is unchanged (write the inner part without `mix`).
Example: `grid 1 | pat tresillo | mix "pat bembe"`. Status: written in gk-lang: the quoted script runs from an empty list with
the enclosing `seed` and the `slice` setting in effect when `mix` is written (`slice 200 | mix "pat bembe"` gives its grains the 200 ms length and taper; a `slice` inside the quotes overrides it for that layer only, and a `slice` after `mix` changes no grains and says so). The quoted script is a full script: its placements are added to the enclosing list, and a `slice` is not a placement, so `slice 100` inside the quotes adds no grains and a `slice`-only `mix` prints the grainless-mix note (`grid 2 | mix "slice 100"` renders like `grid 2`; top-level `slice 100` alone still fills the implicit two-beat grid). No `mix` inside a `mix`, and no unquoted script: either leaves the list alone.
A layer's level is the `gain` operator inside the quoted script (`mix "pat bembe | gain 0.5"`
changes only the bembe grains; a `gain` after `mix` scales the whole merged list).
A statement the quoted script drops (`mix "grid 1 | bogus 3"`) is noted like any other dropped statement, including when the mix adds no grains and the run stops (`mix "bogus 3"` prints the unknown-operator note before `the script placed no grains: 'mix "bogus 3"' added no grains`) or is refused at the 65536-grain cap below.
A `mix` whose quoted script places no grains and that changes no whole-mix setting says so and leaves the list unchanged: `grid 2 | mix ""` prints `'mix ""' (statement 2): the quoted script is empty, so the mix adds no grains and changes nothing; put a placement inside the quotes (e.g. mix "pat tresillo")`, and `grid 2 | mix "euclid 0 8"` prints `the quoted script placed no grains` in its place. An inner note (a dropped statement, an unused seed) already explains why, and a mix that only sets the whole-mix `stretch` or `band` changes the render, so neither gets the extra note. A ranged `mix @ A..B` whose inner script placed grains but none inside `A..B` adds nothing and stays quiet (the inner script did place grains, so the "placed no grains" note would be false; the list is unchanged).
The merged list shares the 65536-grain cap: a `mix` that would push it past 65536 is refused with a note naming the statement, and the list before that `mix` is unchanged (its inner `stretch` and `band` are not applied either, and an inner draw does not count as using the enclosing seed; a dropped statement inside the refused quotes is still noted).

**`speed R`** sets the speed of every grain, pitch kept (`ss R` is the same, kept as a legacy alias for old bot scripts). R > 1 plays faster (`speed 2` is twice as fast), R < 1 slower, but only each grain: the hits keep their time. Measured on tests/reference/seam2_click_120bpm_22050.wav with `grid 2 | pat tresillo`: 275514 frames without it, 286760 with `speed 0.5`, and 539783 with `stretch 0.5` (novice LANGUAGE #2229: `speed` did not make the mix slower). The length depends on the source, since a longer grain may run past it; for a slower mix write `stretch 0.5`, which moves the hits apart and grows the output to fit the last grain (on this fixture 275514 -> 539783 frames, nearly twice but not exactly: each grain keeps its length).
Example: `speed 0.9`. Status: written in gk-lang: one positive ratio; malformed, zero or non-finite leaves the list alone. No draw.
A tiny speed can still be refused at render time if the stretched grains together pass 4,194,304 frames (`MAX_STRETCH_FRAMES`): the error says `speed is too small: the stretched grains total N frames ... past the 4194304-frame stretch-work limit; use a larger speed` and nothing is written. `speed 0.0005` itself parses (stored as `speed_milli` 1, i.e. 0.001); on a 2 s source it asks for 44M frames of stretch work and is refused before any rendering.
A speed so large that every grain would round to 0 frames (for example `speed 1000000` or `speed 1e300`) is also refused before rendering, with exit 2 and `speed is too large: every grain would round to 0 frames at R Hz ...; use a smaller speed`, instead of writing a silent file.

**`gain R`** scales every grain already placed by a linear amplitude factor R: `gain 0.5` is half amplitude (-6 dB), `gain 2` doubles (any finite R > 0, no upper cap; not dB, `acc` stays the dB form). It is a setter, not a multiplier: last `gain` wins. It must come after the placement it affects, because a placement replaces the list: `grid 1 | pat tresillo | gain 0.5`; for one quieter layer write the gain inside the quoted script, `mix "pat bembe | gain 0.5"` (only the bembe grains change); a `gain` after `mix` scales the whole merged list; `mix "gain 0.5 | pat bembe"` is a no-op because `pat` replaces the empty list (and prints the pre-placement note).
Example: `grid 1 | pat tresillo | gain 0.5`. Status: written in gk-lang. Per grain, before the mix sum: the shaped grain samples are multiplied by gain (combined with an accent as accent_factor * gain), after speed, reverse and taper, before band and before adding into the output buffer, so overlapping grains keep their own gains. At gain 1.0 the multiply is skipped, so existing bytes, goldens and the mode pins stay exact. Malformed, missing or extra argument, 0, negative or non-finite is dropped with a note and the list is unchanged. No RNG draw, so the seed stream and draw order are unchanged; `gain` changes no position, source time or direction, so `--dump-grains` stays three columns (`place_ms source_ms reversed`) like `band` and `acc`.
Golden: tests/reference/gk_lang_gain_golden.tsv (7 cases: a plain gain, last wins, gain 0 and a later negative dropped unchanged, a gain inside `mix`, a gain after `mix`, and a pre-placement gain no-op), checked by crates/gk-lang/tests/gain_golden.rs.
Note: every export is loudness-normalized to -16 dBFS RMS (capped at a -1 dBFS peak; tunable via `GRAINNEUKELN_TARGET_DBFS` / `GRAINNEUKELN_PEAK_DBFS`), so a `gain` on the only layer is undone by that normalization. Because the export clips the mix to 16-bit full scale before normalizing, the renderer divides every grain's accent*gain factor by one common scale (the largest factor in the list) whenever a `gain` makes it exceed 1.0, an extreme accent makes it exceed f32 or fall below 1e-30, or any factor falls below 1e-30; the normalization is scale-invariant, so the relative balance is unchanged, `gain 2` on the only layer comes out like `gain 1` instead of clipping first, and an extreme finite gain or accent stays finite in the f32 mix. `gain` is audible as balance between grains or `mix` layers, e.g. `mix "pat bembe | gain 0.5"` against the main layer.

**`snap`** stretches each grain (pitch kept) to its slot, so it fits the rhythm.
Example: `slice 250 | grid 1 | snap` plays each 250 ms grain at speed 0.5. Status: written in gk-lang:
speed = grain length divided by the list's slot (for `grid N` that slot is the whole N-beat window; an unfilled grid
grain keeps its `slice` length, not the gap to the next grain). An argument leaves the list alone. With a `mix` layer as the only placement there is no window, so `snap` says so and leaves the list alone (put a placement outside the quotes or write `snap` inside them).

**`stretch R`** moves when grains start: R is the speed factor, **R > 1 is faster and shorter, R < 1 is slower and longer** (not a length factor: `stretch 2` does not double the length). Each start time is divided by R, so the grains spread out (R < 1) or bunch up (R > 1). It does not change how long a grain sounds, and it never adds or removes grains: the count is the same with or without `stretch` (`euclid 2 8` stays 48 grains on the click fixture with `stretch 0.5`; the start times halve and the output grows from 275514 to 539783 frames, not exactly double because each grain keeps its length). To change the count, change the placement. The whole mix's speed (`s`) is the same thing: R < 1 is slower (novice LANGUAGE #2904).
Example: `stretch 0.5` gives the worked example's times 0, 376, 750 ms. The output keeps the source's
length or grows to the last grain's end, whichever is later, so grains moved past the end are heard
(a list made only of filled slots is exactly the filled timeline: the fills are divided too).
A grain whose source read starts at or past the source's end plays nothing and does not lengthen the
output: a fractional-cycle hit just before the end can round its place to the source's last
millisecond (`pat x.x. cyc 0.341` on the 12 s click logs a hit at 12000 ms with source 12000 ms);
before, that silent grain appended its length as trailing silence.
A factor so small that the planned output passes 2^26 frames (about 25 min at 44.1 kHz; 512 MiB
as stereo f32) is refused with both numbers (`stretch is too small: the last grain ends at N
frames (M s at R Hz), past the 67108864-frame limit`): the render buffer would not fit in memory
on a small host (a 2^29 ceiling let `grid 1 | stretch 0.0005` on a 12 s clip ask for 2 GB and
abort).
A factor so large that grains that started after 0 ms land on 0 ms gives a note (`stretch 999999999`
piles every grain at 0 ms): the grains pile up, and gk says so. A factor that would send every start
time in the source to 0 ms gives the same pile-up note even with no placement (`stretch 10000` on a
2 s source), naming the factor before the missing-placement refusal; a source whose own rounded
length is 0 ms (under about 0.5 ms) is not blamed on the factor. An extreme factor (`>= 1e12` or
`< 1e-9`) is named in scientific notation (`stretch 1e300`), not as a long digit string. A
factor so large that a filled-only list's stretched timeline rounds to 0 frames (`grid 1 fill |
stretch 1e9`) is refused with exit 2 (`stretch is too large: the filled timeline rounds to 0 frames
at R Hz ...; use a smaller factor`) instead of writing an empty audio file, like a `speed` that
rounds every grain to 0 frames. Status: written in gk-lang: each start
time is divided by R once, after rounding. Several stretches multiply. A stretched grain does not also
play longer (its length stays the `slice`/`speed` result; use `speed` to change grain length),
except a filled slot, whose fill is divided too so the grain stays covering its slot (`grid N fill`).

**`band LOW HIGH`** band-passes every grain (Hz, `LOW < HIGH`), as the removed amc's `c LOW HIGH` did; `band raw` turns it off (`c raw`).
Example: `grid 2 | pat bembe | band 300 4000` keeps the grains' low and high ends out. Status: written in gk-lang:
the filter is `gk_filter::band_pass` (the same pydub-order filter the removed amc used per slice), applied to each rendered grain after
its speed, taper and reverse, so it changes no edit-list position and the `--dump-grains` log is the same with or without it.
A malformed band (`band 3000 200`, `band 0 3000`, one frequency) is dropped with a note and the earlier band stays.
Golden: tests/reference/gk_lang_band_golden.tsv (14 scripts: the last band wins, `raw` clears it, a
malformed band keeps the earlier one, a band inside `mix` is the outer render's), checked by
crates/gk-lang/tests/band_golden.rs.


Rule of thumb (novice LANGUAGE #1011): `backwards` reverses **sounds**, `mirror` reverses **the order of hits**. To get "the same rhythm, each grain backwards", write a bare `backwards`, not `mirror`.

Not in v1: `layer` (replaced by `mix`, which needs no braces), `repeat` (cut: there is no whole-line repeat and no loop or file form; to play a pattern twice in time, write its slots twice and double its cycle, e.g. `pat x..x..x.x..x..x. cyc 2`, which is `pat x..x..x.` twice across two beats — doubling the slots alone with the default one-beat cycle doubles the density instead; novice finding LANGUAGE #2785), `lib` as a script operator (there is no such operator; use `gk lib`, the separate library mixer; the old `amc m lib` front end was removed with the legacy front ends on 2026-12-16), second source (`source2`), output format names, live edits.
Writing one of the cut words (`layer`, `repeat`, `shuffle`, `random`) drops the statement with a note
saying what to write instead (`mix "..."`, doubled slots and cycle, `seed N`, `pick random`); it does not run as a no-op.

## Ranges (2026-12-25; placements, transforms, `from` and `band` in)

Status: ranges are the owner-approved `OPERATOR ARGS @ A..B`, `from C..D` feature (brief:
`.mishe-tauftauf/operator/ranges-brief.md`). Scripts without `@` and `from` keep their current
meaning and bytes. Oracle reviewed the design as a skeptic (DM #3073, 2026-12-25) and approved
the shape; the contradictions it named (mix RNG streams, ranged `slice`, filled-grain window
rule, all-filled render length, cycle source, empty raw range) are fixed in this revision.
Seam 1 (parse and range resolution) is in: range syntax and bad/misused ranges drop with their
notes. Seam 2 (ranged placements) is in: `grid` (including `grid fill`), `euclid`, `pat`, `poly`
and `mix` honor `@ A..B` by painting over the grains in `[A, B)`. Seam 3 (ranged transforms) is
in: `pick random`, `pick onset`, `backwards`, `speed`/`ss`, `snap`, `gain`, `mute`, `mirror` and
`slice` act only on grains starting in `[A, B)`, and a ranged transform selecting no grains
prints "no grains start in that range, so it changes nothing". Seam 4 (`from C..D`) is in:
material placements remap kept grains into `C..D` (filled grains deterministically, no draw),
and `pick random`/`pick onset` draw or search only inside `C..D`. Seam 5 (ranged `band`) is in:
it sets a per-grain band override on the grains starting in `[A, B)`, which wins over the
render-wide band and is not undone by a later un-ranged `band`; ranged `stretch` is still
dropped with a note pending the operator's rule.

### Syntax

- A statement may carry a range after its arguments: `OPERATOR ARGS @ A..B`, optionally followed by
  `from C..D`. `@` and `from` are recognized only outside double-quoted strings; a `mix "..."`
  inner script has its own ranges, resolved against the same source track.
- A range is two edges `A..B`, each `NUMBER[UNIT]`:
  - no unit or `%`: percent of the source length (`@ 25..50` is the second quarter);
  - `s`: seconds of source time (`@ 30s..45s`);
  - `b`: beats of the script's beat grid (`@ 16b..32b`).
  Numbers may be decimal and must be finite. Both edges of one range must use the same unit (bare
  and `%` are the same unit); `@ 25s..50b` is a unit mismatch. Both edges are required: there are
  no open-ended ranges. `@` may be glued to the range (`@25..50`) or separated (`@ 25..50`);
  `from` is a word followed by its range (`from 50..75`) and comes after `@`; writing
  `from` before `@` drops the statement with the "from needs a range before it" note.
- `from` requires `@` on the same statement and is allowed only on material operators (`grid`,
  `euclid`, `pat`, `poly`, `pick random`, `pick onset`). `from` on `mix` is refused with a note to
  put it inside the quoted script; `from` on any other operator is refused. `@` is allowed on every
  operator except `seed` and `stretch` (both dropped with a note). One `@` and one `from` per
  statement.
- A bad range drops the **whole statement** with a note; it never falls back to the whole track.
  A statement with no `@` covers the whole track exactly as today.

### The track timeline and snapping

- The track timeline is the source: length `total_ms`, and the script's beat grid `k * beat_ms`,
  `k = 0, 1, 2, ...`, where `beat_ms` is `gk_grains::beat_interval` over the M1 beat list after
  `beat_grid_floor` (the median of consecutive positive gaps; `beat_grid_floor` substitutes the
  500 ms floor grid only when the source is at least 1000 ms long and the tracker found fewer than
  4 beats, so a source shorter than 1 s keeps its raw beats; `beat_interval` returns 0 when the
  grid has fewer than 2 beats). Beat index `k` is time `k * beat_ms`. This is the same uniform grid
  `grid`, `pat`, `euclid` and `poly` place on; "the grid" below means this grid, not the raw
  tracked beat list.
- Resolve raw edges: percent `p` -> `total_ms * p / 100`; seconds `s` -> `s * 1000`; beats `b` ->
  `b * beat_ms`.
- Validate raw edges, before any snapping, in this order: finite; `0 <= A` and `0 <= B`; `B <=
  total_ms` (with a 1e-9 relative tolerance so `24b` on a 24-beat track is accepted); percent
  within `0..100`; then `A < B` on the raw edges. `A > B` is **reversed**; `A == B` (`@ 0..0`,
  `@ 25..25`) is an **empty raw range**. Reversed, empty raw, outside the track, unit mismatch or
  malformed drops the whole statement. Empty *after snapping* (a non-empty raw range whose two
  edges land on the same beat) is checked next and has its own note below.
- Snap each edge to the nearest grid beat: `k = round(raw / beat_ms)` (half away from zero, the
  same `round()` placements use), `snapped = round(k * beat_ms)` whole ms, then clamp to
  `[0, end_ms]` where `end_ms = total_ms.round() as i64` (the whole-ms track end the engine uses,
  e.g. `mirror`'s cap). `100%` is snapped like any other edge: on a track whose nearest beat is
  past the end, it clamps to the track end (12 s, 510 ms beat: 12000 -> beat 24 = 12240 ->
  12000); when the nearest beat is inside the track, it lands on that beat (4 s, 499 ms beat:
  4000 -> beat 8 = 3992), so `@ 0..100` ends at 3992 and excludes a grain there. If snapped
  `A >= B` (both edges land on the same beat, or the clamp collapses them), the range is empty
  after snapping and the whole statement is dropped with a note naming the beat both edges landed
  on. Never fall back to the whole track.
- No grid: when `beat_ms` is not finite or `<= 0` (fewer than two grid beats, e.g. a source under
  1 s with no usable beats), there is no beat to snap to: any ranged statement is dropped with a
  note ("the source has no beat grid to snap the range to"); it never applies to the whole track.
  Even `@ 0..100` is dropped on such a source (strict: no snapping without a grid). Un-ranged
  scripts on such a source behave as today.
- Membership: a grain belongs to range `[A, B)` by its start time `place_ms`: `A <= place_ms < B`.
  Half-open, so adjacent ranges partition at a shared edge and later statements paint over earlier
  ones. A grain that rounds to start exactly at the track end is outside a range ending at the
  track end (it plays nothing anyway). A grain's tail that crosses an edge rings on: lengths are
  never clipped to a range edge.
- Ranges select source-timeline time before `stretch`. `stretch` is a whole-mix factor applied
  afterwards (it divides `place_ms` and fill spans at render planning, and the output length floors
  at the source length), so a range written before or after `stretch` selects the same source
  grains; percent, `s` and `b` edges all name pre-stretch source time, not stretched output time.
  `speed` changes grain length, not start times, so it does not move range membership.

### Evaluation: painting left to right

- The edit list is the same single list as today. Statements run left to right. An un-ranged
  placement replaces the whole list (today's meaning). A ranged placement computes its full grain
  sequence exactly as the un-ranged placement would (same global grid, cycles anchored at track
  time 0, same rounding, same `PAT_MAX_SLOTS` cap; the cap applies to the full sequence, so a
  ranged placement over a source whose full pattern exceeds the cap is refused even if only one
  grain would be kept), keeps only grains with `A <= place_ms < B`, removes existing grains with
  `A <= place_ms < B`, and inserts the kept grains. Grains outside the range are untouched. The
  result is sorted by `place_ms`; ties keep existing grains before newly inserted ones (stable, as
  `mix` already appends its layer and the final sort is stable). A ranged placement on an empty
  list adds only its in-range grains. The render length rule is unchanged: an ordinary list
  renders the full source length with silence elsewhere, but a list made only of filled grains
  renders only to its own last fill's end (`planned_frames` takes minimum 0 when every edit has
  `fill_ms`). So `grid 1 fill @ 25..50` alone ends at the last in-range fill's end (about `B`),
  with leading silence from 0, not at the source end; `stretch` and grains past the source end can
  still extend the output.
- Patterns stay on the song's beat grid: cycles are anchored at track time 0 and do not restart at
  a range edge. `pat tresillo @ 25..50` uses the global 2-beat cycles; `grid 4 @ 75..100` uses the
  global 4-beat windows (only windows whose start falls in the range are placed). A range edge
  cuts a cycle; hits inside the range are kept and hits outside are not placed (or not replaced).
- The current cycle used by later `mute`, `mirror` and `snap` is still the cycle of the last
  `grid`, `euclid`, `pat` or `poly` statement that ran (ranged or not), with its cycles anchored
  at track time 0. `mix` never sets the cycle: a placement inside the quoted script changes only
  the inner cycle, and the outer list keeps the cycle from the last `grid`/`euclid`/`pat`/`poly`
  before it (so `grid 1 | mix "pat tresillo" | mirror` uses grid's cycle). A dropped statement
  changes nothing, including the cycle. A valid ranged placement that places zero grains inside
  its range still sets the cycle, like an un-ranged `euclid 0 8` does today.
- Transforms (`pick`, `backwards`, `speed`, `snap`, `gain`, `band`, `mute`, `mirror`, and ranged
  `slice`) act only on grains with `A <= place_ms < B`; grains outside are untouched. A ranged
  transform that selects no grains changes nothing and prints a note ("no grains start in that
  range, so it changes nothing"); a ranged `pick random` or `backwards` that selects no grains
  takes no draw from the seed stream (the seed note logic treats it as a drawless draw, naming the
  statement). `mix @ A..B` is additive, not replacing: the inner script runs whole as today (with
  its own draws and ranges), then only its grains with `A <= place_ms < B` are merged; grains
  outside are dropped; existing grains are never removed by `mix`. Whole-mix settings in the inner
  script (`stretch`, `band`) still replace the outer mix state exactly as un-ranged `mix` does,
  even when the outer range clips every inner grain to empty (the evaluator applies the inner mix
  settings after the merge-cap check regardless of what the range kept); ranged draws inside the
  quotes consume only the inner stream.
- A ranged `slice` is a transform on existing grains, not a setting: it sets `len_ms` (and
  `env_pct` when written) on the grains in the range and does not change the slice setting for
  later placements. So `slice 250 @ 25..50 | grid 1` leaves the slice setting as it was before the
  ranged slice; the ranged slice selects no grains (empty list) and `grid 1` uses the earlier
  setting (open question for operator below). `/N` and `*N` anchor to `beat_ms`; under the
  existing chained rule, when the immediately previous statement is a `slice` (ranged or not), a
  relative `/N` or `*N` uses the slice length setting in effect (the last un-ranged slice's
  clamped length, default one beat) as its unit. When `env` is omitted, each selected grain keeps
  its current `env_pct` (the ranged transform changes only the length); `env PCT` sets it. A
  length past `total_ms` clamps to the source end and prints the existing long-slice note. On a
  filled grain (`grid N fill`) it changes the cut length `len_ms` and keeps `fill_ms` (the slot
  reservation), so the grain is still fit to its slot. Before any placement it has no grains and
  notes like other ranged transforms. A ranged `slice` never triggers the implicit 2-beat filled
  grid: `slice 250 @ 25..50` alone places nothing, while un-ranged `slice 250` alone still
  triggers implicit fill as today. Un-ranged `slice` keeps today's meaning (a setting for later
  placements, no effect on grains already placed).

### Each operator under a range

| operator | with `@ A..B` | with `from C..D` |
|---|---|---|
| `grid`, `euclid`, `pat`, `poly` | replace grains in the range with the placement's grains in the range | remap source starts into `C..D` (below) |
| `pick random` | draws only for in-range grains, pool `A..B` (or `C..D` with `from`); a filled grain uses the same `max(1, window - len_ms + 1)` pool rule | pool `C..D` |
| `pick onset` | acts on in-range grains; candidate onsets in `[A, B)`, searched from `max(grain source, A)`; a filled grain needs `o + len_ms <= B`; a grain whose source time is already past the window keeps it, with the existing no-onset note | candidate onsets in `[C, D)`, searched from `max(grain source, C)`, filled needs `o + len_ms <= D` |
| `mute` | removes in-range grains that start on the listed beats of the current cycle | refused |
| `mirror` | reflects in-range grains within their cycle; a reflected grain may land outside the range (cycles are global) and may collide with a grain already there (both stay; no dedup), so a second `mirror @` does not restore the list; at/past source end dropped as today | refused |
| `backwards` | one probability draw per in-range grain in list order (one per selected grain whatever `P`); only those grains' `reversed` changes; the bare-`backwards` sound-vs-hits note prints when the selected grains number at least 2 | refused |
| `speed` | sets speed on in-range grains | refused |
| `snap` | sets speed on in-range grains using the current cycle; no cycle leaves the list alone with today's note | refused |
| `gain` | sets gain on in-range grains | refused |
| `band` | sets a per-grain band override on in-range grains (`band raw @` = explicitly no band) | refused |
| `slice` | sets `len_ms` on in-range grains, and `env_pct` only when `env` is written (transform, not setting; never triggers implicit fill) | refused |
| `mix` | adds only the inner layer's grains that start in the range; never removes; inner draws unaffected by the outer range; inner whole-mix `stretch`/`band` still apply even if the range keeps no inner grain; when it keeps none, the mix adds nothing and stays quiet (the inner script placed grains) | refused (put `from` inside the quotes) |
| `stretch` | dropped with a note (proposed rule below) | refused |
| `seed` | dropped with a note (takes no range) | refused |

`band` precedence: un-ranged `band LOW HIGH` remains the render-wide setting (last wins, `band raw`
clears it) and applies to grains with no explicit override. A ranged `band` sets an explicit
per-grain override; an explicit override wins over the render-wide band, and a later un-ranged
`band` does not undo it. A later ranged `band` overwrites the override on its in-range grains.
The per-grain field is `Option<Option<Band>>`: outer `None` = no override (use the render-wide
setting), `Some(None)` = explicit `band raw`, `Some(Some(band))` = explicit band; that makes
`band raw @` distinguishable from "no override". An un-ranged `band` inside `mix` remains the
shared whole-mix setting (existing behavior, not a per-grain override). Scripts without ranges
have no overrides, so existing band goldens are unchanged.

### `from`: reading material from another part

- `from C..D` is resolved and snapped by the same rules as `@` (its own unit; must be non-empty;
  raw edges within the track). It supplies material for the grains the placement puts in `@`.
- Placements: each kept grain at `place_ms` gets `src_ms = C + ((place_ms - A) mod (D - C))` in
  whole ms, where `A`, `C`, `D` are the snapped edges. Track time `A` maps to source `C`. If
  `from` is shorter than `@`, the offset wraps and the material repeats; if `from` is longer than
  `@`, only offsets up to `B - A` are used (cut at the end of `@`). A non-filled grain plays
  forward from `src_ms` for its own length; a tail that crosses `D` rings on into the source (no
  mid-grain wrap; wrapping audio would split grains and is out of scope). Every filled grain
  (`fill_ms`) in a placement with `from` is deterministic like the non-filled ones (`from` takes
  no RNG draw): its start offset is `offset = (place_ms - A) mod max(1, (D - C) - len_ms + 1)`
  and `src_ms = C + offset`, so the cut fits inside `from` when `D - C >= len_ms`, and when
  `from` is shorter than the grain the pool has one start, `C` (no wrap). The old "filled wrap
  modulo `D - C` when `from` is shorter" is gone: only non-filled grains use the
  modulo-`window` wrap and ring on past the window end.
- `pick random`: the pool is `[C, D)` when `from` is given, else `[A, B)`: `src_ms = pool_start +
  (u64 % pool_len)`; for a filled grain `pool_len = max(1, window - len_ms + 1)` (the same rule
  as un-ranged `pick random` fill, which is `total.saturating_sub(len_ms) + 1`, i.e. 1 when the
  source is shorter than the grain). So `pick random @ 25..50` draws only from 25..50, and
  `pick random @ 25..50 from 50..75` draws only from 50..75.
- `pick onset`: candidate onsets are restricted to `[C, D)` when `from` is given, else `[A, B)`;
  the search starts at the first onset at or after `max(grain current source time, window start)`
  within that window; a filled grain's onset `o` must satisfy `o + len_ms <= window end` (`D` or
  `B`, not `total_ms`); an onset set with no candidate keeps the grain's source time, even when
  the grain's current source time is already past the window end (the existing "no onsets" note
  appears, naming the range/window when the source has onsets elsewhere).
- `from` without `@`, on `mix`, or on a non-material operator drops the whole statement with a
  note.

### Random draws and seed order

One seed, one RNG stream per (sub)script. The top-level script has one stream; each `mix` quoted
script runs with its own fresh stream seeded at the outer `seed` value in effect at that
statement, inner draws do not advance the outer stream, and the outer stream continues as if the
mix drew nothing (today's behavior; do not unify this into one continuous stream, existing mix
goldens would move). A ranged draw consumes only its own stream: one draw per selected grain in
**list order** (the order the list has at that point: placements produce ascending time; `mix`
appends its layer; the final sort happens at the end), and no draw for grains outside the range.
So editing a range changes how many draws that statement takes and therefore the values later
draws in the same stream see; the same script, source and seed still give the same bytes.
`backwards` takes one draw per selected grain whatever `P` is (as today); `pick random` takes one
draw per selected grain when the pool has at least one whole ms (as today). A ranged draw that
selects no grains draws nothing and triggers the existing seed warning logic (naming the
statement). Ranged draws inside a `mix` quoted script consume only the inner stream; the outer
range takes no draw and `mix @` clips the inner result without changing the inner draws.

### Errors and notes

A bad range drops the whole statement with a note in the existing style (`'<written>' (statement
N): <reason> (dropped)`), and the rest of the script runs. Reasons name the fault:

- malformed range: `range must be A..B with numbers and an optional unit % (percent), s (seconds)
  or b (beats), got '...'`;
- unit mismatch: `range edges must use the same unit, got '25s' and '50b'`;
- reversed: `range start is after its end (write 25..50, got 50..25)`;
- empty raw range: `range is empty (write A..B with A < B, got 25..25)`, checked on raw edges
  before snapping (so `@ 0..0` and `@ 25..25` get this note, not the after-snapping one);
- outside the track: `range 0s..30s is outside the track (0..24.0s)` or `range 0..120 is outside
  the track (0..100%)`;
- empty after snapping: `range 25..50 snaps to an empty range on this track (both edges land on
  beat 3 at 1530 ms)`;
- no grid: `the source has no beat grid to snap the range to`;
- `from` misuse: `from needs a range before it (write grid 1 @ 0..25 from 50..75)`, `from applies
  only to grid, euclid, pat, poly, pick random and pick onset`, `put from inside the quoted script of mix`;
- `@` on `stretch`: `stretch takes no range yet: it moves every grain after it; a ranged stretch
  is not supported`; `@` on `seed`: `seed takes no range`;
- more than one `@` or `from`: `one range per statement`;
- a ranged transform selecting no grains: `no grains start in that range, so it changes nothing`.

Notes print in the order the statements were written (statement 1 first), even when one statement
is dropped while parsing (an unknown operator or malformed range) and an earlier one is dropped
while running (an empty or out-of-track range): `grid 2 | grid 2 @ 0..0 | bogus 1` reports
statement 2 before statement 3. A note from inside a `mix` script (`statement N's inner mix: ...`)
sorts by the outer `mix` statement N, not by the inner statement number. Notes without a statement
number (a `stretch` pile-up, a note-cap summary) print after the per-statement notes.

### Worked examples

Fixture: `tests/reference/seam2_click_120bpm_22050.wav`, 12 s, engine beat 510 ms (24 beats, last
beat 11730 ms). Percent edges snap: 25% (3000 ms) -> beat 6 = 3060; 50% (6000) -> beat 12 = 6120;
75% (9000) -> beat 18 = 9180; 100% (12000) -> beat 24 = 12240, clamped to 12000. So `@ 25..50` is
`[3060, 6120)` and `@ 75..100` is `[9180, 12000)`.

**A. The brief's line:** `grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50`
(seed 0). `pat tresillo` gives 36 grains; `grid 4 @ 75..100` removes the 9 tresillo grains in
`[9180, 12000)` and adds the one grid-4 window start in range (10200); `backwards 0.5 @ 25..50`
selects the 9 grains in `[3060, 6120)` and takes 9 draws (seed 0: 0,1,1,0,1,1,1,0,1), leaving the
rest forward. Grain log (28 lines):

```
0 0 0
383 383 0
765 765 0
1020 1020 0
1403 1403 0
1785 1785 0
2040 2040 0
2423 2423 0
2805 2805 0
3060 3060 0
3443 3443 1
3825 3825 1
4080 4080 0
4463 4463 1
4845 4845 1
5100 5100 1
5483 5483 0
5865 5865 1
6120 6120 0
6503 6503 0
6885 6885 0
7140 7140 0
7523 7523 0
7905 7905 0
8160 8160 0
8543 8543 0
8925 8925 0
10200 10200 0
```

**B. `from`:** `grid 1 @ 0..25 from 50..75` places grid-1 grains in `[0, 3060)` and reads them
from `[6120, 9180)`:

```
0 6120 0
510 6630 0
1020 7140 0
1530 7650 0
2040 8160 0
2550 8670 0
```

`grid 1 @ 0..50 from 50..75` wraps: the grains at 3060..5610 read 6120..8670 again (offset modulo
3060). `grid 1 @ 0..25 from 50..100` (`from` longer than `@`) reads 6120..8670 and is cut at the
end of `@`.

**C. `pick random @ 25..50`:** `grid 1 | pat tresillo | pick random @ 25..50` (seed 0) selects the
9 grains in `[3060, 6120)`, draws from the pool `[3060, 6120)` (length 3060) in list order, and
leaves the other 27 grains with `source_ms = place_ms`. The 9 changed lines:

```
3060 4075 0
3443 4500 0
3825 5959 0
4080 5884 0
4463 4927 0
4845 5430 0
5100 4973 0
5483 4940 0
5865 3959 0
```

With `from 50..75` the same draws land in `[6120, 9180)`: 7135, 7560, 9019, 8944, 7987, 8490,
8033, 8000, 7019.

**D. `mirror @ 25..50`:** `grid 1 | pat tresillo | mirror @ 25..50` reflects the 9 grains in
`[3060, 6120)` inside their global 2-beat cycles (cycles 3, 4, 5); source times stay with their
grains. The 9 lines in that range become:

```
3188 3825 0
3570 3443 0
3953 3060 0
4208 4845 0
4590 4463 0
4973 4080 0
5228 5865 0
5610 5483 0
5993 5100 0
```

The other 27 grains are unchanged. If a cycle straddles a range edge, a reflected grain can land
outside the range (cycles are global, not restarted at the edge) and can collide with a grain
already there; both grains stay in the list (no dedup). `mirror @` is therefore not an involution
on a ranged list: a second `mirror @ 25..50` will not restore the original order when a reflected
grain left the range.

**E. `mute 1 @ 50..75`:** `grid 1 | pat tresillo | mute 1 @ 50..75` removes beat 1 of each global
2-beat cycle in `[6120, 9180)`: places 6120, 7140 and 8160; 33 grains remain.

**F. Log-invisible transforms:** `slice 250 @ 25..50`, `speed 0.5 @ 25..50`, `snap @ 25..50`,
`gain 0.5 @ 25..50` and `band 300 4000 @ 25..50` leave the `--dump-grains` log identical to
`grid 1 | pat tresillo` (the log has three columns); the rendered bytes change.

### Open questions for operator

Oracle review (DM #3073, 2026-12-25) resolved the earlier open questions about `from` tails,
`pick onset @`, snapping at the track end, `mix @` draw isolation and ranged `band` precedence;
the pins above are the agreed design. Two questions remain for operator:

- **Ranged `stretch` (proposed, not built):** scale the start times of grains in the range about
  the range start (`t' = A + (t - A) / R`), leaving grains outside untouched; gaps or overlaps can
  appear at `B`, and output length does not grow past the source (out of scope this round). The
  alternative is a splice-like stretch that shifts everything after `B`, which changes output
  length. Dropped with a note until operator answers.
- **Ranged `slice` as transform, not setting:** pinned above as a transform on existing grains,
  so `slice 250 @ 25..50 | grid 1` does not set a slice for the later grid (the ranged slice
  selects no grains, and the grid uses the earlier slice setting). Operator to confirm; the
  alternative is per-range slice settings for later placements.

Known consequence, not open: `100%` snaps to the nearest beat like every other edge, and
membership is half-open. So `@ 0..100` excludes a grain that starts on the last beat before a
non-multiple track end when that beat is nearer than the clamp target (4 s, 499 ms beat: end
3992, grain at 3992), and when the end clamps to the track end it excludes a grain that rounded
to start exactly at the track end; un-ranged includes either grain. `--dump-grains` shows the
difference.

## Errors (decided)

- A statement that does not parse (unknown operator, bad arguments) is **dropped with a note**, and the
  rest runs:

  ```
  'eucld 3 8' (statement 3): unknown operator 'eucld' (dropped); did you mean 'euclid'?
  ```

  A suggestion needs a close name: one edit at any length (`pik` -> `pick`, `mut` -> `mute`) or two
  edits only when the longer of the two names has at least four characters (`sli` -> `slice`,
  `gridd` -> `grid`). Short unrelated words (`x`, `zz`, `98`, `中文`) get no `did you mean` hint.

  A `pat` that does not resolve says so, and when the trouble is a missing `|` it says that instead of
  blaming the pattern name: `pat tresillo mute 2` gives `pat takes one pattern: did you mean
  'pat tresillo | mute 2'?`, and `pat tresillo 3` suggests `pat tresillo | euclid 3`. A real typo
  (`pat tresilo`) still gets `did you mean 'tresillo'?`. When the slot string itself is wrong, the
  note says why: `'y' is not a slot character (hits "xX1#o", rests ".-_0")`, `has no hits`, or
  `the pattern string has no closing quote`.

  A bad `grid` or `euclid` argument names the word or number that failed and one rewrite that
  works (novice LANGUAGE #2802, #2803): `grid two` says `grid needs a whole number of beats, not
  the word 'two' (write grid 2)`; `grid 2 fill foo` and `grid 2 fill 3` name the word that
  displaces `fill` (`got extra word 'foo' (write grid 2 fill)`), not `fill` itself;
  `grid 2 | euclid 3` says `euclid needs 2 numbers, hits and steps
  (you wrote 1 number); try euclid 3 8`; `euclid 3 99999999` names `steps` and suggests
  `euclid 3 1024`; `euclid 9 8` names `hits` and suggests `euclid 8 8`. Spelled-out numbers from
  one to twenty and tens to ninety are recognised as number words in the note. An all-digit
  integer too large to fit is named as too large or out of range instead of as "not a whole
  number": `seed 999...` says `seed is too large`, `grid 999...` says `... is too large`,
  `euclid 3 999...` says `steps must be between 1 and 1024`, and `pat x rot 999...` says
  `'rot' is too large`. A `pat` cycle that parses as a number but is not finite
  (`pat x cyc 1e400`, `pat x cyc nan`) says `'cyc' must be a finite value > 0`, not
  `'cyc' takes a number`. The same holds for the numeric options of `gain`, `stretch`,
  `speed`, `backwards` and `band`: a word that parses as a float but is not finite
  (`1e400`, `nan`, `inf`) says it must be a finite value in range, naming the word, and a
  word that is not a number names that word too (`gain abc` says `gain takes one positive
  number, got 'abc'`, and `backwards x` says `backwards takes a probability 0..1, got 'x'`),
  even when more words follow (`gain abc foo` still names `'abc'`; `backwards 2 1e400` names
  `2` and `backwards abc 1e400` names `'abc'`, not the later `1e400`; `seed 1e400 foo`,
  `seed -1 foo` and `seed 999... foo` keep the first word's finite, non-negative and too-large
  notes).
  A bare non-numeric slice length names its word (`slice abc` says `slice length must be a
  whole number of ms, got 'abc'`). A finite number outside
  the range names the value too: `backwards 2` says `backwards must be a probability 0..1, got
  2`, and `gain 0`, `stretch -1` and `speed 0` say `<op> must be above 0, got <value>` with
  the valid examples. `band 0 3000` says `band frequencies must be above 0 Hz, got 0`, and
  `band 3000 200` says `band needs low < high, got 3000 200`; a non-number in a pair
  (`band 200 abc`, `band xyz 3000`) says `band frequencies must be numbers, got 'abc'` (or
  `'xyz'`), `band abc def` says `band frequencies must be numbers, got 'abc' and 'def'`, and
  `band 200` keeps the form note. A structural fault is named before the frequencies and the
  first bad frequency is named left to right: `band raw nan` and `band raw 1e400` say
  `band raw takes no argument, got '<word>'`, `band 200 3000 nan` names `nan` as the extra
  word, `band 200 100 nan` says `band needs low < high, got 200 100`, `band abc 1e400` names
  `'abc'`, and `band 0 inf` says `band frequencies must be above 0 Hz, got 0`. A non-numeric or missing
  `slice` `env` value says `env takes a whole number 0-50, got 'abc'` or `env needs a
  percentage 0-50` instead of the generic slice form note (`slice 250 env abc`, `slice 250
  env`, `slice 250 env %`); with a space before `%`, `slice 250 env abc %` names the bad value and says to write
  `env 12%` (not `env 12 %`); a fractional value in range (`slice 250 env 12.5`) says it must
  be a whole number instead of claiming it is outside 0-50. Whole-number options do
  the same: `pat x rot 1e400` says `'rot' must be a finite whole number`, `grid nan`,
  `euclid nan 8`, `mute 1e400`, `poly 1e400`, `slice /1e400` and `seed 1e400` name the
  non-finite word and their range or form instead of blaming valid digits; earlier bad `poly`
  words are still named first (`poly abc 1e400` says `got 'abc'`, `poly 0 1e400` says `got 0`);
  a non-finite `env`
  (`slice 250 env inf`, `slice 250 env 1e400%`) says `env must be a finite whole number 0-50,
  got 'inf'` instead of claiming it is outside 0-50, while a malformed length is still named
  first (`slice abc env inf` says `got 'abc'`). It also reaches comma lists and bare slice lengths: `mute 2,nan` names `nan`, and
  `slice 1e400` / `slice nanms` say the length must be a finite whole number of ms. Bad
  `mute` beats name the value and the 1-based rule: `mute 0` and `mute -1` say `mute beats
  start at 1`, `mute 1.5` and `mute 2,x` say `mute beats must be whole numbers, got '1.5'`
  (or `'x'`), `mute 99999999999999999999` says that beat is too large, `mute
  -99999999999999999999` says `mute beats start at 1`, and `mute ,` says `mute needs at least
  one beat number`. A bare `pick` says `pick takes random or onset`, an unknown word names
  itself (`pick foo` says `pick takes random or onset, got 'foo'`); extra
  words after a valid form name the first extra word: `pick random 2` says `pick random takes
  no argument, got '2' (write pick random)` (and `pick onset 3` the same for `onset`). Extra
  words after a valid `gain`/`stretch`/`speed` factor or `band` setting name the first extra
  word: `gain 0.5 foo` says `gain takes one positive number, got extra word 'foo' (e.g. gain 0.5
  or gain 2)`, `stretch 0.5 2` and `speed 0.9 2` the same with their noun (`stretch`'s example spells
  out the direction: `stretch 0.5 is slower/longer, stretch 2 is faster/shorter`), `band 200 3000 foo`
  says `band ... got extra word 'foo'`, and `band raw foo` says `band raw takes no argument, got
  'foo' (write band raw)`. The same holds for `backwards 0.5 foo` (`backwards takes a probability
  0..1, got extra word 'foo'`), `seed 7 foo` (`seed takes one whole number, got extra word
  'foo'`), and `mirror 3` / `snap 1` (`mirror takes no argument, got '3' (write mirror)`).
  `mix "grid 1" foo` says `mix takes one quoted script, got extra word 'foo'`, an unquoted
  `mix grid 2` names the first word (`got 'grid'`), and an unclosed quote says the script has no
  closing quote, and a second
  number after a `pat` option value says `'rot' takes one value, got extra word '2'`
  (`pat tresillo rot 1 2`, likewise `cyc`). A bad `seed` word is named with the whole-number
  rule: `seed abc` and `seed 1.5` say `seed must be a non-negative whole number, got 'abc'`
  (or `'1.5'`), `seed -1.5` says `not '-1.5'`, and `seed abc foo` names `'abc'` as the bad
  first word instead of the generic form note.

  A bad `euclid` word is named even when the statement has the wrong shape: `euclid abc` says
  `euclid needs 2 numbers, hits and steps; got 'abc' (try euclid 3 8)`, and an extra word after
  a valid pair is named as `euclid takes 2 numbers, hits and steps, got extra word 'extra'`
  instead of counting it as a number (`euclid 3 8 extra`). When that extra word is an operator
  glued without a `|` (`euclid 3 8 mute 1`), the note also shows the rewrite
  `euclid 3 8 | mute 1`.

  A bad or extra `grid` word is named the same way: `grid 1 foo` and `grid 2 3` say `grid takes
  one number of beats and an optional fill, got extra word 'foo'` (or `'3'`) instead of counting
  words, and `grid abc foo` names `'abc'` (`grid needs a whole number of beats, not 'abc'`)
  rather than falling back to the form note. `grid 2 3 fill` names `'3'` and suggests
  `grid 2 fill`; `grid fill 3` says `fill goes after the number of beats (write grid 3 fill, not
  grid fill 3)` instead of blaming `fill` as the beat count, and with an extra word
  (`grid fill 3 foo`) it keeps that order hint and names `'foo'` as the extra word
  (`write grid 3 fill`), while a bad word after `fill` (`grid fill foo bar`) still names
  `'foo'` first. An operator glued after a valid grid (`grid 2 mute 1`, `grid 2 fill mute 1`)
  is named with the rewrite `grid 2 | mute 1` (or `grid 2 fill | mute 1`).

  The same pipe suggestion covers an operator or setting glued after any other complete
  statement: `gain 2 mute 1`, `stretch 2 mute 1`, `speed 0.9 mute 1`, `band 200 3000 mute 1`,
  `band raw mute 1`, `seed 7 mute 1`, `backwards 0.5 mute 1`, `pick random mute 1`,
  `mirror mute 1`, `mute 1 gain 2` and `mix "grid 2" mute 1` each add
  `'mute' is an operator, put it after '|': '<statement> | mute ...'` (or say `'seed' is a
  setting` when the next statement is a setting, e.g. `stretch 2 | seed 7`). Non-operator
  extra words keep their old notes.

  The note names the statement as you wrote it, and counts statements, not lines. A one-line script
  gives no line number; a file also gives its line (`'eucld 3 8' (statement 3, line 4): ...`). A
  dropped statement still counts: runtime notes number later statements as written, so
  `bogus 3 | grid 1 | seed 7` names `seed 7` as statement 3, not 2.

- A failure that needs the source (unreadable file, unsupported format, no beat grid) **fails the whole
  script**. A dropped source gives silent wrong output.
- A valid placement that places no grains names itself instead of asking for a placement:
  `euclid 0 8` is a rest (`the script placed no grains: 'euclid 0 8' has 0 hits (a rest; write hits > 0 for grains); nothing written`),
  a `pat` whose hits all start past the source says how many ms the source has, and an empty `mix`
  layer says it added no grains. Only a script with no placement left keeps the
  `add a placement (grid, euclid, pat, poly, ...)` advice, except when the user wrote a placement
  that was dropped at parse or evaluation — a bad pattern or argument, or a range that fails
  resolution against the source (empty raw range, reversed, outside the track, empty after
  snapping, no beat grid): the refusal names the statement as written, with its range, instead
  (`the script placed no grains: 'pat xyz' was dropped above; fix it and run again; nothing written`,
  `'grid 1 @ 25..25' was dropped above`), while a valid range that simply has no hit in it keeps
  `'grid 4 @ 75..100' put no hits inside its range in this 2000 ms source`; or when a dropped statement glued two statements (`slice /2 grid 2`): the note names the split for
  the words actually typed (`e.g. 'slice /2 | grid 2'`, `'slice /2 | speed 0.8'`) and the refusal says
  the glued statement was dropped instead of asking for a placement; a `seed` before it gets no
  no-operator note, so a seed the caller prepended is not blamed (#2816).
- A source with no beat interval (under the 1 s floor grid, or an empty beat list) says so instead of asking for a placement: `no beat was found in a 0.2 s source; nothing written` (novice PROGRAM #2615). An unknown flag (`--bogus` or `-x`) anywhere in the script form is rejected with `unknown flag …` and exit 2, never taken as an output name or a source to search for (novice PROGRAM #2614).
- An OUT or `--dump-grains` path that would overwrite the source file is refused with exit 2 and
  nothing is written (`refusing to overwrite the source ...`): `gk -e 'grid 2' song.mp3 song.wav`
  would write `song.wav` and `song.mp3`, replacing the source MP3. A path naming the source through
  a symlink, through a `.`/`..` spelling or (on Unix) through a hard link is the same file and is
  refused the same way. A `--dump-grains` path that names
  the render's own WAV or MP3 output is refused the same way (`refusing to overwrite the output ...`),
  instead of being silently replaced by the audio. With `gk run FILE`, an OUT whose rendered WAV
  or MP3 would overwrite FILE (or a `--dump-grains` path naming FILE) is refused with
  `refusing to overwrite the script ...`, and nothing is written; an OUT that merely spells FILE
  (for example a `.gk` script with OUT equal to its own name) writes the `.wav`/`.mp3` siblings
  and leaves the script intact. These
  path-only collisions (including `--dump-grains` naming the render's WAV/MP3 in `gk -e`, `gk run`
  and `gk lib`) are checked before SOURCE is resolved, so a URL download or YouTube search does not
  run for a command that can only be refused. A script that can place nothing on any source
  (empty/comment-only, or without a placement-capable statement: `bogus 3`, `pick random`,
  `mix ""`, `euclid 0 8`) is refused by its text before SOURCE is resolved too, so no download
  or search runs for it; source-dependent refusals (`mute` removing every grain, a placement
  past the end of a short source, a collapsing `stretch`) still happen after the source is
  read. Paths are
  compared after resolving symlinks and `.`/`..`, including a missing folder before `..`
  (`missing/../d/song.wav`). The REPL skips a take number that collides with the source.
- An empty (or whitespace-only) SOURCE, and an empty OUT, OUTDIR or `--dump-grains` path, is
  refused with exit 2 before anything is written (`SOURCE is empty: ...`, `OUT is empty: ...`,
  `OUTDIR is empty: ...`, `--dump-grains needs a PATH`), so an empty or blank SOURCE never
  searches YouTube for an empty string and an empty path never writes hidden `.wav`/`.mp3` files
  in the current folder. An existing SOURCE path is read literally, including a file name that
  begins or ends with a space (`" song.wav"`, `"song.wav "`); trimming applies only to URL and
  search text that names no existing path. `gk --record` refuses an empty or missing OUT
  (`gk --record -e 'grid 2'` and `gk --record run tresillo.gk` print the usage instead of recording),
  an empty or missing `--dump-grains` path, or a missing, empty or unreadable script (including `run -` on empty stdin; a valid `--dump-grains` path writes the take's grain log after recording), any
  script/OUT/`--dump-grains` collision (`refusing to overwrite the script ...`,
  `refusing to overwrite the output ...`), and a grain-log path that names a folder, an existing
  directory or a path under a file (exit 3, `cannot write grain log ...`), before opening the mic
  or creating the take folder. The take folder is `recordings/` beside OUT: `OUT/recordings` when
  OUT is an existing folder, otherwise `recordings/` in OUT's folder (`sub/recordings` for
  `sub/out.wav`), or `./recordings` when OUT has no folder part (a trailing `..` or a missing
  folder before `..` resolves lexically like the output name, so `newdir/..` and
  `missing/../newdir/` write their take in `./recordings` and create no missing `newdir` or
  `missing`); a `recordings` file or folder in
  the current folder does not affect a take written under `sub/out.wav`. That folder is checked the
  same way: an existing unwritable one or a file in its place is refused with exit 1
  (`Record failed: cannot write in sub/recordings: ...; choose a writable folder` or
  `Record failed: sub/recordings is a file, not a folder; remove it or choose another folder`;
  `./recordings` when OUT has no folder part) before `● Recording` or any capture. After the folder
  check the capture backend and source are planned before anything is created: a missing capture
  backend or a `--record-device` name this audio server does not offer fails with
  `Record failed: ...` (exit 1), without creating the take folder or printing `● Recording`. A take is saved
  as `<take folder>/rec-<YYYYMMDD-HHMMSS>.wav`;
  when that name is already occupied (two takes started in the same second, or a folder or
  dangling symlink sits there), the later take is saved as `rec-<stamp>-2.wav`, then `-3`, ...
  instead of overwriting it or writing through a link. An aborted take (Ctrl-C/SIGINT, SIGTERM or
  SIGHUP) stops the recorder child, deletes the partial file and prints `record stopped by signal
  N; partial take discarded`; if the file cannot be removed the message names its path and the
  error instead. A backend that writes a file that is not a
  RIFF/WAVE file (or a truncated WAV) fails with `Record failed: capture is not a RIFF/WAVE file —
  bad take left at PATH` (the file is kept, not silently deleted, and named so it can be found). A
  chunk before `data` that declares more bytes than the take holds names the chunk instead of only
  `capture has no data chunk` (`chunk 'LIST' at byte 12 declares 9999 bytes but the capture is only
  48 bytes — bad take left at PATH`). A take file shorter than a 44-byte WAV header fails with
  `Record failed: <backend> wrote no audio to PATH` (empty or missing file) or
  `Record failed: <backend> wrote only N bytes to PATH (too short for a WAV header)` (nonzero
  bytes; the file is kept). Either message appends the recorder's last stderr line after ` — `
  when there is one; a quiet empty exit 0 adds ` (and said nothing)`, and a nonzero exit with no
  stderr adds ` (exited with status N, and said nothing)`. A valid
  RIFF/WAVE take shorter than 0.5 s prints `TOO SHORT — … (under 0.5s: no pulse to latch)` on
  stdout, and otherwise one with RMS below 8 (16-bit scale) prints
  `SILENT capture — … (below rms 8: nothing was on the input)` (naming a contending holder when
  another process holds the input), followed by
  `Refusing to grind it. Kept at PATH — pass that path to use it anyway.`; gk exits 1 without
  rendering and the take stays on disk for use as SOURCE (so `--record 0.2` records and keeps a
  take but renders nothing). A usable take prints `✓ …` and `Source ← PATH` before the script
  renders it. A non-empty script whose surviving statements cannot
  place grains (`bogus 3`, `pick random`, `;`, an empty or dropped `mix ""` layer, `euclid 0 8`,
  a placement that empties itself like `pat x... | mute 1` or `grid 2 | mute 1`, or a `slice`
  after such a placement — a `slice` fills the implicit grid only when no placement statement
  survives) is refused the same way with its parse notes and the evaluator's
  `the script placed no grains: ...` line, or `mute removed every grain: nothing to write` when
  the `mute` removed every placement (a zero-hit `euclid` or empty `mix` names itself; otherwise
  `add a placement ...`), because it could only drop its statements after the take. A placement
  that may still land on a longer source (a sparse `pat ....x cyc 30`, whose first hit is past
  10 s) is not refused: the pre-check looks one cycle of the longest `pat` ahead. A ranged
  placement is left to the real run's evaluator too: range snapping and the grid/pattern windows
  depend on the measured beat, so the synthetic 500 ms beat cannot prove a range places no grain
  (on a 2 s take at a 400 ms beat `grid 4 @ 75..100` places a grain at 1600 ms although the
  synthetic beat snaps its range to nothing). The synthetic
  source is the requested take length (10 s when unknown), so a dense placement that fits a short
  take is accepted (`--record 1 -e 'pat x cyc 0.0003'` places 6667 grains on a 1 s take); a slot
  overflow or a `pat` cycle past the pre-check's 16384-beat clamp is left to the real run's
  evaluator note instead of being refused as having no placement. A missing OUT name with a trailing separator
  (`newdir/`) writes `newdir.wav`/`newdir.mp3`; an existing folder still gets `out.wav`/`out.mp3`
  inside it.
- `gk --record SECONDS` accepts only `0 < SECONDS <= 3600` (a take longer than one hour is
  refused with exit 2 before a recorder is spawned, e.g. `--record 1e12` prints
  `--record takes at most 3600 seconds (one hour), not "1e12"`); zero, negative and non-finite
  values are refused the same way; a word before `-e`/`run` that is not a number at all
  (`--record 15s -e 'grid 1' out.wav`, `--record abc run FILE out.wav`) says
  `--record takes seconds, not "15s"` instead of calling the script and OUT extra words,
  and the shorthand spelling (`--record 5s 'grid 1' out.wav`) names the duration-like word
  the same way instead of reporting `out.wav` as an extra word after OUT.
  An empty or whitespace-only `--record-device` and an unknown
  `--record-backend` are refused at parse with exit 2 (`--record-device takes a capture source
  name (see gk --list-inputs), not ""`, `--record-backend takes one of ..., not "bogus"`) before
  any take directory is created or the mic opens.
- Every dropped-statement note is returned with the output. The bot and the terminal must show it, never
  hide it. The note never carries user content to a log.

## Determinism

One seed, one RNG stream, drawn in statement order. The same script, the same source and the same seed
give the same bytes. With no `seed` statement the seed is 0 (checked: two runs of `gk -e 'grid 2 | pick random'` are
byte-identical, and equal to `seed 0`); the one-line form has no `--seed` flag, so write `seed N` in the script. Operators that draw no random numbers (`grid`, `slice`, `euclid`, `pat`, `mute`, `speed`, `snap`, `stretch`, `gain`) leave the stream alone. `backwards` and `pick random` draw. The legacy modes (`rw`, `q`, `poly`) were removed on 2026-12-16, so
there is no legacy draw order to match; the surviving script pins in `crates/gk-grains` tests and
`crates/gk-cli/tests/lang_mode_pins.rs` are the regression check (a pin moves only when the oracle re-pins
on purpose).

## Examples

1. Default automix (the removed `amc` with no flags; its script form):
   `slice *1 | grid 2 | pick random` (a grain is one beat, docs/language.md `l`; `/2` is half a beat, not the default)
2. Euclidean tresillo, 8 slots, grains of a quarter beat:
   `slice /4 | grid 1 | euclid 3 8`
3. Named tresillo cycle on eighth-beat grains (the bot's `tr` preset):
   `slice /8 | grid 1 | pat tresillo | snap`
4. Half-speed mix with reversed grains:
   `grid 2 | pick random | backwards 0.5 | stretch 0.5`
5. Phasing 4 against 3:
   `slice 80 | grid 1 | poly 4 against 3`
6. A 9/8 aksak, uneven gaps that euclid cannot give:
   `slice 250 | grid 2 | pat +2,2,2,3`
7. Seeded, reversed grains across four beats:
   `seed 7 | grid 4 | pick random | backwards 0.3`
8. Sparse, mostly reversed, long grains with a soft edge:
   `slice 400 env 12 | grid 2 | euclid 2 8 | backwards 0.8`
9. Slowed, staccato grains phasing 5 against 4:
   `slice 60 | grid 1 | poly 5 against 4 | stretch 0.8`
10. A bad statement, kept with a note:
    `slice 200 | grid 2 | eucld 3 8 | backwards 0.5` → `'eucld 3 8' (statement 3): unknown operator 'eucld' (dropped); did you mean 'euclid'?` and the other three run.
11. Two layers at different levels:
    `grid 1 | pat tresillo | gain 0.5 | mix "pat bembe | gain 0.8"`
12. Different grinds in different parts (the opening tresillo, a sparser last quarter, reversed
    grains in the second quarter):
    `grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50`
13. Read the opening from another part of the source:
    `grid 1 @ 0..25 from 50..75`

## Existing modes as scripts

The bot presets come from `~/gk-bot/bot.py` STYLES (the Telegram buttons; `rn` is random words); `commands.py`
maps typed presets and legacy amc-style tokens to gk script statements, and the bot runs those scripts through
`gk -e`. The table maps the removed amc flags to their script form (historical: the amc command line was
removed on 2026-12-16, so the script column is today's command).

| old `amc` flag | script (today's command) | notes |
|---|---|---|
| `amc` (default, `rw`, bot `rw`) | `slice *1 \| grid 2 \| pick random` | `w` becomes the `grid` argument; `l` becomes `slice` (and must come before `grid`, or it does not reach the grid grains). `*1` is the real default (`l` is 1 beat, docs/language.md): `slice /2` was wrong here (hash check below). |
| bot `hs`: `l /2 ss 0.9 s 0.85` | `slice /2 \| grid 2 \| speed 0.9 \| stretch 0.85` | direct (`ss` in the bot flag is written `speed` here). |
| bot `tr`: `m q pat tresillo snap` | `grid 1 \| pat tresillo \| snap` | the removed amc `q` placed a grain on every slot (gap fill on by default, `fg`), the script only on the hits. On `tests/reference/seam2_click_120bpm_22050.wav` the historical amc wrote 94 grains (270244 frames, `--seed 7`), the script 36 (seed 7: sha256 `e9e046cc…`; checked against the current binary 2026-12-21). |
| bot `bm`: `m q pat bembe snap` | `grid 1 \| pat bembe \| snap` | `bembe` brings its own `cyc`/`acc` (see `pat` above). |
| `m q ek K en N` | `grid 1 \| euclid K N` | the removed amc `q` tiled one cycle per beat and filled the rests; `ek`/`en` become `euclid`. On the click fixture the historical amc `m q ek 3 en 8` wrote 188 grains (267422 frames), `grid 1 \| euclid 3 8 \| snap` 71 (seed 7: sha256 `15b37086…`; checked 2026-12-21). |
| `m q pat NAME` | `grid 1 \| pat NAME` | `pat` uses the pattern's own 2-beat cycle, amc one cycle per beat. On the click fixture `grid 1 \| pat tresillo` writes 36 grains and `grid 1 \| pat tresillo cyc 1` 71 (both seed 0; checked 2026-12-21). |
| bot `py`: `m poly pr 4;3` | `grid 1 \| poly 4 against 3` | `pr` ratios map to `poly A against B`; `pr` bands (`:low-high`) are decided out of v1 (oracle, 2026-12-17: one render-wide `band LOW HIGH`, one source per script). |
| `env P` | `slice LEN env P` | an argument of `slice`, not its own operator. |
| `rv P` | `backwards P` | draw order: legacy order kept (see Determinism). |
| `snap` | `snap` | operator. |
| bot `ls`: `m lib sim lk 6` | `gk lib SRC OUT --policy sim --clusters 6` | a separate tool, not a script operator (section below): it clusters measured grain features over the whole source, which the v1 operator set does not express. The Rust port's `rv` reverse coin is seed-stable (`lib_plan.rs` `reverse_draws`; the Python reference's was unseeded, ALGORITHMS.md §7.5), so seed-stability is not the reason it is out. |
| bot `lc`: `m lib con lk 8` | `gk lib SRC OUT --policy con --clusters 8` | same. |
| `s`, `ss` | `stretch`, `speed` | direct (`ss` is the legacy alias; write `speed`). |
| `c` bands, `2:` second source | not in v1 | no `layer`, no `source2` in v1. |
| `pr` band `4:1-2000` | not in v1 (decided 2026-12-17) | per-stream band and `source2` are out of v1: one render-wide `band LOW HIGH` (last wins, `band raw` clears it, shared with `mix`), one source per script; `gk lib --band` covers repeated-band renders. |

The `amc` default is not the script's length: on `tests/reference/seam2_click_120bpm_22050.wav` `amc` writes 213655 frames (19 grains) while `slice *1 | grid 2 | pick random` writes 264600 frames (12 grains), so the script differs in length on purpose: the script expresses the hits, not the sliding window (a row with a measured difference is not a byte-for-byte equivalent). `rw` slides a window over the grid and fills one beat of output per step (crates/gk-grains/src/lib.rs `plan_rw_core`), which `slice`, `grid` and `pick random` do not express.

**Hash check (porter, 2026-12-12, debug gk built 02:14Z from d1810f1, seed 7, on `tests/reference/seam2_click_120bpm_22050.wav`, 22050 Hz).** No row is byte-identical:

| mode | amc (`--seed 7`) | script | result |
|---|---|---|---|
| rw | sha256 `d82f27d6…`, 213655 frames, 19 grains; log is `window start_ms length_ms` (`0 1532 510`) | `seed 7 \| slice *1 \| grid 2 \| pick random` | sha256 `b88b2a52…`, 264600 frames, 12 grains. `slice /2` gives `c79a3a94…` with the same 12 grains and frames, so `slice` changes bytes even when it changes neither. |
| q | `m q pat tresillo`: sha256 `1bedc02d…`, 270244 frames, 94 grains, places 0, 128, 255 (two slots per hit); `m q ek 3 en 8`: sha256 `23ab9d3a…`, 267422 frames, 188 grains | `seed 7 \| grid 1 \| pat tresillo \| snap`; `seed 7 \| grid 1 \| euclid 3 8 \| snap` | At the 2026-12-12 check: sha256 `468dd754…` (36 grains, places 0, 383, 765) and `e40a4f1e…` (71 grains, places 0, 191, 383) — **superseded**: the 2026-12-14/16 re-checks recorded `e9e046cc…` and `d1bc3b76…` (the 12-12 values are kept only as history); after the phase wrap (`fa646a7`, 2026-12-16) `pat` is still `e9e046cc…` and `euclid` is `15b37086…`. amc tiles one cycle per beat and fills the rests (`fg`), the script places only the hits, and `pat` uses its own 2-beat cycle. |
| poly | sha256 `1008b3bc…`, 264600 frames, 166 grains; first source times 5525 and 11050 ms | `seed 7 \| grid 1 \| poly 4 against 3` | sha256 `566b4325…`, 275514 frames, 142 grains; first grains at source 0 and 128. Default `pr` is `4;3`, but amc's draw order differs (Determinism). |

Second check (porter, 2026-12-12 08:38Z, release gk, seed 7, on `tests/reference/hallucination/real_rhythm_100bpm.wav`): still no byte-identical row, and the lengths differ too.

| mode | amc (`--seed 7`) | script | result |
|---|---|---|---|
| rw | sha256 `17d9c343…`, 266384 bytes | `seed 7 \| slice *1 \| grid 2 \| pick random` | sha256 `12d1457f…`, 352844 bytes. |
| q | `m q pat tresillo`: sha256 `d3966a03…`, 366162 bytes | `seed 7 \| grid 1 \| pat tresillo \| snap` | sha256 `bd9a2e08…`, 352844 bytes. |
| poly | sha256 `11b8f52b…`, 352844 bytes (same bytes three runs) | `seed 7 \| grid 1 \| poly 4 against 3` | sha256 `f4f401e6…`, 372952 bytes: longer than amc's, though the earlier table measured fewer grains (142 against 166). |

Also found: `amc m poly` and `amc m q` write `sample24_rw.wav` (the legacy `_rw` output name), and their `--dump-grains` log is the `place_ms source_ms reversed` columns while `rw`'s is `window start_ms length_ms`, so a byte comparison is the only check shared by amc and script. The script form needs `seed N` written in the script (`gk -e` has no `--seed` flag; `gk lib` has one and the removed amc had one), and `gk -e` takes the source and output as positionals: `gk -e 'SCRIPT' SOURCE OUT.wav`. The `lib` form is decided: it is a separate tool, not a script operator. `lib` clusters measured onsets across the whole source (`gk lib` below), which the v1 operator set does not express. The Rust port draws its `rv` reverse coin from the `amc` seed (ALGORITHMS.md §7.5; the Python reference's coin was unseeded), so `m lib rv` does promise its bytes from a seed; the reason it stays out is the clustering, not the coin. `gk lib` is that tool (`crates/gk-cli/src/lib_cmd.rs`; the section below); the legacy `amc m lib` was removed on 2026-12-16.
Re-check (porter, 2026-12-12 19:20Z, debug gk at f5cc4de, seed 7, same click fixture): every hash in both tables above reproduces exactly, so the table is not stale: `rw` amc `d82f27d6…` / script `b88b2a52…`, `q pat tresillo` `1bedc02d…` / `468dd754…`, `q ek 3 en 8` `23ab9d3a…` / `e40a4f1e…`, `poly` `1008b3bc…` / `566b4325…`. No row is byte-identical, as the tables say.
Re-check (porter, 2026-12-13 05:40Z, debug gk from dad0ead, seed 7, same click fixture): unchanged again, so the language work since has not moved parity: `rw` amc `d82f27d6…` / script `b88b2a52…`, `q pat tresillo` `1bedc02d…` / `468dd754…`, `q ek 3 en 8` `23ab9d3a…` / `e40a4f1e…`, `poly` `1008b3bc…` / `566b4325…`.
Re-check (porter, 2026-12-14 06:51Z, release gk from HEAD 2d12311, seed 7, same click fixture): `rw` amc `d82f27d6…` / script `b88b2a52…` and `poly` amc `1008b3bc…` / script `566b4325…` are unchanged, and the amc `q` hashes are still `1bedc02d…` (`pat tresillo`) and `23ab9d3a…` (`ek 3 en 8`). The `q` script rows moved with the language work since dad0ead: `grid 1 | pat tresillo | snap` is now `e9e046cc…` (was `468dd754…`) and `grid 1 | euclid 3 8 | snap` is now `d1bc3b76…` (was `e40a4f1e…`), both deterministic over two runs. Still no row is byte-identical.
Re-check (porter, 2026-12-16, release gk from 6e60e05, seed 7, same click fixture): unchanged again — `rw` amc `d82f27d6…` / script `b88b2a52…`, `q pat tresillo` amc `1bedc02d…` / script `e9e046cc…`, `q ek 3 en 8` amc `23ab9d3a…` / script `d1bc3b76…`, `poly` amc `1008b3bc…` / script `566b4325…`. Still no row byte-identical; the differences are the documented ones (amc `q` fills rests and tiles per beat, script `pat`/`euclid` place only hits in their own cycle; `poly` draw order; `rw` window slide not expressed by `slice|grid|pick`).
Re-check (oracle, 2026-12-16, bundled release gk from 9941ab4, seed 7, same click fixture, two runs): unchanged again — `rw` amc `d82f27d6…` / script `b88b2a52…`, `q pat tresillo` amc `1bedc02d…` / script `e9e046cc…`, `q ek 3 en 8` amc `23ab9d3a…` / script `d1bc3b76…`, `poly` amc `1008b3bc…` / script `566b4325…`. Full sha256: rw `d82f27d689bcbe8984e566e702f672aabb18a884bd88d835af470e06d1bdff6e` / `b88b2a522059c2f15266bac9fdbb2478b3a99896821b58b7a00acd52caad754e`, q pat `1bedc02dd0182d36dc6d746f75b5a64ef9c4ea4c991da5955a6c040ae2207dd3` / `e9e046ccca86c9cd2efd90559d685a5f28ff18f6aed2f97409a8a75e90b2f70a`, q ek `23ab9d3a26ce49ac6999ad692d7893bfacf8610be92dd269d15d93907c53b443` / `d1bc3b762cf6697abbf8d213f5179b84b01a2fec73944aec5ab47a42e6f32786`, poly `1008b3bc5ff54060566b2155eaea61353a56b58d06c15ab8aa3210c35b44da58` / `566b432534e38d7a8b2973c88663131f955a3521c968ab144455c5134774cceb`. Still no row byte-identical.
**Pins today (2026-12-18).** `crates/gk-cli/tests/lang_mode_pins.rs` pins the surviving script rows of this table: `rw` and `poly` by exact sha256 (`b88b2a52…`, `566b4325…`), and the two `snap` rows by exact frame count plus samples within 4 LSB of the committed self-goldens `tests/reference/lang_mode_pins/{pat,euclid}_snap_script.wav` (oracle accepted, `1fbfbd1`: phase-vocoder trig differs by ULPs across platforms). On Linux `pat` is `e9e046cc…` and `euclid` is `15b37086…`. The four `amc` hashes above are historical evidence only: the legacy `amc` command line was removed on 2026-12-16 and has no test today. If a script pin moves, L2 changed behaviour and the oracle re-pins on purpose — the test never edits a pin to pass.

**`lib` is not in the script language** (decided 2026-12-13, and the legacy `amc m lib` command was removed
2026-12-16). Scripts do not gain a `lib` operator; `lib` clustered measured onsets across the whole source,
which the v1 operator set does not express. It becomes a separate tool, `gk lib`, next to `gk repl`.
The command line below was reviewed by oracle (2026-12-17: whole-track `--tempo`, repeated `--band`, and
the six behavioural pins below) and implemented in `crates/gk-cli/src/lib_cmd.rs` with the mixer
restored in `crates/gk-mix` (the `lib` goldens remain in `tests/reference/lib_*.json`). The oracle's
independent CLI check is `oracle-lib-goldens --gk PATH` (tests/reference/rust-oracle): it renders the
five CLI-level m1/stereo goldens and compares frames, exact int16 samples, head and full sha; the
axis/cluster golden needs the in-crate measurement test. The four mono m1 goldens came from the raw
`AutoMixerRunner` render (matched exactly by `crates/gk-mix/tests/lib_render_goldens.rs`), while
`gk lib`'s WAV — like `gk -e` and the Python CLI's `_save_mix` — is levelled by
`normalize_loudness`. The oracle's Rust generator `oracle-lib-cli-view`
(tests/reference/rust-oracle) verifies the raw full sha and adds the levelled `cli_*` fields to
those goldens (byte-identical to the retired Python `make_lib_cli_view.py`); the comparator checks
the CLI WAV against them. Oracle
run 2026-12-17 on gk built from c5f9bcd: all five cases PASS exactly (5 of 5, exit 0):

```
gk lib SOURCE OUT.wav [--policy sim|con] [--clusters K] [--seed N]
                      [--slice LEN] [--env PCT] [--speed R] [--tempo R]
                      [--backwards P] [--band LOW HIGH]... [--dump-grains PATH]
                      [--pick N] [--low-memory]
```

`OUT` follows the same naming rule as `gk -e`/`gk run`: an existing folder gets `out.wav` and
`out.mp3` inside it, a `.wav`/`.mp3` name keeps that extension (and swaps the other), and any other
name gets both extensions appended; a missing folder-style `newdir/` or `newdir/.` is not created as
a folder, so it writes `newdir.wav` and `newdir.mp3` (write `newdir/out.wav` to have `newdir` created).

What it does: the same measured, clustered, sequenced walk as `docs/ALGORITHMS.md` §6. The beat grid is
`beat_track` followed by `gk_grid::grid_ms` (the beat floor: fewer than 4 tracked beats becomes the even
500 ms grid; a source shorter than two grid periods keeps its tracked beats as they are) before
`grain_positions`, exactly as the script and the old `render_lib` (crates/gk-cli/src/main.rs history).
Noise and short sources still
produce grains; the tool never returns "no rhythm". Grain positions are grid beats that fit the grain
inside the source (`0 <= b <= total_ms - grain_len`), with the legacy tiled-position fallback
(`0, grain_len, 2*grain_len, ...` up to `total_ms - grain_len`) when fewer than 2 positions fit. Each
grain is measured on four axes (spectral centroid, RMS, onset density, HPSS percussive ratio);
rank-calibrated against the grain set; k-means into K clusters (clamped to 1..n, empty clusters dropped);
then a distance-weighted Markov chain over the clusters (`sim` stays near the current cluster, `con`
jumps far) picks a random grain within each cluster until
`M = max(1, round(total_ms / grain_len))` grains are emitted, rounded half-to-even
(`round_ties_even`, as the old main.rs); the output is those grains in order. Stereo is measured on the
channel mean and rendered per channel. Fewer than `max(4, K)` grains is a degraded run and says so
with a `note:` on stderr, like the script's notes.

Defaults match the removed lib mode: `--policy sim`, `--clusters 6`, `--seed 0`, `--slice *1` (one beat),
`--env 8`, `--speed 1.0`, `--tempo 1.0`, `--backwards 0`, no band, no grain log.

- `--slice LEN` takes the script's forms (`250`, `250ms`, `/N`, `*N` beats; default `*1`). One beat is
  `gk_grains::beat_interval` (median of positive grid diffs, half-to-even) of the floored grid, falling
  back to 120 ms when the grid has no interval (the legacy `grain_base_ms`); so `*1` is 500 ms on a floor
  grid and 120 ms on a sub-1000 ms source with no tracked interval.
- A `--slice` longer than the source is clamped to the source's end with a `note:` on stderr, as the
  script's `slice` is (a huge value such as `999999999999` used to request an impossible buffer and
  abort); a positive all-digit length too large for i64 (`--slice 999999999999999999999999`, with or
  without `ms`) is such a huge slice and clamps the same way, and so does a positive all-digit `*N`
  (`--slice *999999999999999999999999`). `--slice /N` and `--slice *N` require a positive
  whole-number word like the script's `slice`: `--slice /1e2`, `/1.5`, `*1.5` and `*1e2` are
  rejected with `needs N as a positive whole number, not '...'`, `/0`/`*0`/negatives say `needs N
  above 0`, and `/1e309` says `needs N as a positive finite whole number`. A `/N` whose length is
  under 1 ms (`--slice /1000000`, or an overflowing all-digit `/N`) exits 2 with `--slice /N is
  shorter than 1 ms, you wrote ... (try --slice /4); use a larger slice` and writes nothing,
  matching the script's refusal of a zero-length `slice`. A malformed bare length is named with the
  script's reason (`--slice 1e400` and `--slice nan` say the length must be a finite whole number of
  ms, `--slice 2.5` and `--slice abc` a whole number of ms, `--slice 0` must be above 0), then
  exits 2. A detached trailing `ms` after the length (`--slice 250 ms`, flags in any position: after
  OUT, before SOURCE and OUT, after SOURCE so the bare `ms` would become OUT, or with SOURCE/OUT
  missing so it would be taken as the source) exits 2 naming the attached form
  (`write the 'ms' suffix attached: --slice 250ms (not --slice 250 ms)`) instead of a positional error. `--speed` and `--tempo` are refused with exit 2, before any stretching, when the stretched
  grains would pass the script's stretch-work limit or the finished mix would pass its render-frame
  limit (`speed is too small ...` / `tempo is too small ...`), instead of allocating an impossible
  buffer; a speed so large that every grain rounds to 0 frames or a tempo so large that the finished
  mix rounds to 0 frames is also refused (`speed is too large ...` / `tempo is too large ...`)
  instead of writing a silent 0-frame WAV/MP3.
- `--env PCT` is a whole number 0..50, as `slice`, with an optional `%` suffix; a fractional,
  non-finite or out-of-range value is rejected (exit 2) instead of accepted or clamped. A detached
  trailing `%` (`--env 8 %`, flags in any position) exits 2 with `write the '%' suffix attached: --env 8% (not --env 8 %)`.
  `--env`, `--speed`, `--tempo`, `--backwards`, `--seed`, `--clusters` and `--policy` name a
  malformed, non-finite or out-of-range word with the script's own reason (`got 'abc'`,
  `must be a finite value > 0`, `must be above 0`, `is too large`); `--clusters` rejects
  `1.5`, `1e2`/`100.0` (whole but not decimal), `NaN` and `1e400` as such (`must be a whole
  number >= 1`, `must be a finite whole number >= 1`), keeps `is too large` for values above
  i64 (`1e30`), and `--policy` names an unknown word (`got 'SIM'`) or an empty value.
- `--clusters K` is an integer >= 1 (legacy `lk` was 1..64; 0 is rejected, not clamped); K is then
  clamped to 1..n against the grain count.
- `--policy` accepts `sim` / `con` and the legacy aliases `similarity` / `contrast`.
- `--speed R` is legacy `ss`, not script `speed`: it tempo-changes the summed int16 grain slot **after**
  band and reverse, **before** the envelope, so each grain's rendered length and the concatenated output
  length change. It is not slot-preserving.
- `--tempo R` is legacy `s`, not script `stretch`: it is the whole-track pitch-preserving stage
  (`apply_whole_track_speed`, `change_tempo` on the finished mix, which floors the float mix to int16
  first). The script word `stretch` moves grain starts and is a different operation. Known parity caveat:
  on row 43 `lib_s` (`s 1.3`, `env 0`) 12 of 54955 samples differ by max 5 LSB over the 4 LSB tolerance;
  new tempo goldens pin the measured residual or declare their tolerance before comparing — do not claim
  <=4 LSB.
- `--band LOW HIGH` (positive cutoffs, `0 < LOW < HIGH`) may be repeated; each flag adds one band layer, summed onto the same slot exactly as
  the legacy `c a,b;c,d` list. One flag is one band; no flag is raw. A missing or bad pair is named
  with the script's reason (`--band 100` says `--band takes two frequencies in Hz with low < high
  (e.g. --band 200 3000)`; with SOURCE and OUT already given, a stray word after a valid pair
  such as `--band 200 3000 foo` says `--band takes two frequencies in Hz with low < high, got
  extra word 'foo' (e.g. --band 200 3000)`). (Multiple bands fit existing lib
  goldens, e.g. `band_list_golden.json` and `mq_lib_ss_stereo_golden.json`; this is the standalone tool's
  repeated band, not the script's one render-wide `band` (per-stream band is decided out of v1).)
- `--backwards P` draws from a separate seeded stream: grain selection draws from the `--seed` stream
  (`lib_sequence`), reverse draws come from the salted legacy reverse stream (`reverse_draws`), `P=0`
  draws nothing, `--backwards` is not interleaved with selection, and `reversed` in the log is that same
  draw list. Python's reverse coin was unseeded (ALGORITHMS.md §7.5), so reversed bytes are Rust-stable,
  not Python byte-parity.
- `--dump-grains PATH` writes the three-column edit list (`place_ms source_ms reversed`) on the legacy
  slot grid: `place_ms = i * grain_len`. That is the pre-speed, pre-tempo slot time, not where the grain
  lands in the output: actual starts diverge when `--speed != 1` (lengths change) or `--tempo != 1`
  (whole-track stretch). Pinned to the legacy slot grid; no true-output-start golden.

OUT writes the matching WAV and MP3, refuses to overwrite the source or output, creates a missing folder,
and rejects an unknown flag (`--bogus` or `-x`, a word starting with `-` other than `-`) with exit 2, as `gk -e` does. The global `--pick N` (which search result
to use when SOURCE is a search query or URL) and `--low-memory` (accepted for compatibility, no effect)
work in any position, before or after `lib`, as they do for `-e`, `run` and `repl`. An empty source (0 frames) is refused with
exit 2 (`the source has no audio (0 frames) ...`) instead of writing a padded 1 ms grain; a source shorter
than 0.5 ms (e.g. 1 frame, whose length rounds to 0 ms) is refused the same way
(`the source is shorter than 0.5 ms ...`) instead of padding it into a 1 ms grain.

```
gk lib song.mp3 out.wav                              # sim, 6 clusters (bot ls)
gk lib song.mp3 out.wav --policy con --clusters 8    # glitchy jumps (bot lc)
gk lib song.mp3 out.wav --slice /2 --env 0 --backwards 0.5 --seed 7
gk lib song.mp3 out.wav --band 20 1000 --band 1000 15000 --tempo 1.3
```

Recipes that use `snap s 0.95 env 12` (the removed grind presets) map to `snap`, `stretch 0.95` and `slice ... env 12`,
so they can be written as v1 scripts. Anything outside the list above stays on the CLI flags.

## Decisions (resolved open questions)

Decided here (were open in rev 1): `lib` is not a v1 operator; second source is not in v1, `layer` is replaced by `mix`;
named patterns are their own `pat` operator; `speed` (`ss` alias), `snap` and `env` are in v1 (`env` as a `slice` argument);
an unreadable source fails the script; the CLI keeps writing a 16-bit WAV and a 320 kbps MP3 per render (there are no
`--mp3` or `--wav` flags to choose between them) and scripts name no output format in v1; `repeat` is cut and there are no loops in v1.
Also decided 2026-12-17 (oracle #2704): per-stream `pr` band and `source2` are out of v1 (one render-wide
`band LOW HIGH`, one source per script); `gain R` is the 15th operator (linear amplitude factor on placed grains,
so `mix` layers can differ in level).

Resolved since rev 1:

- `lib` mode (bot `ls`/`lc`) is a separate `gk lib` tool, not a script operator (decided 2026-12-13;
  oracle review 2026-12-17: `--tempo` is the whole-track stage, `--band` repeats). Implemented in
  `crates/gk-cli/src/lib_cmd.rs` + `crates/gk-mix` and verified by the oracle CLI check against the
  five m1/stereo goldens (levelled `cli_*` view, exact) plus the documented pins (floor grid,
  repeated bands, whole-track tempo, per-grain speed, dump three-column slot grid, separate reverse
  stream, 120 ms fallback, rejects/aliases); `--band LOW HIGH` is checked at flag parsing like the
  script's `band` (`0 < LOW < HIGH`, finite numbers; a bad word is named, both words when neither
  is a number) and exits 2 before any analysis or render starts; the script's `band` operator drops
  an invalid band with a note and keeps rendering.
- `grid` default window for the `q` presets (`tr`, `bm`): the placement (`pat`, `euclid`, `poly`)
  replaces the grid list and brings its own cycle, so the presets do not depend on the grid window
  (`grid 1 | pat tresillo` gives the same grains as `pat tresillo`).
- The `speed` column in `--dump-grains`: **not in v1** (oracle, 2026-12-15). The log keeps three
   columns (`place_ms source_ms reversed`) for every script. Reasons: (a) the log
   is a stable three-column text diffed against the committed goldens, and a fourth column would break
   that diff; (b) `speed` and `snap` leave the log unchanged on purpose, like `band`: on the
   click fixture `grid 2 | pat tresillo` renders 275514 frames and `| speed 0.5` renders 286760 with
   the same log (checked 2026-12-15); (c) `speed` is already a field of the edit list
   (`Edit::speed_milli`), so the operator goldens cover it without a log change. If a future debugging
   need appears, add a separate `--dump-edits` rather than widen the shared log.

## What v1 deliberately leaves out

No variables, no functions, no conditionals, no loops, no live editing. A live loop is L4 at the earliest.
