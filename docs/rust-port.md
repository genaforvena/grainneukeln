# Rust port

Goal: grainneukeln as one Rust codebase, with no Python left: beat detection, grain slicing,
mixing, the gk script language (`gk -e`, `gk run`, `gk repl`), mic capture and the browser build
(`web/`). It ships as **self-contained binaries** for Linux, Windows and old Macs, which is a main
reason for the port.

## Scope: scripts, CLI and browser

The program keeps the **gk script language, the separate library mixer `gk lib` and the source side
of the CLI** (`gk -e`, `gk run`, `gk repl`, `gk lib`, `--record`, `--list-inputs`, YouTube
search/download and local decode) and the browser build. On 2026-12-16 the owner directed the removal
of the legacy `amc` command line, terminal UI, cutter, phone remote (pult), Uxn ROM control and
series sweeps, with their crates, tests and docs (`gk-cutter`, `gk-feedback`, `gk-pult`, `gk-series`,
`gk-tui`, `gk-uxn`, `uxn_ctrl/`). The library mixer (`crates/gk-mix`) was restored on 2026-12-17 as
`gk lib` (`crates/gk-cli/src/lib_cmd.rs`), not as a script operator; its levelled output matches all
five m1/stereo goldens exactly (oracle commit 2c08bcb).
`docs/parity-matrix.md` is the oracle-owned historical checklist; rows for removed surfaces are
superseded by this owner decision.

`docs/parity-matrix.md`, owned by `oracle`, has one row per capability (entry point in the
Python code, the CLI flag or TUI screen, its Rust location, the oracle check that covers it,
status `todo | ported | verified | owner decision pending`). It was built from the code,
`README.md` and the scripts; it remains the record of what was checked. The Python implementation
was deleted in `ba13e5e` (tag `python-final` on `67af1f9`) and the legacy front ends followed on
2026-12-16 (Scope above).

## Delivery targets (hard requirements)

- Linux x86_64 and aarch64 (static, musl), Windows x86_64 (MSVC), macOS x86_64 with a
  deployment target as old as the toolchain allows (`MACOSX_DEPLOYMENT_TARGET`, 10.12 or
  older if rustc still supports it) and macOS aarch64: five shipping targets, the five
  archives `.github/workflows/rust-release.yml` builds. Windows gnu (`x86_64-pc-windows-gnu`)
  is a CI cross-check target (`.github/workflows/rust.yml`), not a release artifact.
- **Pure Rust, no C or system library dependencies** (no ffmpeg, no libsndfile, no OpenSSL).
  **Single C exception: LAME** via `mp3lame-encoder` (owner decision 2026-12-07, through oracle DM
  #580: "MP3 must work; if there is a rust crate, nice, if not there should be a way"). LAME is C
  compiled into the binary by the `cc` crate and statically linked; no system library and no
  runtime dependency. It is chosen over `shine-rs` (pure Rust, LGPL-2.0) on measured quality. No
  other C dependency is added without a new owner decision.
  The C is behind the `mp3-encode` cargo feature of `gk-audio` (off by default, so a wasm
  build of the pure crates needs no C toolchain; `gk-cli` turns it on). mp3 decode is
  symphonia and stays available without it.
  Decode with `symphonia` at the source's native rate (no resampler: dropped by owner 2026-12-07, the product path never resampled; see `docs/parity-matrix.md`), FFT with `realfft`, WAV with `hound`, mic
  and playback through the platform player (not `cpal`: `cpal` 0.15 on Linux pulls `alsa-sys`,
  which links libasound; probe 2026-12-07 in scratch, `cargo tree -e normal`. Playback shells out
  to ffplay, afplay, paplay or aplay, as the owner decided; the REPL preview player lives in
  `crates/gk-cli/src/lang/player.rs`). On macOS and Windows the player also has `native` (order #705
  direction, 2026-12-08): gk-audio decodes the file and cpal plays it in-process, after ffplay and
  before the platform players. Not verified on a Mac or Windows machine yet; Linux never detects
  `native`. The CLI uses `clap`; the removed TUI used `ratatui` + `crossterm` and the removed pult
  used a small pure-Rust HTTP stack, both gone with those crates. A new dependency that needs a C
  toolchain or a system library needs a written reason and a cross-target check.
- The YouTube path is native Rust inside the binary (owner order #634, see "Deadline" below). Owner ruled
  against external programs for it, so `yt-dlp` is not a shipped dependency. Capture and playback keep the
  shell-out decisions recorded in "Capture" below. No Python anywhere in the shipped program.
- URL download works for many videos (native, no external program; the download is wired in the CLI).
  Owner ruling 2026-12-08 (#705): some videos are refused by YouTube (403, a proof-of-origin token is needed).
  Known limit for this release, open follow-up. Probed 12-08: dQw4w9WgXcQ and jNQXAC9IVRw download; 9bZkp7q19f0 and
  aqz-KE-bpKQ are refused by every client tried (MWEB, ANDROID_MUSIC, WEB_CREATOR, TVHTML5, WEB, ANDROID). Probing
  stopped at 17:00Z 12-08. Re-test 17:19Z 12-08, one `gk <url> <dir> amc` run each: 9bZkp7q19f0 still
  403 on every client (ANDROID, IOS, ANDROID_VR and the rest); dQw4w9WgXcQ downloaded a 3.4 MB webm into
  `downloads/`, and the run was then cut by a 150 s timeout in the render step (not the download). Free-text search stays native.
  Timed 17:32Z 12-08 (porter): dQw4w9WgXcQ with a release build (`cargo build --release -p gk-cli`, 8.8 s, incremental),
  `time gk <url> <dir> amc` = 2 m 08 s real, 17.7 s user. The download (~105 s, network-bound) is most of the wall time;
  the render is ~20 s CPU. A debug build was killed at 4+ minutes in the render, so do not time with debug.
  Output: `/mnt/mishe-scratch/porter-yt/timing-rel2-1729/`.
- The PySide6 GUI (`main_window.py`, `ui/`) is **dropped** (owner decision, 2026-12-06). The CLI and the browser
  build are the interfaces (the TUI was removed 2026-12-16); the GUI rows stay in the parity matrix as
  `dropped (owner)` with the date, so the decision is visible.

## What "same" means (the oracle)

Python was the reference the port was measured against. The rw plan drew CPython MT19937 in
`default_mixer` order (`gk-grains::pyrandom`), so rw grain starts and cuts matched the reference
sample for sample; the other mixers were judged by distributions until their draw order was
ported. The Python implementation was deleted in `ba13e5e` (tag `python-final` on `67af1f9`,
2026-12-08); the committed goldens in `tests/reference/` are the reference now. No tracked
`.py` files remain (see "Python removed from gate, CI, workflows and release" below).

One Python side effect is part of the draw order. The first `change_audioseg_tempo` in a process loads
`librosa.effects` lazily, and that import draws exactly one `getrandbits(32)` from Python's global `random`
(numpy is untouched). A seeded fresh process therefore draws it at its first tempo change (a snapped grain or
any grain with `ss` other than 1). The removed amc `q`/`poly` plan functions modeled it (`PyRandom::consume_effects_import`):
the snapped m1_F1 render matched the in-process Python output (max 1 LSB), and `SRC2_SNAP` matched its golden
(max 2 LSB). Those plan functions and the amc modes were removed on 2026-12-16; the current script path has no
caller of `consume_effects_import`, so it does not model that draw. A second mix in the same process (the removed TUI did this) would not draw it in Python; Rust does not model that yet.

1. **Feature oracle.** A script runs librosa on `tests/fixtures` and stores tempo, beat times
   and onset envelope as golden JSON. The Rust beat tracker must match within tolerance (tempo
   ratio, beat F-measure), tolerances fixed before the code is compared.
2. **Statistical oracle on output.** For a fixed seed set, Rust and Python outputs are
   compared on grain-length histogram, RMS envelope correlation, spectral-centroid spread and
   onset alignment to the source grid.
3. **Deterministic parts stay exact:** the beat grid, slice boundaries and config handling
   have bit-level tests ported from `tests/test_bit_identity.py` and friends.
4. **Cross-target check.** Every slice must build for the delivery targets above.

## The character to preserve: rhythm hallucination (non-negotiable)

grainneukeln is a *rhythm hallucinator* (README, `docs/HOW_IT_WORKS.md`). Beat detection never asks whether
the audio is rhythmic: it fits a pulse to whatever it finds and pulls toward a ~120 BPM prior, so white noise
"has" 23 beats at 112 BPM, and a real 400 ms click track reads 400.1 ms. Every grain then starts on that grid,
real or imagined. **The port must not fix this.** A tracker that answers "no beat here" on noise, errors
out, or snaps to the true tempo more cleverly than the original is a regression, not an improvement.

What the Python does, and so what the Rust must do, in order:

1. **Mono, source rate, no resampling.** Stereo is averaged to mono for beats and onsets only; samples are
   int16/32768 float32 at the file's own rate (`cutter/sample_cut_tool.py`, `beat_track(y=y, sr=sr, units="frames")`).
   The removed amc `m q` mixer kept the source's channels: one plan on the mono mix, every channel cut from the same starts,
   a reversed grain swapping channels (pydub `reverse` is `audioop.reverse` on the interleaved bytes), and grains
   placed on the flat interleaved canvas at `floor(ms * channels * rate / 1000)`. Checked bit-exact against Python
   for stereo at env 0 and with `rv 0.5` (porter 2026-12-07, probe outside the repo). `ss` on stereo was ported for
   the removed amc `m q`, `m poly` and `m lib` modes (porter 2026-12-08: the interleaved grain gets the tempo change, as `q` does). No
   Python golden checks stereo `ss` on `m poly` or `m lib`; the 3-tick gong closed loop rendered on q, poly, lib.
2. **`librosa.beat.beat_track` with its defaults:** mel-spectrogram onset strength (hop 512), tempo estimate
   from the onset autocorrelation weighted by the **log-normal prior centred on 120 BPM (`start_bpm=120`)**,
   dynamic-programming beat tracking with `tightness=100`, then `trim=True`. Port this faithfully, including
   the prior and the DP; do not substitute another beat tracker or tune constants.
3. **`beat_grid_floor` (`automixer/utils.py`):** fewer than 4 beats (including 0) on a source of at least 1 s
   is replaced by an even **500 ms grid across the whole source**, so beatless material still grinds. 4 or
   more beats are returned untouched. This floor is deterministic: it is tested **exactly**.
4. **The grid is the skeleton:** every grain starts on a beat and windows are measured in beats; integer
   ratios (`l /2 /3 *2 *3`) subdivide the same grid (milestones M2+, but the M1 grid and grain code must be
   built so this stays true).

Both regimes must survive: *locking* to a real pulse, and *hallucinating* one where there is none, with the
same regime on the same input (a drone or digital silence gives 0 detected beats, then the floor grid).

**Oracle fixtures and checks (tolerances fixed before the Rust is compared):** seeded white noise; synthetic
beatless ambient (filtered noise, hum with flutter); a steady drone; digital silence; the 400 ms click track
(Rust's beat period equals librosa's reading of the same samples within the stated tolerance; the README's 400.1 ms was measured on a different clip and rate, and beat times are quantised to the 512-sample hop, so the oracle's click reads 394.7 ms in librosa and that is the reference); a real-rhythm clip. For each, the Rust beat count and tempo are compared with
`librosa` run on the *same samples*: regime (0 vs more than 0 detected beats) must match exactly, beat count
and tempo within the tolerance written in `tests/reference/TOLERANCES.md`; over a set of at least 20 seeded
noise clips the **median detected tempo must sit near the prior** like librosa's, and no clip may error or
report "no rhythm". `beat_grid_floor` has exact tests (0, 1, 3, 4 beats; source under 1 s). The end-to-end
check also requires that the Rust render of every hallucination fixture is non-empty and grid-aligned.

## Milestone M1: "single line" end to end (target: tonight, 2026-12-06)

The first thing that must work is one vertical slice, not a wide horizontal layer. **One source
file in, one rendered WAV out, through the default mixer, no filters:**

    gk SOURCE DEST_DIR amc [seed N]      # the one Rust program (gk, gk.exe); no args = TUI, `gk cut` = cutter

- **In scope:** decode one audio file (WAV/mp3/flac/ogg, seam 1, done), onset envelope, tempo and beat
  tracking (seam 2), beat grid and snapping (seam 3), grain slicing and shapes (seam 4), the
  **default mixer** (`rw`) with the **band-pass off** (`rw_nobpf`), `--seed`, and WAV output.
- **Out of scope until M2+:** band-pass, tempo change, groove and every other effect; `poly`,
  `quantized` and `library` mixers; patterns and series; `--low-memory`; TUI, capture, pult, YouTube.
  None of these is dropped: they stay `todo` in `docs/parity-matrix.md`.
- **Reference:** the Python `rw_nobpf` mode, which `tests/test_bit_identity.py` already pins on fixtures.
- **Acceptance (all by the oracle, tolerances fixed before the Rust is compared):** the rhythm-hallucination
  fixtures above pass, and on at least three
  fixtures and a fixed seed set, the Rust output matches the Python one on tempo ratio and beat
  F-measure, output frame count (`fc`), grain-length histogram and RMS-envelope correlation;
  `cargo build --release` produces one self-contained binary that `tools/gate.sh full` accepts for all
  five shipping targets (plus the CI-only windows gnu check); the Rust CI is green on the commit that lands it.
- M1 is an **expansion base**: every later seam extends this binary, nothing is rewritten.

After M1 the order is: M2 effects (band-pass, tempo, groove, grain shape), M3 the other mixers,
patterns and series, M4 the full CLI surface (every flag), M5 the TUI, M6 capture, pult, YouTube,
M7 release CI and retiring the Python. The GUI is dropped (owner, 2026-12-06).

## Seams, in port order

1. audio I/O (decode, write) 2. onset envelope and tempo/beat tracking 3. beat grid
and snapping 4. grains and shapes 5. mixers (default, poly, quantized, library, patterns)
6. config and CLI 7. TUI 8. mic capture 9. `pult` server and `cutter` 10. release CI and
retiring the Python.

Each seam is a crate (or module) with its golden test, landed as its own commit.

## TUI: decisions (porter, 2026-12-07) — record only

`crates/gk-tui` and the TUI were removed on 2026-12-16 with the legacy `amc` command line
(Scope above). The decisions are kept as the record of the removed surface.

- Crate `crates/gk-tui`: `app` (model: screen stack, focus, amc line, key dispatch, no terminal state), `keys`
  (the `BINDINGS` table of `tui/app.py`), `help` (`HELP_TEXT` of `tui/screens.py` with Rich markup stripped),
  `render` (ratatui draw). Scripted-key tests run on ratatui's `TestBackend`.
- Ctrl+E from the source input: Python's focused Input takes the key (cursor to end), so it never reaches the amc
  bar there. Rust matches (owner decision, oracle golden focus_amc, 2026-12-07). From any other panel Ctrl+E focuses
  the amc bar.
- Plain letters (`q`, `i`, `?`) type into the amc bar while it has focus; control chords always run.
- Enter on the amc bar checks the line with the CLI's `parse_amc_line`, passed into `gk_tui::run` as a function
  (gk-tui cannot depend on gk-cli). The bar shows `ok: …` or `error: …`. Applying the line to panels comes with
  the panels seam.
- Source panel (panel 1): typed text lands in its input, as in Python, and Enter classifies it as URL, file or YouTube
  search with `gk-youtube`'s helpers (the CLI's own). Loading (download, beat detection, Run gating) is not ported yet.
- `?`, `q` and `i` type into the source input and the amc bar while they have focus, as Textual's Input takes them.
- Tab order: Python is Textual's default, which is DOM order: source, params (left column), mode, tracks (middle),
  run, uxn, outputs (right), then the amc bar. Rust keeps that order when the panels land; no reordering.
- Bare `--tui` parses with no positionals (`source`, `dest_dir` and `commands` are optional to clap; the amc run
  refuses a missing one with a usage line, exit 2). A terminal that cannot start exits 1 with the error, not a panic.

## Current state and port history

Current state (2026-12-18): the port is shipped as the crates in `crates/` and the gk script
language (`gk -e`, `gk run`, `gk repl`, `gk lib`, browser build in `web/`). The legacy `amc`
front end, TUI, cutter, pult, Uxn and series crates were removed on 2026-12-16 (Scope above);
the parity matrix is the live status list. The seam notes below are the dated record of what
was measured and against which golden; later seams built on them, so a note that says "still
to port" or "still open" describes the state on its own date, not today. The measured
tolerances and version pins in them still hold.

- Seam 1 (audio I/O) started 2026-12-06: `crates/gk-audio`. WAV decode and encode
  via `hound`, f32 scaling as `soundfile` (value / 2^(bits-1)). WAV PCM16/24 is bit-identical to
  the oracle's soundfile golden (`tests/reference/rust-oracle`, GREEN). mp3 decode via `symphonia`
  (pure Rust) is in, with a deterministic error-path test. Decode of mp3, ogg, flac, m4a (AAC or ALAC), aac (ADTS) and webm
  (Opus) runs on symphonia 0.6.1 with `symphonia-opus` 0.1.3 (pure Rust, MPL-2.0; the only pure-Rust Opus
  decoder that plugs into symphonia that I found). Gapless trims: mp3/flac and ogg Vorbis by symphonia, m4a by the MP4
  `elst` entries on the audio (`soun`) track (leading empty edits skipped; the first non-empty edit trims its
  media_time priming and cuts the tail at packet granularity, keeping packets whose start is below media_time +
  duration, and later non-empty edits append whole packets whose start is at or after their media_time and below
  their end, concatenated, as ffmpeg's MP4 demuxer does; porter 2026-12-21, multi-edit checked against ffmpeg on
  patched F1.m4a. ffmpeg's `mov_build_index` skips only *leading* `media_time == -1` entries: an empty edit after
  a non-empty one enters as a later edit at media time -1, appending packets from the start of the track up to
  its duration, and any other negative media time stays signed; an edit list of only leading empty entries
  presents no packets (0 frames), and an edit list that keeps no packets returns empty audio with the stream's
  rate/channels instead of "no decoded audio". Checked against ffmpeg 6.1.1 on 24 patched M4A variants
  (empty/trailing/middle/multiple empty edits, zero durations, -2 media time, all-empty, version 1; porter
  2026-12-22; test `an_empty_edit_after_a_non_empty_edit_appends_from_the_start_like_ffmpeg`). Like ffmpeg's
  `mov_read_elst`, the entry count field is ignored: the complete entries that fit in the `elst` box body are
  read (trailing partial bytes dropped), zero complete entries means no edit list, and when an `edts`/`elst` is
  duplicated the last box pair wins; every `elst` count is rewritten in place to its actual complete entries
  before symphonia decodes so a short declared count cannot fail the probe. Checked against ffmpeg 6.1.1 on
  patched F1.m4a (declared count 0/5, count smaller or larger than entries, no entries, duplicate elst/edts;
  porter 2026-12-22; test `patched_edit_lists_with_odd_counts_and_duplicate_boxes_decode_like_ffmpeg`)),
  multi-track M4A/MP4: ffmpeg's CLI auto-selects the audio track with the highest score
  `channels + 100000000*(has packets) + 5000000*(tkhd enabled / AV_DISPOSITION_DEFAULT)`
  (ffmpeg 6.1.1 `map_auto_audio` in `fftools/ffmpeg_mux_init.c`; ties go to the first track in
  the file, sample rate is not a tie-break); gk scores tracks the same way (sample table
  `stsz`/`stz2` count > 0 for packets, `tkhd` flags bit 0 for default), picks that track's
  `tkhd` track_ID (`mp4_default_audio_track_id`) and applies only that track's `elst` edits
  instead of always the first audio track (`decode_symphonia_with_edits` preferred track id).
  Checked against ffmpeg 6.1.1 on two-track M4A files (mono+stereo either order, 2+6 channels
  either order, equal channels with 44.1 vs 48 kHz, and disposition combinations: enabled mono
  first or second beats disabled stereo, both enabled or neither enabled -> stereo, neither
  enabled with mono first -> stereo; porter 2026-12-22; tests
  `default_audio_track_is_the_one_with_the_most_channels_like_ffmpeg`,
  `m4a_decodes_the_highest_channel_audio_track_and_its_edit_list`), webm/matroska by the OpusHead
  pre-skip of the ffmpeg-selected audio track's CodecPrivate (only when that track's CodecID is
  `A_OPUS`) and the Matroska DiscardPadding (converted at the decoded rate,
  rounded to the nearest sample like ffmpeg's av_rescale_q, both read in gk-audio since the decoder and mkv reader do not apply them; applied to the last
  BlockGroup carrying DiscardPadding of the selected track, never another track's, as ffmpeg 6.1.1 does: a positive value trims from the block's end only when
  it fits in the block's decoded Opus samples, a larger value is ignored, and a negative value
  trims |value| from the block's start clamped to the block; the block duration comes from the
  Opus TOC; porter 2026-12-22, test `webm_discard_padding_follows_ffmpeg_block_rules`),
  multi-track WebM/Matroska: the audio track is selected by the same ffmpeg score
  `channels + 100000000*(has blocks) + 5000000*(FlagDefault, default 1 when absent)`
  (`webm_default_audio_track`; ties first), and symphonia is given that TrackNumber; checked
  against ffmpeg 6.1.1 on two-track Opus WebM (mono+stereo either order, default on/off both
  tracks; porter 2026-12-22; test `webm_default_audio_track_follows_flag_default_and_channels`),
  multiplexed Ogg: among the BOS audio streams of a link (Vorbis/Opus headers), select
  `channels + 100000000*(has data pages)` (ties first) and filter pages to that serial
  (`ogg_select_audio_stream`); checked against ffmpeg 6.1.1 on multiplexed mono+stereo Vorbis
  and Opus Ogg (ffmpeg's own single-link Vorbis 128-sample-per-channel delta is unchanged;
  porter 2026-12-22; test `multiplexed_ogg_selects_most_channel_audio_stream_like_ffmpeg`),
  ogg Opus by the OpusHead
  pre-skip (only when the selected logical stream's first page starts with `OpusHead`; clamped
  to 24000 samples like ffmpeg's Ogg demuxer, not WebM) and the last Ogg granule
  position of the selected logical stream (the serial `ogg_select_audio_stream` picks above; the
  only audio stream when a link has one; gk-audio, since symphonia's Ogg reader leaves both to the
  caller; page walkers skip a leading ID3v2 tag, and a Vorbis comment containing "OpusHead" does
  not trigger a trim; Ogg Vorbis untouched). WAV and Wave64 also skip a leading ID3v2 tag (like
  AIFF, Ogg and WebM; ffmpeg's WAV/Wave64 demuxers accept one): the WAV chunk walk and the Wave64
  rebuild start after the tag (`read_wav`, `read_audio_bytes`, `decode_w64`; porter 2026-12-22).
  Chained Ogg files (several physical/logical links concatenated, usually with different serials) decode
  every link and join them in order, trimming Opus per link; an ID3v2 tag before any link (including
  between concatenated tagged links) belongs to that link and does not end the walk (`ogg_chain_links`/`decode_ogg_data`;
  porter 2026-12-21, corrected by oracle 2879: concatenated Opus links match ffmpeg's frame count and
  equal twice the single-link samples; ffmpeg 6.1.1 carries Opus decoder state across chained links,
  so its second link's samples differ from its own single-link decode; gk's per-link join is clean).
  Chained Vorbis matches twice the single-link samples too; ffmpeg 6.1.1 does not decode chained
  Vorbis cleanly (a 1 s single-page libvorbis link loses its last 128 samples, and two concatenated
  `F1.ogg` links gain 256 samples at the boundary), so its frame count differs from the clean
  per-link join while single-link `F1.ogg` matches the golden. Links whose sample rate or channel
  count differ are refused with `chained Ogg streams differ in format (...)`: ffmpeg's CLI keeps
  only the first link when the codec format differs (concatenated `F1.ogg` + `opus_trim.ogg`:
  logs `failed to create or replace stream`, 70560 frames), and for Vorbis links with different
  rates or channel counts it resamples and downmixes later links to the first stream's output
  format (concatenated 44100 Hz mono + 22050 Hz stereo Vorbis links decode in ffmpeg 6.1.1 to
  89284 mono frames at 44100 Hz, gk errors with this message); resampling was dropped (owner
  2026-12-07). Test
  `chained_ogg_links_with_different_formats_are_refused` (`gk-audio`). A later link that
  fails to decode (a chained download cut inside the second link, or a later link with
  damaged pages) is dropped and the complete earlier links decode, as ffmpeg 6.1.1 does for
  a cut last link (a half-cut second F1.ogg link adds 0 frames alone; the chain keeps the
  first link's 70560); a failed first link is still an error. gk stops at the first failed
  later link: ffmpeg resynchronises to a still later link after a torn page in the middle,
  gk does not. Test `a_cut_later_chained_ogg_link_keeps_the_complete_earlier_links`
  (porter 2026-12-22).
  All five match `tests/reference/decode_golden.json`
  (frames exact, head max diff at most 1 LSB, tolerance 4); verdict stays with oracle. The golden also covers
  ALAC in M4A, trimmed Ogg Opus, 64-bit float WAV and 18-byte WAVEFORMATEX PCM32 WAV (oracle 2026-12-18,
  same frame-exact / 4 LSB head bound).
  A WAV cut short (data shorter than the header claims: a cut download, a crash mid-write) decodes the frames
  present, as Python's readers do (`rebuild_wav` normalizes the chunk walk; porter 2026-12-13: `half.wav`, a
  88244-byte file whose header claims 176400 bytes of data, decodes to 44100 frames, the same count soundfile
  reads). The same fallback accepts layouts hound rejects but soundfile and ffmpeg read: odd-sized chunks with
  their pad byte, RF64 headers (64-bit RIFF/data sizes from `ds64`, as ffmpeg writes; porter
  2026-12-21, rendered bytes equal the same audio as RIFF), 32-bit PCM in an 18/40-byte WAVEFORMATEX `fmt `, and 64-bit float samples (plain or
  WAVE_FORMAT_EXTENSIBLE, converted to f32; porter 2026-12-18), non-byte PCM widths rounded up to ffmpeg's whole-byte
  containers (12-bit reads as signed 16-bit, 20-bit as signed 24-bit), 64-bit signed PCM normalised by 2^63 and
  converted to f32, and WAVE_FORMAT_EXTENSIBLE codec selection from `wValidBitsPerSample` as ffmpeg 6.1.1 does
  (valid bits 0 falls back to `wBitsPerSample`): a 24-bit PCM layout with a 4-byte frame (plain `wBitsPerSample`
  24 or 32-bit container with 24 valid bits) is ffmpeg's `pcm_f24le` (Adobe Audition "24.0 float"), decoded as
  32-bit floats times 2^-23, and other valid-bit widths read that many bits per sample ignoring `wBlockAlign`
  (porter 2026-12-22; `wav_reader_needs_rebuild` bypasses hound for these layouts, checked against ffmpeg 6.1.1 on
  mono fixtures; tests `non_byte_and_64_bit_pcm_wavs_decode_like_ffmpeg`,
  `audition_24_0_float_wavs_decode_like_ffmpeg_pcm_f24le`,
  `extensible_valid_bits_select_the_codec_like_ffmpeg`). The WAV chunk walk also follows ffmpeg 6.1.1's
  duplicate/missing chunk rules: the first `fmt ` wins, the last nonzero `data` chunk wins, a zero-size `data`
  chunk means the rest of the file from its body and stops the scan (overriding an earlier `data`), a 14-byte
  WAVEFORMAT `fmt ` defaults its missing bits to 8-bit unsigned PCM, and `data` before `fmt ` is accepted;
  RF64/BW64 require a leading `ds64` and use its 64-bit `data_size` for every `data` chunk regardless of the
  chunk's 32-bit size (a zero-size `data` keeps scanning for RF64, stops for BW64); Wave64 rejects a top-level
  riff size below 72 bytes (larger ones, even past EOF, are ignored), keeps its last-`fmt `/last-`data` header
  rules, walks chunks with ffmpeg's exact advances (a `data` chunk skips its body unaligned; a 15/17-byte `fmt `
  body reads 16 bytes, so the next chunk is misaligned and rejected), and after a `data` chunk ends resumes at a
  later `data` GUID as ffmpeg's `find_guid` does (a chunk of size <=24 leaves the position after its header,
  retried once after the probe pass within ffmpeg's 5 s / 5 MB limits), and a Wave64 cut inside its
  `fmt ` chunk header or body is refused without panicking (ffmpeg 6.1.1 exits 183/187 on those
  prefixes too) (porter 2026-12-22; tests
  `duplicate_fmt_and_data_chunks_follow_ffmpeg`,
  `zero_size_data_takes_the_rest_of_the_file_and_stops_scanning`, `fmt14_defaults_to_8_bit_like_ffmpeg`,
  `w64_rejects_a_top_level_size_below_72_like_ffmpeg`,
  `rf64_uses_ds64_data_size_regardless_of_chunk_raw_size`,
  `w64_small_chunk_after_data_resumes_at_later_data_like_ffmpeg`,
  `w64_odd_fmt_body_misaligns_the_walk_like_ffmpeg`,
  `w64_cut_inside_the_fmt_chunk_is_refused_not_panicked`; a fresh malformed WAV/W64
  differential probe against ffmpeg 6.1.1 (`/var/tmp/gkwavprobe/wav_probe_fresh.py`,
  `wav_mutate_probe.py`, `w64_probe_fresh.py`; 2026-12-23: 25 WAV shape cases + 150
  deterministic header mutations, 26 W64 cases) matched acceptance and whole-frame counts,
  except ffmpeg's unstable sample drops for odd `wBlockAlign` values and CLI clips too short
  for the beat grid, where gk renders a few extra frames or reports no beat; a same-day fresh
  AIFF/AIFC FORM/COMM/SSND/rate/bits/channel probe (`/var/tmp/gkwavprobe/aiff_probe_fresh.py`,
  29 cases) matched except empty/no-SSND streams the CLI declines for lack of a beat and
  ms-rounded slice lengths), G.711 A-law/μ-law WAV
  (tags 6 and 7, expanded to 16-bit linear PCM with the exact ITU tables ffmpeg decodes; all 256
  codes checked; ffmpeg selects the codec from the tag alone and decodes one byte per sample
  whatever wBitsPerSample/wBlockAlign declare, porter 2026-12-22, tests
  `g711_wavs_ignore_declared_bits_and_block_align_like_ffmpeg` and
  `w64_g711_ignores_declared_bits_and_block_align_like_ffmpeg`), IMA ADPCM WAV (tag 0x0011, expanded to 16-bit linear PCM
  with ffmpeg's block/nibble decode; mono and stereo at 8-48 kHz match ffmpeg sample for sample;
  porter 2026-12-18) and MS ADPCM WAV (tag 0x0002, mono and stereo, expanded to 16-bit linear PCM
  with ffmpeg's `adpcm_ms` field-major header, coefficient, nibble and delta arithmetic; ffmpeg
  encodes at 8-44.1 kHz and crafted blocks match sample for sample, more than two channels refused;
  porter 2026-12-18). Both ADPCM decoders match ffmpeg on a trailing partial block when the
  remainder is at least the codec header (IMA: header sample plus complete 8-sample groups of
  4*channels payload bytes, leftover bytes ignored; MS: header samples plus every available
  payload byte); a remainder shorter than the header is dropped (porter 2026-12-18, oracle review
  of 9698240). Their header handling follows ffmpeg too (porter 2026-12-22, test
  `adpcm_header_fields_follow_ffmpeg_rules`): a fmt chunk of at least 14 bytes is accepted
  whether even or odd (ffmpeg reads fields past an odd body into the following RIFF pad byte;
  a 14-byte fmt defaults wBitsPerSample to 8) and a shorter one refused; MS ADPCM ignores
  wBitsPerSample, and gk's IMA ADPCM path accepts effective bits (WAVE_FORMAT_EXTENSIBLE's
  non-zero wValidBitsPerSample overrides wBitsPerSample) 0 or 4 and ignores the fmt
  extension's samples-per-block field, deriving samples per block from block align and
  channels (ffmpeg's `adpcm_ima_wav` also decodes 2/3/5-bit layouts and routes 8 bits to
  ADPCM_ZORK, which gk refuses); a zero block
  align makes the data chunk one block for both codecs. A WAV header declaring 0 Hz or 0
  channels is refused as unreadable (`AudioError::Decode`), matching soundfile and ffmpeg; before
  the guard a 0 Hz WAV reached `analyse`, divided by zero, and aborted on an unbounded grid
  allocation (porter 2026-12-18).
  AIFF/AIFC decode (`decode_aiff`) follows ffmpeg 6.1.1's `aiff_read_header`: the FORM size
  (at least 4) bounds the chunk walk, reads past the physical end are zero-filled, an SSND chunk
  under 8 bytes is invalid, and a valid COMM with no usable SSND data decodes zero frames. Frame
  count comes from the SSND length and offset, not the COMM frame field (a smaller stale COMM
  count does not truncate), and a FORM size still pending after an SSND chunk whose padded end
  (body + size + size%2) runs past EOF is refused (ffmpeg's `avio_skip` leaves `eof_reached`
  set, the odd-size pad skip does not clear it, and the next `get_tag` returns EIO); the
  80-bit rate uses ffmpeg's 64-bit wrapping round-half-up then
  positive 32-bit truncation (1.5 and rates at or above 2^31 are refused, 2^32+2^17 wraps to
  2^17); a single stray byte shorter than a frame is a decode error. Integer widths 0..=32 bits
  (0 maps to 8-bit PCM_S8) use the ceil(bits/8)-byte MSB-justified container (12-bit reads like
  the signed 16-bit value in its bytes); AIFC tags are ASCII case-insensitive: `none`/`twos` are
  bits-based PCM, `sowt` is fixed 16-bit LE, `in24`/`in32` fixed 24/32-bit BE, `raw ` fixed
  8-bit unsigned, `fl32`/`fl64` float and `ulaw`/`alaw` G.711 regardless of the declared COMM
  width; AIFC COMM under 22 bytes or a non-AIFF-C FVER version falls back to bits-based BE PCM.
  The walk also matches ffmpeg's per-chunk cursor rules: FVER consumes only its 4-byte version
  dword (plus the generic odd-size pad) and leaves any declared remainder unread; a zero tag
  after SSND and COMM stops the walk at the first sound chunk; a `wave` chunk declaring more
  than 1 GiB and a CHAN chunk under 12 bytes are refused; a CHAN descriptor list that runs past
  EOF is invalid, while a short one is left unread after its 12-byte header. An odd-size COMM
  chunk (17..=25 bytes tested) walks like ffmpeg 6.1.1 too: `get_aiff_header` rounds the size
  up and skips the rounded remainder, then the loop skips the odd-size pad again, so the walk
  lands one byte past the next chunk and an SSND after an odd COMM yields zero frames (not an
  error; an SSND before the odd COMM still decodes). Checked on patched variants
  against ffmpeg 6.1.1 and local libsndfile 1.0.37 (porter 2026-12-22, tests
  `aiff_rate_uses_ffmpeg_integer_rounding_and_32_bit_truncation`,
  `aiff_fixed_width_tags_and_zero_bits_match_ffmpeg`,
  `aiff_form_size_missing_data_and_short_frames_match_ffmpeg`,
  `aiff_odd_comm_skips_one_byte_too_many_like_ffmpeg`,
  `aiff_fver_wave_chan_and_zero_tag_follow_ffmpeg_walk`).
  AIFC `ima4` (QuickTime IMA4 ADPCM: 34-byte per-channel packets of 64 frames, big-endian
  header with 9-bit predictor and 7-bit step index, low nibble first) decodes like ffmpeg
  6.1.1's `adpcm_ima_qt`: per-channel state persists across packets and the header only resets
  it when the step index differs or the predictor is more than 0x7f away; an invalid step
  index above 88 drops that packet while later packets still decode (all-invalid non-empty
  data is unreadable), and a trailing partial packet is dropped
  (`aiff_ima4_decodes_like_ffmpeg`, checked against ffmpeg 6.1.1 on a mono noise file and
  crafted mono/stereo packets). AIFC `ADP4` (Westwood Studios IMA ADPCM, 4:1) decodes like
  ffmpeg 6.1.1's `adpcm_ima_ws`: no packet header; each group holds one byte per channel,
  its low nibbles form the first frame and its high nibbles the second, with persistent
  predictor/step-index state and ffmpeg's `(2*delta+1)*step >> 3` IMA arithmetic from
  predictor 0 and index 0; more than 2 channels is refused (`aiff_adp4_decodes_like_ffmpeg`,
  checked against ffmpeg 6.1.1 on mono/stereo vectors up to 5000/9000 bytes). An odd-length
  stereo payload leaves ffmpeg's last frame unwritten (allocator-dependent, changes with
  `MALLOC_PERTURB_`); gk emits that frame as silence to keep ffmpeg's frame count. AIFC
  `CBD2` (Cuberoot-Delta-Exact) and `SDX2` (Squareroot-Delta-Exact) decode like ffmpeg
  6.1.1's `dpcm` decoder: one byte per sample alternating channels, an even byte resets
  that channel's predictor to 0, then the signed delta (cube/64, or sign(i)*2*i*i) is
  added with int16 clipping; at most 2 channels, a trailing odd stereo byte is dropped,
  and a non-empty one-byte stereo payload is refused like ffmpeg's empty packet
  (`aiff_cbd2_and_sdx2_decode_like_ffmpeg`, checked against ffmpeg 6.1.1 on mono/stereo
  vectors). AIFC `MAC3`/`MAC6` (Macintosh Audio Compression/Expansion 3:1 and 6:1) decode
  like ffmpeg 6.1.1's `mace3`/`mace6`: 1 or 2 channels, persistent per-channel state,
  MACE3 groups two bytes per channel per group into 3 samples per byte (tables MACEtab1/2/3/
  4), MACE6 one byte per channel per group into 6 interpolated samples per byte with the
  adaptive factor; a trailing partial group is dropped and refused when nothing remains,
  and more than 2 channels is refused (`aiff_mac3_and_mac6_decode_like_ffmpeg`, checked
  against ffmpeg 6.1.1 on mono/stereo vectors and 80 random payloads up to 300 bytes).
  AIFC `G722` decodes like ffmpeg 6.1.1's `g722` decoder with default 8-bit codewords: the
  decoder forces mono regardless of COMM channels (COMM rate kept), each byte yields two
  samples, with the two-band adaptive predictor, quantizer adaptation and 24-tap QMF state
  persisting across the stream (`aiff_g722_decodes_like_ffmpeg`, checked against ffmpeg
  6.1.1 on 60 random payloads up to 1200 bytes across 1/2/3 COMM channels, crossing the
  22-sample history buffer wrap). AIFC `G726` maps to ffmpeg's `g726le` decoder at a fixed
  5-bit, 40 kbit/s code size: mono only (more than one channel is refused like ffmpeg's
  decoder init), little-endian bit packing with samples taken in 4096-byte packets (the
  leftover bits below one 5-bit code are dropped at each packet end), and ffmpeg's G.726
  predictor/quantizer-adaptation state persisting across packets
  (`aiff_g726_decodes_like_ffmpeg`, checked against ffmpeg 6.1.1 on 60 random payloads up to
  20000 bytes, including packet boundaries). AIFC `GSM ` (trailing space) decodes like
  ffmpeg 6.1.1's 13 kbit/s `gsm` decoder: 33-byte packets of 160 samples, MSB-first with the
  4-bit magic nibble consumed (only warned about when it is not 0xd) and persistent decoder
  state across packets; the decoder forces mono regardless of the COMM channel count (rate
  kept), a trailing partial packet is dropped, and non-empty data with no complete packet is
  refused like ffmpeg's "Packet is too small" (`aiff_gsm_decodes_like_ffmpeg`, checked
  against ffmpeg 6.1.1 on 80 random payloads up to 20000 bytes across 1-4 COMM channels and
  tag case variants). AIFC `Qclp` decodes like ffmpeg 6.1.1's `qcelp` decoder: 160 mono
  samples per packet (COMM channels ignored, rate kept), a 35-byte full-rate packet by
  default and 17-byte half-rate packets when a `wave` chunk after COMM has size >= 25 and
  byte 24 == 'H' (a wave chunk before COMM is ignored); the rate byte selects/validates the
  frame, packets carry persistent synthesis, LPC, pitch, postfilter and erasure state, a
  trailing partial packet still decodes as a frame (as ffmpeg feeds it), and the float output
  matches ffmpeg 6.1.1 bit-for-bit (`aiff_qcelp_decodes_like_ffmpeg`, checked against
  ffmpeg 6.1.1 on 220 random payloads across tag case, 1-4 COMM channels, rates 8-48 kHz,
  full/half rates, wave ordering, partial packets and empty data). AIFC `QDMC` decodes like
  ffmpeg 6.1.1's `qdmc` decoder: the `wave` chunk (size >= 48, after COMM) is the decoder
  extradata whose channel count (1-2), sample rate, frame size and block_align override COMM;
  a `frmaQDMC`/`QDCA` header selects a radix-2 inverse FFT (fft_size 64/128/256 -> order 7-9),
  checked noise bands and additive tones, outputting interleaved int16 (`aiff_qdmc_decodes_like_ffmpeg`;
  measured max difference 1 LSB over 30 structured files across mono/stereo, 8/22.05/44.1 kHz,
  five bitrates and checksum sizes, plus the oracle's 4 LSB tolerance; edge cases match
  ffmpeg: missing/short wave, zero block_align, channels 3, bad FFT are refused; an error
  after a decoded frame ends the stream keeping earlier frames; block_align > 4096 yields no
  audio; empty SSND is zero frames; a `wave` chunk whose declared size runs past EOF is refused
  like ffmpeg's `Failed to read extradata of size N` (it used to panic slicing past EOF;
  `aiff_qdm2_truncated_wave_extradata_is_refused_like_ffmpeg`, porter 2026-12-23)). AIFC `QDM2` (`qdm2.rs`, port of ffmpeg 6.1.1's `qdm2.c`)
  decodes the same `wave` extradata (`frmaQDM2`/`QDCA`, channels 1-2, group size, FFT size 64-256,
  checksum/packet size; bitrate selects the coding/coefficient tables): 16 sub-packets per packet
  (subpacket 9/10/11/12 synthesis data, 16-47 FFT tones, LE bitstream and VLC escapes), float MPEG
  synthesis filter and RDFT, softclip/hardclip int16 output (`aiff_qdm2_decodes_like_ffmpeg`;
  measured max difference 1 LSB over 70 probe files across mono/stereo, 16/20 tone levels, FFT 64/256,
  group 512/1024/odd, bitrates, plus random/error packets; refusals match ffmpeg: missing/short wave,
  channels 0/3, bad QDCA, FFT not 64-256, checksum <= 1, frame size > 512, block_align 0; trailing
  partial packet keeps earlier frames or errors with none; empty SSND is zero frames).
  MP3 output sample rate: ffmpeg's libmp3lame export (the Python tool's MP3) resamples an input
  outside the nine MP3 rates (8, 11.025, 12, 16, 22.05, 24, 32, 44.1, 48 kHz) to the nearest rate,
  ties to the higher one (12.345 kHz -> 12 kHz, 37.8 kHz -> 32 kHz, 28 kHz -> 32 kHz, 69 Hz and
  4 kHz -> 8 kHz, 96 kHz -> 48 kHz); the port had used the lowest rate at or above the source, so an
  odd rate such as 12.345 kHz produced a 16 kHz MP3 at the wrong speed/length (2026-12-22, test
  `mp3_output_rate_matches_ffmpeg_and_encodes_at_the_nearest_rate`). At a sub-8 kHz source rate the
  MP3 has more frames than the WAV. The output buffers were sized on the input frame count, so a
  4 kHz or 100 Hz WAV failed with `mp3 encode: flush: BufferTooSmall` (exit 3) and wrote nothing,
  where Python's ffmpeg resamples and succeeds. `encode_mp3` pins that output rate, sizes both the
  per-chunk and initial buffers on the resampled frame count, and linearly resamples inputs below
  16 Hz to 8 kHz before LAME (LAME's own resampler leaves an untrimmed startup transient there:
  12 Hz 1 s decoded 1.333 s, 3 Hz 2 s decoded 5.4 s; 16 Hz up keeps the source length, 100 Hz and
  4 kHz checked). Refuses an MP3 past 2^29 output frames with a message instead of growing a buffer.
  The sub-16 Hz resample and i16 quantization run per LAME chunk instead of materializing the
  whole expanded stream; a 49 KB 1 Hz source expands 8000-fold and previously took 1.2 GiB RSS
  and ~15 s, now ~107 MB and ~12 s with byte-identical MP3 output (2026-12-23).
  Native-rate MP3 bytes are byte-identical (8000, 11025, 22050, 44100, 48000, 96000 checked
  2026-12-18). Tests `low_sample_rate_input_resamples_up_into_a_sized_buffer` (`gk-audio`) and
  `a_low_sample_rate_wav_renders_to_wav_and_mp3` (`crates/gk-cli/tests/source_formats.rs`).
  WAV layouts match `tests/reference/audio_io_layouts_golden.tsv` (float32 mono 44.1k, u8 mono 8k,
  pcm16 3-channel 48k, pcm16 mono 37.8k; oracle 2026-12-06, 4/4 exact). The script CLI renders every
  supported source format end to end and an 8-bit WAV (`crates/gk-cli/tests/source_formats.rs`).
  A cut FLAC, Ogg, ADTS AAC or M4A download decodes the complete frames/pages/metadata present,
  as ffmpeg 6.1.1 does:
  `decode_flac_data` walks frames contiguously from the metadata end using frame CRC-16 and
  marks STREAMINFO total_samples unknown on the complete-frame prefix (symphonia refuses EOF
  before the declared count); `decode_ogg_data` retries an incomplete trailing page (or missing
  EOS flag) by trimming to the last complete page and setting EOS with a fixed Ogg CRC, keeping
  ffmpeg's rule that only header pages left means an error; a junk prefix before the first Ogg
  page is rejected while leading ID3v2 stays accepted; `decode_aac_data` walks complete ADTS
  frames and retries the prefix ending at the last complete frame when symphonia hits EOF
  (a file with exactly one complete frame plus a cut next frame fails symphonia's probe,
  which wants a second header, so the frame is decoded twice and the first half kept, matching
  ffmpeg; `aac_single_complete_frame_plus_cut_next_frame_decodes_like_ffmpeg`); a cut with zero
  complete frames (100 or 495 bytes of F1.aac, one byte short of its 496-byte first frame) is
  refused by gk (`not a readable .aac`) and by ffmpeg 6.1.1 too (`-i cut -f wav/f32le/null -`
  exits 69 with no packets; ffprobe shows a stream at sample_rate 0; a shell pipeline ending in
  `wc -c` reports 0 bytes and the pipeline's exit status 0, masking ffmpeg's failure).
  Malformed leading ADTS bytes are decoded more tolerantly than ffmpeg 6.1.1
  (`/var/tmp/gkwavprobe/adts_probe_new.py`, 2026-12-23): junk holding a fake 7-byte sync
  header before the stream, a header whose frame length runs past its frame or is zero, and
  an ID3v2 footer flag cut to 3 bytes still decode the full following frames in gk, while
  ffmpeg exits 234 or drops a frame; base, ID3v2.3/v2.4/footer/stacked tags, trailing junk
  or ID3 and two concatenated streams match;
  `mp4_trim_truncated_moov` trims a cut final `moov` to its last complete child box and trims
  an incomplete container child (`trak`, `mdia`, `minf`, `stbl`, `edts`, `dinf`) the same way,
  so a cut inside `trak`'s trailing box keeps the track metadata and audio, and rewrites a
  top-level box whose size field is 0 (ISO BMFF "runs to EOF") to its remaining length, so a
  final size-0 `moov` decodes like ffmpeg
  (`m4a_top_level_size_zero_extends_to_eof_like_ffmpeg`, porter 2026-12-23). A nested box
  whose size is 0 or runs past its parent's end is clamped to that end, and a malformed
  `edts` that swallows `mdia` is shrunk to its leading `elst` so the swallowed boxes stay
  track siblings like ffmpeg's flat atom reader
  (`m4a_nested_size_zero_and_oversized_boxes_decode_like_ffmpeg`, porter 2026-12-23). A
  size-4/8 `elst` is replaced by a `free` box spanning the rest of `edts` (ffmpeg drops the
  edit list), a size-8 `edts` folds its following sibling `elst` back inside, a size-8 `mdia`
  extends to the end of its parent so its trailing children stay inside it, and `elst`
  versions other than 0/1 are normalized to 0 (ffmpeg reads them as 32-bit entries), all
  matching ffmpeg 6.1.1
  (`m4a_size4_and_8_and_odd_elst_versions_decode_like_ffmpeg`, porter 2026-12-23).
  Malformed M4A box shapes probed against ffmpeg 6.1.1 on 2026-12-23
  (`/var/tmp/gkwavprobe/m4a_probe_e58.py`) differ only at the CLI for an edit list that leaves
  no audio samples. Both decoders produce a zero-sample stream (F1.m4a patched with one or two
  leading empty `elst` entries in v0 or v1, or a zero-duration edit:
  `/var/tmp/gkwavprobe/m4a_empty_elst.py`, porter 2026-12-23; ffmpeg writes a 0-byte raw
  stream, exit 0; gk decodes 0 samples and the CLI refuses a 0.0 s source like any empty source,
  `no beat was found in a 0.0 s source; nothing written`, exit 2, `docs/language.md`). A body
  with one entry and a declared count of 0 decodes the base audio in both (the count is taken
  from the box length); `mp3_pad_truncated_frame` zero-pads a cut trailing MP3 frame,
  which ffmpeg decodes as a full frame (one frame more than symphonia's demuxer would emit);
  `webm_normalize_segment` drops a SeekHead index and trims a cut trailing Cluster to its
  complete blocks (and ignores bytes after a known Segment) so symphonia's EBML iterator
  accepts a truncated or zero-padded WebM; an EBML unknown-size Segment (streaming/live WebM,
  size VINT all 1s) runs to EOF and is rewritten with a known size, decoding all blocks like
  ffmpeg (`webm_unknown_size_segment_decodes_like_ffmpeg`, porter 2026-12-23). A Cluster with
  no Timestamp element is rewritten with an explicit 0 Timestamp (ffmpeg defaults it to 0;
  symphonia previously emitted no audio), decoding the same samples as the base file
  (`webm_cluster_without_timestamp_defaults_to_zero_like_ffmpeg`, porter 2026-12-23); when
  adding the 3-byte Timestamp outgrows a narrow Cluster size VINT (1 byte holds at most 126),
  the rewritten size widens one byte in both the full and appended-Cluster paths
  (`webm_missing_timestamp_grows_narrow_cluster_size_vint`, porter 2026-12-23). Other
  malformed WebM shapes probed against ffmpeg 6.1.1 on 2026-12-23
  (`/var/tmp/gkwavprobe/webm_probe_new.py`) still differ only on malformed input: gk refuses a
  block naming an absent track (ffmpeg logs the invalid track and writes an empty stream);
  a junk prefix before the EBML header is refused like ffmpeg 6.1.1 (both skip a leading
  ID3v2 tag; `webm_refuses_junk_before_ebml_header_like_ffmpeg`, porter 2026-12-23). An EBML
  header whose own size is the unknown-size VINT is rewritten to end before the level-0
  Segment (widening the size VINT up to 8 bytes when header children exceed 16382 bytes) and
  decodes like ffmpeg (`webm_unknown_size_ebml_header_decodes_like_ffmpeg`,
  `webm_unknown_size_ebml_header_grows_size_past_two_bytes`, porter 2026-12-23). An EBML
  header whose known size ends on a clean child boundary (0, 16 before the DocType; 23, 27
  after it) leaves trailing header children at level 0; ffmpeg logs a missing doctype when
  absent and decodes, so the header size is widened to the Segment
  (`webm_early_ebml_header_size_decodes_like_ffmpeg`, porter 2026-12-23). A header with no
  DocType at all (clean known size or unknown size) is widened the same way and a `webm`
  DocType is injected, since symphonia requires one while ffmpeg logs it missing and decodes
  (`webm_missing_ebml_doctype_decodes_like_ffmpeg`, porter 2026-12-23). A DocType element
  whose value is not `webm` or `matroska` (empty, `WebM`, `matroskaX`, a long string, or the
  last of several) is logged as unknown by ffmpeg and still decoded; symphonia refuses it, so
  gk rewrites that element to `webm` and recomputes the header size when the payload length
  changes (`webm_unknown_ebml_doctype_is_ignored_like_ffmpeg`, porter 2026-12-23; probes
  `/var/tmp/gkwavprobe/ebml_misc_probe.py`, `/var/tmp/gkwavprobe/ebml_dt_more.py`; an
  unknown-size DocType child is refused by both). ffmpeg's numeric EBML header limits differ
  from symphonia's: ffmpeg accepts EBMLReadVersion 0, MaxIdLength 0..=4, MaxSizeLength 0..=8,
  DocTypeVersion any value and DocTypeReadVersion 0..=3 (refusing higher with PATCHWELCOME),
  while symphonia wants EBMLVersion >= 1, EBMLReadVersion == 1, MaxIdLength >= 4,
  MaxSizeLength >= 1, DocTypeVersion >= 2 and >= DocTypeReadVersion, DocTypeReadVersion
  1..=4, and a present DocTypeVersion; both take the last occurrence. gk refuses what ffmpeg
  refuses (read version > 1, max ID length > 4, max size length > 8, DocTypeReadVersion > 3)
  and rewrites the last occurrence of the other out-of-range fields to a value both accept
  (injecting DocTypeVersion `max(2, DocTypeReadVersion)` when absent), recomputing the header
  size (`webm_ebml_header_fields_match_ffmpeg`, porter 2026-12-23; probes
  `/var/tmp/gkwavprobe/ebml_field_probe.py`, `/var/tmp/gkwavprobe/ebml_range_probe.py`,
  `/var/tmp/gkwavprobe/ebml_missing_probe.py`). With a DocType
  present, sizes that cut a child or extend past it (20, 24, 28, 30, 32, 95, 127) are refused
  by both, while with no DocType the clean boundaries 0, 4, 8, 12, 16, 20 and 24 are accepted
  (0..29 ladder) and the rest refused by both
  (`/var/tmp/gkwavprobe/ebml_hdr_probe.py`, `/var/tmp/gkwavprobe/early_hdr_edges/`,
  `/var/tmp/gkwavprobe/early_hdr_edges2/nodt_*.webm`). Cluster
  splitting, BlockGroup/Block, DiscardPadding 0, missing keyframe flag, empty leading Cluster,
  no Cues and no SeekHead all decode in gk (reconstructed block shapes came out 24 samples
  longer than ffmpeg's in that probe's rebuilt segments). The probe's `ebml_laced` shape writes
  an extra frame-size VINT for a two-frame lace (the second size is the block remainder), so
  gk refuses its malformed Opus payload while ffmpeg decodes garbage; with the single stored
  size both decode the same blocks (`/var/tmp/gkwavprobe/laced_fixed_probe.py`). When the `fLaC` magic or its metadata is
  missing,
  `decode_flac_raw_frames` finds the first valid frame header, trims trailing tags and stops at
  the last complete frame (`flac_frames_last_end`, shared with the magic path), and wraps the
  frames in a synthetic STREAMINFO from the header's rate, channels and sample size, so raw FLAC
  frames decode like ffmpeg including trailing junk and a cut trailing frame
  (`flac_raw_frames_without_a_magic_decode_like_ffmpeg`,
  `flac_raw_frames_ignore_trailing_junk_and_truncation_like_ffmpeg`, porter 2026-12-22). A
  CRC-16 hits zero about once per 64 KiB of frame payload; `flac_frames_last_end` only accepts a
  zero as a frame boundary when the next bytes start a valid frame header or end the stream, so
  a valid encoder stream (e.g. ffmpeg's 4608-sample frames) no longer trims at an early zero and
  loses the rest of the audio (`flac_frame_walk_ignores_early_crc16_zero_in_payload`, porter
  2026-12-23). A file
  cut inside its first frame has no complete FLAC frame: ffmpeg starts a frame and fails (exit 69)
  only when at least 10 bytes after the metadata (or, raw, at the first frame) parse as a frame
  header, e.g. 300 bytes; gk refuses that as unreadable instead of decoding it as a valid empty
  stream. A metadata-only FLAC (whatever STREAMINFO's total samples field says) or metadata
  followed by trailing junk, tags, or fewer than 10 bytes of a first frame (including a complete
  6-byte header with no payload) decodes as an empty stream like ffmpeg. A raw frame cut shorter
  than 10 bytes fails in both (ffmpeg cannot detect the format).
  IMA ADPCM reads the step index as ffmpeg's 16-bit LE word (step byte plus pad byte) and stops
  at a block whose step index exceeds 88, keeping the complete blocks decoded before it and
  ignoring later blocks: a two-block mono file (`ima_block4` in probe19: block_align 4, second
  step bytes 0x70 0x2f = 12144) keeps the first block's single sample as ffmpeg does; a bad first
  block decodes nothing and is refused (`ima_invalid_step_index_keeps_earlier_blocks_like_ffmpeg`,
  porter 2026-12-22).
  Malformed-FLAC shapes checked against ffmpeg 6.1.1 (probe `flacprobe_new.py`, 2026-12-23):
  mismatched rate and channels match ffmpeg (both use the frame header); a second STREAMINFO
  block, max_blocksize 0 or below 16, and a STREAMINFO sample size disagreeing with the frame
  header are refused like ffmpeg (`flac_second_streaminfo_and_zero_max_blocksize_are_refused_like_ffmpeg`,
  `flac_streaminfo_sample_size_mismatch_refused_like_ffmpeg`); frames whose block size exceeds
  STREAMINFO max_blocksize are dropped as ffmpeg's "blocksize N > M" does (min > max alone is
  ignored; if no frame remains gk errors like ffmpeg), and a `fLaC` stream whose metadata chain
  never terminates (missing last flag or a block size past EOF) decodes as empty audio instead
  of raw-frame salvage (`flac_streaminfo_max_blocksize_drops_oversized_frames_like_ffmpeg`,
  `flac_broken_metadata_chain_with_frames_decodes_empty_like_ffmpeg`, porter 2026-12-23).
  Malformed Ogg/Vorbis header shapes checked against ffmpeg 6.1.1 (probe
  `/var/tmp/gkwavprobe/oggprobe.py`, 2026-12-23): the identification packet must be followed by
  a comment packet starting `\x03vorbis` and a setup packet starting `\x05vorbis`; ffmpeg
  accepts an empty/short body after those prefixes but refuses a missing or wrong type prefix
  (including a second identification packet), and gk now does the same before symphonia
  (`ogg_vorbis_comment_and_setup_prefixes_are_checked_like_ffmpeg`). ffmpeg ignores Ogg BOS
  flags (a first page without BOS, a later page marked BOS, or no BOS anywhere still decodes),
  while symphonia requires BOS on page 0 and rejects it later; gk normalizes the flags before
  decoding and only splits chained links at a BOS page that carries a Vorbis/Opus identification
  header (`ogg_bos_flags_are_ignored_like_ffmpeg`). All other probed header shapes
  (version, channels, rate, blocksize nibbles, framing bit, truncated/extra headers, wrong
  serial, page version, junk prefix, cut file) already match ffmpeg. A 1 Hz Vorbis stream
  decodes in both, but gk's output encoder then refuses the absurd duration.
  Malformed Ogg/Opus shapes checked against ffmpeg 6.1.1 (probes
  `/var/tmp/gkwavprobe/oggprobe4.py`, `oggprobe5.py`, 2026-12-23): OpusHead version 0-15,
  channels, mapping family and truncated/missing headers match ffmpeg (version 255, 0 or 8+
  channels, a truncated head, missing tags, a wrong `OpusTags` prefix or a second `OpusHead`
  as comment are refused by both). ffmpeg accepts any payload after an `OpusTags` signature,
  even an 8-byte comment packet, absurd vendor/comment lengths and junk; gk now rewrites the
  second Opus packet to a minimal 16-byte `OpusTags` comment header before symphonia decodes
  (`ogg_opus_tags_payload_is_ignored_like_ffmpeg`). ffmpeg's Ogg demuxer clamps the OpusHead
  pre-skip to 24000 samples (Ogg only; WebM/Matroska keeps the full u16, checked against
  ffmpeg 6.1.1 with pre-skip 65535: Ogg leaves 312 samples on `opus_trim.ogg`, WebM keeps
  153912-65535 = 88377); gk clamps the same way (`ogg_opus_preskip_is_clamped_to_24000_like_ffmpeg`,
  porter 2026-12-23). ffmpeg's Opus decoder likewise drops a repeated `OpusTags` packet after
  the comment header (logging a decoder error and keeping the rest), whether it is a separate
  page, repeated pages, appended to the audio page or after the EOS page; gk drops such packets
  in `ogg_normalize_opus_tags` before symphonia decodes, renumbering later pages of the stream
  and handing a dropped last page's EOS flag to the previous output page with its CRC recomputed
  (`ogg_duplicate_opus_tags_packets_are_dropped_like_ffmpeg`, probe
  `/var/tmp/gkwavprobe/ogg_dup_probe.py`; oracle review #3000/#3001 found and fixed the EOS
  carry CRC). Caveat: a duplicate `OpusTags` packet placed mid-page on the stream's EOS page
  makes ffmpeg's CLI stop output at the bad packet while gk keeps decoding the rest; on a
  non-EOS page or appended at page end ffmpeg logs the error and keeps all audio, and ffmpeg's
  CLI aborts with a decode-error-rate error when the bad packet shares a page with the first
  audio packets before any frame decoded, which gk does not model (gk has no error-rate cutoff).
  The Opus granule scan stops at the stream's EOS page like ffmpeg's demuxer, so a trailing
  page for the same serial after EOS (for example an empty page with granule 0) does not
  reset the final sample count (`ogg_opus_granule_stops_at_eos_page`, oracle review #3003).
  On a corrupt byte
  inside a frame ffmpeg drops different frames by CRC/resync than symphonia, so frame counts
  differ (probe13, 2026-12-22). A WAV whose odd-size chunk before `fmt `
  or between `fmt ` and `data` omits its RIFF pad byte is rejected by gk and ffmpeg 6.1.1
  alike (`fmt ` tag not found, or no `data` tag after the shifted chunk header; Python's
  `wave` also fails on the shifted `data`; the same rejection applies after a leading ID3v2
  tag; tests
  `unpadded_odd_chunk_before_fmt_is_rejected_like_ffmpeg` and
  `unpadded_odd_chunk_after_fmt_before_data_is_rejected_like_ffmpeg`). Mid-stream ID3v2 tags between MP3 frames are skipped cleanly by
  gk while ffmpeg's resync drops different samples (probe20, e.g. 13230 frames vs ffmpeg's 12719
  with a tag after one audio frame, 12078 after four); a tag placed immediately after the first
  MPEG frame makes symphonia's strict first-frame check reject that frame, losing a Xing/LAME
  delay/padding trim (14976 vs ffmpeg's 13230). Stacked ID3v2 tags before MP3 start, trailing
  tags, and ID3v2 tags before/between/after chained Ogg links match ffmpeg. Short MP3 cuts agree with ffmpeg too: after an ID3v2 tag
  and a Xing/Info or VBRI tag frame, `mp3_header_readable_like_ffmpeg` (used by `read_audio_bytes`
  and `read_mp3`) mirrors ffmpeg 6.1.1's `mp3_read_header` check and requires a valid frame
  header whose following frame also starts with a readable matching header; F1.mp3 cut to
  500..882 bytes (one or two frames after the Info frame) is refused like ffmpeg instead of
  decoding as empty audio, while 883 bytes (the third header's 4 bytes) still decodes (probe15,
  2026-12-22; `mp3_truncated_frame_pads_like_ffmpeg`).
  An ID3v2 tag declaring a size past EOF consumes the rest of the file and the MP3 is refused
  like ffmpeg's failed seek; a tag whose declared size lands mid-audio is skipped (the rest is
  decoded untrimmed, like ffmpeg); the 0x10 footer flag adds 10 bytes to the skip only on
  ID3v2.4 (v2.3 has no footer); and junk between the tag and the first MPEG frame suppresses
  the Xing/LAME gapless trim as ffmpeg's resync does (gk clears the LAME encoder string of
  that first frame so symphonia reads delay 0 and padding 0; porter 2026-12-23, test
  `mp3_id3_tags_and_junk_prefix_follow_ffmpeg_header_rules`). Junk between MPEG frames is skipped
  cleanly by gk and all frames decode sample-identical to the clean file
  (`mp3_junk_between_frames_is_skipped_cleanly`), while ffmpeg 6.1.1's resync drops one frame
  after the junk (fresh probe 2026-12-23: 2 s 44.1 kHz 128k MP3 with junk after 2 or 4 frames, gk
  88200 samples vs ffmpeg 87048, independent of 1..256 junk bytes; 20 bytes of `0xff 0xfb` junk
  after 10 frames decode 85896 in ffmpeg and are refused by gk). Accepted divergence (porter,
  2026-12-23): ffmpeg's loss is a version-specific resync heuristic on a corrupt stream, so gk
  keeps symphonia's clean skip instead of emulating it.
  Checked against ffmpeg 6.1.1 on
  patched F1.flac/F1.ogg/opus_trim.ogg/F1.aac/F1.m4a/alac.m4a/F1.mp3/F1.webm variants (porter 2026-12-22,
  tests `flac_cut_inside_a_frame_decodes_complete_frames_like_ffmpeg`,
  `flac_raw_frames_without_a_magic_decode_like_ffmpeg`,
  `ogg_truncated_page_decodes_complete_pages_and_rejects_junk_prefix_like_ffmpeg`,
  `aac_truncated_adts_decodes_complete_frames_like_ffmpeg`,
  `m4a_truncated_moov_tail_decodes_complete_metadata_like_ffmpeg`,
  `m4a_cut_inside_trak_trailing_box_keeps_track_like_ffmpeg`,
  `mp3_truncated_frame_pads_like_ffmpeg`,
  `webm_truncated_segment_decodes_complete_blocks_like_ffmpeg`).
  Resampling is dropped (owner 2026-12-07): no rubato usage anywhere.
- Seam 2 (onset, tempo, beats): `crates/gk-onset`, librosa 0.11 defaults (median onset envelope,
  120 BPM prior, DP tightness 100, trim). Golden tests on the seam-2 click clip and the 25
  hallucination fixtures (`tests/reference/hallucination/`). The tempogram autocorrelation uses a
  zero-padded FFT per frame (like librosa), so a huge sample rate (1 MHz makes the 8 s window
  15625 frames) no longer costs O(win^2) per frame (a 2 ms 1 MHz QDM2 clip used to take ~9 s).
- Seam 3 (beat grid): `crates/gk-grid`, pure Rust with no dependencies. `beat_grid_floor`
  (500 ms floor grid below 4 beats) with exact unit tests. Matches `beat_grid_floor_ms` in the
  hallucination golden on all 25 fixtures (H6, checked through the dump harness). Integer
  subdivisions of the grid landed later with the mixers and `l /N`/`*N` (`w` window divider).
- Seam 4 (grain placement, M1 `rw`): `crates/gk-grains`, pure Rust with no runtime dependencies.
  Ports `rolling_window` (windows of grid entries), `calculate_step` / `beat_interval` and the
  per-window grain count of the `rw` chunk loop; grains start on a seeded random entry of each
  window (splitmix64, so distributions match Python, not its exact picks). Gates: every grain start
  is a `beat_grid_floor_ms` entry on all 25 hallucination fixtures for dividers 1, 2, 4, 8 and seeds
  0 to 2 (`tests/hallucination_grid.rs`); window and grain counts equal the Python structure on the
  same 100 cases (checked with a throwaway script, not committed). `snap` (M1 `amc m rw snap`): each grain
  cuts `int(L * U(0.6, 1.4))` ms, then `snap_to_length` stretches it to exactly L (`plan_rw_snap`, `render_rw_snap`).
  Structure only: grain count and frame count match the plain `rw` (CLI: 28 grains, 74088 frames at seed 0 on
  m1_F1_canonical). `tests/reference/rw_snap_golden.json` is not a pick check (picks differ by design) and was
  made with window divider 2; the CLI uses 4, so the golden is open until oracle regenerates it. `snap` with `ss`
  is UNSUPPORTED. Grain shape: `env <0-50>` and `rv <0-1>` are ported for unity speed (`crates/gk-mix/src/shape.rs`,
  `plan_rw_shaped`). The reverse draw follows `_create_chunk`'s order (choice, then uniform when snapping, then
  `random()` when `rv > 0`). The envelope is pydub's fade_in/fade_out, which drops the last frame of a sub-100 ms
  fade-out, so a 120 ms grain is 2645 frames. `rw_env8_rv50_d4` head is exact (max 0 LSB, 74060 frames) on the
  CLI. The same shape ran on the removed amc `m q` and `m poly` modes (mono, int16; `cut_grain_i16` in `shape.rs`,
  reverse draw in the since-removed `q_plan::pick_grain`): default env 8 was the default there too. Checked
  bit-identical to the Python render (env 8 rv 0.5, env 8 rv 0, env 0 rv 0.5 on F1: 72720 frames for `m q` ek 3
  en 8, 70560 for `m poly` 4;3). pydub
  cuts `[floor(start), floor(start + len))`, one frame longer than the slot sometimes; a reversed grain reverses
  that whole chunk and keeps the slot's first frames. `ss` with env/rv landed later (parity row Grain
  envelope: frames equal, max 3 LSB by hand, no oracle golden).
- Seam 5 (output mix, M1 `rw_nobpf`): `crates/gk-mix`, depends on gk-audio and gk-grains only.
  `render_rw_nobpf` lays each grain as a `length_ms` slot (source slice truncated at the source end,
  rest silent), concatenates in plan order and cuts to `output_ms`. Unit tests: output length, bit-exact
  slices, truncation and silence, target cut, stereo interleaving. ms-to-frame rounding is floor (the M1
  golden confirms it: frame counts match exactly).
- Time stretch (M2, `librosa.effects.time_stretch`): `crates/gk-stretch`, depends on gk-audio only, own
  radix-2 FFT. Matches the four oracle golden cases (sine and grain, rates 0.5 and 2.0) within the fixed
  1e-4 tolerance; the worst case is about 6.7e-5 (librosa 0.11.0, the version the goldens were made with).
  Two details were needed to match librosa's complex64 and
  float32 arithmetic: the STFT spectrum is rounded to f32, and the phase accumulator is kept in f32.
  The reference is version-sensitive: 1.0.1 rewrote `phase_vocoder` (cumulative phase from angle
  differences at `floor(t)`, scipy magnitude interpolation, no phase-advance accumulator), so a
  Python venv with 1.0.1 disagrees with gk by O(0.1-0.5) on every non-power-of-two rate even though gk
  is exact against 0.11 (oracle 2026-12-12: `tests/reference/timestretch/manifest.json` records
  `librosa_version` 0.11.0; the repo `.venv` has 0.11.0, scratch venvs had 1.0.1). Pin 0.11.0 for any
  fresh Python reference or re-baseline every stretch golden together with an owner tolerance decision;
  do not loosen the 1e-4 bound.
  `change_tempo` ports `change_audioseg_tempo` (stretch, then int16 quantisation at scale 2**15-1 with clip
  and round-half-even) and `snap_to_length` ports `snap_to_length` (stretch to the target, then trim or
  zero-pad). `snap_to_length(audio, target_ms)` takes milliseconds like the Python: the stretch rate is
  `len_ms / target_ms` (not a frame ratio, which differs on 22.05k stereo), and the target length is
  `round_half_even(target_ms * sr / 1000)`. Seam 6 golden (`tests/reference/tempo_snap/`, compared in
  `crates/gk-stretch/tests/seam6_golden.rs`): all six cases pass, max abs diff 1 LSB against the fixed 4 LSB
  tolerance. Unit tests cover the grid, full-scale no-wrap, exact length and identity cases.
  Wired into `gk-cli` for whole-track `s` only: `apply_whole_track_speed` runs `change_tempo` on the
  finished mix (Python `AutoMixerRunner.run`), unity is untouched. The Python mix is a pydub
  `AudioSegment`, so the stretch sees int16 samples; the Rust mix is f32 and the phase vocoder is not
  scale-invariant to that rounding (`m lib s 1.3 env 8`: 4103 LSB against the unquantised input,
  4 LSB after quantising to the int16 grid first, against the seeded Python render `seed 7`).
  Quantise before stretching, exactly as the WAV export does: `floor(v * 32768)` clamped to int16.
  Rounding was tried and reverted (2026-12-12): the stretch read-back is `round(v * 32767)` (gk-stretch
  `quantise_pcm`), so a round here double-rounds and moved l2-pin `rw_l_w_s_ss` from the pinned,
  Python-matching bytes (max 30 vs Python) to max 5050; floor keeps them. Per-grain `ss` (Python `_create_chunk`)
  stretches each grain slot with `change_tempo`, and `gk-grains::plan_rw_speed` fills each window while its
  stretched output is below the step, as Python `while chunk_total < int(step)` does. F1 `amc l 250 ss 2`
  gives 77168 frames at seeds 1 and 2, the Python count at the same seeds. The parity row is now
  verified for the rw path and the single-band `c` path (`ss 2` golden `rw_ss2_golden.json`, head max
  1 LSB; `quantized_speed` test); other `ss` rates are out of that row's scope.
- Band-pass (M2, `crates/gk-filter`): `high_pass`, `low_pass` and `band_pass` port pydub 0.25's
  `high_pass_filter`, `low_pass_filter` and `band_pass_filer` on the int16 grid (state from frame 0,
  `int()` truncation toward zero, high-pass clamp before truncation). Self-check against pydub output on
  both committed fixtures at (200, 3000) and (50, 8000): 0 LSB, bit-identical. That check is a scratch run,
  not a golden. Single-channel rw with one band channel (`amc c 200 3000`, F1 seed 0) is wired in
  `gk-mix::render_rw_nobpf(.., band)` (filter per grain slice before the overlay, as Python does) and
  `gk-cli` parses `c <low> <high>`. Against `tests/reference/band_pass_rw_golden.json`: 74088 frames
  (exact) and the first 4096 int16 samples bit-identical (0 LSB, same head sha256). Verdict stays
  with oracle (parity row "Band filter string" was still `todo` on that date; later verified).
  Stretched (`ss`) with a band and the two-channel start_cut order landed later and are verified
  in the parity matrix.
- Seam 6 slice (M1 CLI, `amc`): `crates/gk-cli` runs decode -> beat_onset_envelope/beat_track
  (tightness 100, trim) -> grid_ms -> plan_rw (sample length 120 ms, divider 4, no target) ->
  render_rw_nobpf -> 16-bit WAV into `DEST_DIR/<stem>_rw.wav`. `--seed` defaults to the clock when
  absent. Frame counts match `tests/reference/m1_golden.json` for F1, F2 and F3 (seed 0): 74088,
  251370, 222264. The M1 reference is speed 1.0 and sample_speed 1.0 (oracle rebase, f73d794), so
  no tempo change is ported for M1. Open at M1 gate: tempo and beat F for F2 and F3 against Python's
  own seed spread (oracle's #35); the tolerance is not changed here.

## Schedule: full port in 24 hours (owner request, 2026-12-06 18:45Z → 2026-12-07 18:45Z)

M1 passed on 2026-12-06 (40-seed KS gate). The rest, in waves. Each wave ends at its checkpoint with the listed
matrix rows `verified` by the oracle, not `ported`. A wave that slips is cut down, not stretched: rows move to the
next wave only by a written line in the porter's wall, and the cut list below is applied in order.

| Wave | Checkpoint (UTC) | Scope | Done when |
|---|---|---|---|
| W1 engine | 12-06 23:30 | Section C complete: mixer choice (`rw`, `poly`, `quantized`, `library`), window divider, euclid, gap-fill, polyrhythm, snap, grain envelope, reverse, source B, series brackets, ranges, cartesian product, seed pack, filename labels; `c raw` and multi-band | every C row verified; one binary renders any `amc` line the Python accepts |
| W2 CLI + tools | 12-07 06:00 | Section A flags (all), G audio I/O, `--low-memory`, destination rules, D cutter, F YouTube via the optional external `yt-dlp` process, H grind scripts as series presets | every A, D, F, G row verified except capture and uxn rows; `--help` lists every Python flag |
| W3 TUI + pult | 12-07 12:30 | B: the full TUI on pure-Rust `ratatui` + `crossterm` (same screens, keys, HELP_TEXT); E: the pult server on std::net (no HTTP crate: `crates/gk-pult`, token gate, realpath jail, state read model; POST routes 501 until wired); A: capture (`--record`, devices) | B and E rows verified (TUI by scripted-keys test against the Python screen model); capture decision recorded (see below) |
| W4 release | 12-07 17:00 | M7: release workflow building and smoke-testing the five shipping targets (plus the CI-only windows gnu check) as one self-contained binary each, README and install notes rewritten, GUI decision applied, tag `python-final`, Python tree deleted | parity matrix has only verified or owner-decision-pending rows; Rust CI green on the tag |

Rules that hold for every wave: one seam per commit; the oracle verifies against Python on the statistical gate
(same grooves, different random picks) with tolerances fixed before the comparison; the hallucination gates H1-H8
stay hard; pure Rust only, no C or system library dependency in the shipped binary.

### W4 acceptance: end state (owner requirement, 2026-12-07 15:00Z)

After the migration the repository holds no old code or leftovers and looks presentable. Executed after the cut gate,
one deletion group per commit, gate after each, history kept (no force-push):

0. Tag `python-final` on the last commit that still has Python.
1. Delete every Python and legacy file (all `.py`, the Python packages, requirements and constraints, the PyInstaller
   spec and workflow, the Python CI, `run*.sh`, the Dockerfile unless replaced by a Rust one) and tracked junk
   (`downloads/*.mp3`, `.superpowers`, `bench/ f/ g/ output/ captures/ staging_obscura/ test_samples/` unless a Rust
   test uses them; what is used moves to `tests/fixtures`). `scripts/grinds/*.sh` become named presets in the Rust CLI
   and the shell files go.
2. Goldens stay as data in `tests/reference` or `tests/fixtures`; their Python generators go. Oracle probes and the
   release smoke become cargo tests or small sh. The plant's `checks/` and `duties.json` move under one directory only
   if the duty paths change in the same commit and the signals stay GREEN; otherwise README documents them.
3. Top level: `README.md LICENSE AGENTS.md Cargo.toml Cargo.lock rust-toolchain.toml .gitignore .gitattributes
   .github/ crates/ docs/ tests/ assets/` (if used), `presets/` or `tools/`, and the plant files.
4. README describes the Rust program: what it is, install from release binaries (Linux, Windows, old macOS), build,
   CLI and TUI use with the `amc` grammar, optional tools (`yt-dlp`, platform recorder and player), testing, layout,
   status. Python is mentioned only as the `python-final` tag.
5. `docs/` keeps architecture, the parity matrix as a record and this file condensed to what is true.

### Python removed from gate, CI, workflows and release (updated 2026-12-22)

The Python implementation was deleted in `ba13e5e` (tag `python-final` on `67af1f9`,
2026-12-08); `.github/workflows/ci.yml`, the Python packages and the PyInstaller build went with
it. `a67210f` (2026-12-16) removed the legacy `amc` command line, TUI, cutter, pult and Uxn crates.
0 tracked `.py` files remain as of 2026-12-22, none in the shipped program or in `checks/` (all ten check duties are shell: `checks/parity.sh`, `checks/disk-floor.sh`, `checks/push-lag.sh`, `checks/repo-tidy.sh`, `checks/bot-first-use.sh`, `checks/release.sh`, `checks/cross-target.sh`, `checks/rust-ci.sh`, `checks/build-only-release.sh` and `checks/signal-coverage.sh`):

| Where | What runs Python | Python files | Remaining replacement work |
|---|---|---|---|
| `duties.json` | the plant's duty producers, copied into the release `checks/` by `tools/release-sync.sh:9` | `checks/*.py` (0); the ten `checks/*.sh` duties (the sibling `gk-bot/bot_data.py` still serves `bot-usage` and `bot-feedback`) | none for `checks/` |
| `.github/workflows/rust-release.yml:127` | `sh .github/verify_macos_min.sh` reads the minimum macOS from `otool -l` (LC_BUILD_VERSION minos / LC_VERSION_MIN_MACOSX version) per load-command block; falls back to `vtool -show-build` | none | done 2026-12-21: shell port (`.github/verify_macos_min.sh`) |
| `.github/workflows/rust-release.yml:136` | `sh tests/reference/release_smoke.sh BIN OUTDIR` (0 GREEN, 3 UNKNOWN, 2 RED) | none | done 2026-12-21: shell port with the same exit contract (`tests/reference/release_smoke.sh`) |
| `tools/gate.sh` (full, optional) | `oracle-m1-dist40` on the 40-seed Rust renders; UNKNOWN when the renders are missing | none | done 2026-12-21: Rust comparator in `tests/reference/rust-oracle` |
| oracle checks and golden generators | `tests/lang_pin_check.sh`, `oracle-compare-decode`, `oracle-lib-goldens`, `oracle-lang-goldens` (regenerates the 14 gk_lang rule tables byte-identically), `oracle-lib-cli-view` (levelled cli_* fields; byte-identical to the retired Python script), `oracle-decode-golden` (regenerates the decode inputs and golden; byte-identical samples and JSON formatting, ffmpeg/ffprobe codec selection matching pydub 0.25), `oracle-compare-qdmc-qdm2` (AIFC QDMC/QDM2 fixtures + ffmpeg golden, generated by `scripts/gen_qdmc_qdm2_golden.py`; `--self-test` negative controls) and `oracle-m1-dist40` (M1 distributional gate: exact KS p-values matching scipy, librosa beat defaults via `gk-onset`) | none | none |

`tools/release-sync.sh:11` calls the Mishe plant tool through the Mishe venv; that is the plant,
not project code. `.github/workflows/rust.yml` uses only Rust.

## Plan of record: owner goals and schedule (owner, 2026-12-07 evening)

Deadline 2026-12-08 12:00Z: gk fully migrated and fully working. Two goals were added to the W1-W4 plan above:

1. **No Python at all** in the project, including `checks/*.py`, test probes and golden generators. Goldens stay
   as data; their generators become Rust or shell.
2. **YouTube search and download in Rust, inside the binary.** This supersedes "`yt-dlp` stays the downloader".
   Design rules: pure Rust, statically linked, no system library, no bundled C JavaScript engine (a pure-Rust one
   such as `boa` is fine). TLS is rustls with no OpenSSL; the owner approved `ring` for rustls on 12-08 09:00Z
   (order #667). `rusty_ytdl` 0.7.4 was rejected on 12-08: its reqwest dependency enabled default features and
   pulled in native-tls/OpenSSL.
   Current state (2026-12-18): search and download are native Rust in `crates/gk-youtube` (`native.rs`, `http.rs`);
   no external program and no yt-dlp module are compiled in (the TUI was removed 2026-12-16).
   - HTTPS: ureq 3 with `rustls-no-provider` + `rustls-webpki-roots` (ring provider). Per-phase limits (connect
     15 s, response 30 s, body 600 s), plus `read_idle_guarded` failing after 30 s without a body chunk so a
     silent stall does not wait the total cap. Unit tests `complete_body_is_returned` and
     `stalled_body_fails_after_idle_limit_not_total_cap` pass.
   - Search: `native::search(query, n)` fetches the results page over HTTPS and ranks with `rank_entries`; the CLI
     passes it to `resolve_source`. Live test `live_search_returns_ranked_hits_over_rustls` (ignored, network)
     failed intermittently on 12-08: 3 failures in about 25 runs, then 2 in 20 (runs 14, 17), none captured with
     its error text because the loop cut it with `head`; a further 25 runs passed. Cause open; a failing run must
     keep its full output.
   - Download: `native::download_audio(video_id)` reads `visitorData` from the watch page, POSTs innertube
     `/player` as the clients in `PLAYER_CLIENTS` (ANDROID 20.10.38, IOS 20.10.4, ANDROID_VR 1.65.10), tries
     plain-url audio streams highest-bitrate first (`audio_candidates`) and fetches the whole file. CLI
     `download_native` writes `<dest>/downloads/<title>.m4a|.webm` (the stream's own container, not Python's mp3;
     the decoder reads both). Any other `http(s)://` URL (not a YouTube host, or a YouTube host without a video id
     is refused) is fetched directly into `<dest>/downloads/`, named from the URL's last path segment when it
     carries an audio extension else from the body's magic bytes; the saved name's stem (YouTube title or URL
     segment) is capped at 150 UTF-8 bytes on a character boundary before the extension is added, so a long Unicode name no longer fails
     with `File name too long` (`long_unicode_download_names_stay_under_the_filesystem_name_limit`);
     an HTML page or unrecognised body is refused
     without saving anything; a response body above 512 MiB (declared `Content-Length` or streamed
     bytes, `MAX_BODY_BYTES` in `http.rs`) is refused with `response is too large` instead of being
     buffered into memory (landed 2026-12-23, commits 3bc22b4/35105cc/5064138; verified end to end by oracle
     against a localhost HTTP server at HEAD 5064138). Decoding also expands compressed audio to f32
     samples in memory (duration x rate x channels x 4 bytes), so `MAX_SOURCE_SAMPLES` in `gk-audio`
     caps a decoded source at 2^26 = 67,108,864 interleaved f32 samples (256 MiB): every decode path is
     checked incrementally before its sample vector grows past the cap (`decode_wav`, AIFF/W64,
     symphonia-based decoders, Ogg link joins, QCELP/QDMC/QDM2), and a source past it is refused with
     a `cannot read source ...` error naming the count, channels and limit (exit 2, nothing written).
     A header sample rate above `MAX_SAMPLE_RATE` (768,000 Hz, the highest standard PCM audio rate) is
     refused in `decode_wav`, `decode_aiff` and after every `read_source`/`read_audio_bytes` decode,
     naming the rate and the 768 kHz limit: the beat tracker's tempogram window is
     `8 s * rate / hop` frames, so a 13 MHz WAV hung and a near-u32::MAX rate would OOM. The FFT
     inner loop also precomputes its stage twiddles once instead of calling `sin_cos` per butterfly
     (same values, byte-identical output, ~2-3x faster tempo tracking; test
     `an_absurd_header_sample_rate_is_refused_instead_of_hanging_beat_tracking`, 2026-12-24).
     A local source file over `MAX_SOURCE_BYTES` (513 MiB: 512 MiB of 64-bit samples at the cap plus
     1 MiB headroom) is refused from `fs::metadata` in `read_source` before a whole-file decoder
     (`fs::read` in the WAV repair pass, MP3, Ogg, FLAC, M4A, AAC, WebM) can buffer it, naming the
     file size and limit (laid down 2026-12-24, `a_source_file_over_the_file_limit_is_refused_before_decoding`).
     WAV/W64 ADPCM and G.711 expansions compute the decoded sample count from the data present and
     refuse past the cap before allocating the expanded PCM or sample buffer (the W64 path carries
     that refusal out through `rebuild_w64`); the plain PCM/64-bit/float rebuild branches of
     `rebuild_wav` check the decoded count before copying the data chunk (test
     `oversize_plain_pcm_is_refused_by_rebuild_before_copying_the_data_chunk`, 2026-12-24). A source
     must be a regular file: `gk_audio::read_source` refuses a pipe/FIFO, device or socket before any
     open with `it is not a regular file (a pipe, device, socket or folder); gk reads audio from
     regular files` (test `a_pipe_source_is_refused_instead_of_hanging_when_it_is_reopened`,
     2026-12-24), instead of hanging on `read_wav`'s second open of a FIFO (2026-12-24). Script notes are
     bounded too: `gk_lang::parse` keeps at most `MAX_SCRIPT_NOTES` (100) notes and adds one `N more note(s)
     not shown` summary (a 1 MiB junk script made 32 MB of stderr and 172 MB RSS), and `gk_lang::cap_note`
     bounds each note's text at `MAX_NOTE_BYTES` (8192, keeping the start and the diagnosis with
     `… [N bytes omitted] …` between; a 1 MiB bad statement used to print a 2 MB stderr note, and
     evaluation refusals name the capped statement too); `gk_lang::cap_notes` caps the notes of one source as a whole (parse notes, evaluation notes and
     render notes together fold any layer summaries into one `N more note(s) not shown` line; capping
     each layer separately showed 202 lines and two summaries for one source), and the `placement_before` / seed-loop scans that were quadratic (a 1 MiB
     `mirror|` script timed out at 60 s) are linear. `parse` streams statements as slices of the input
     (`statements_lf`; `split_statements` and `gk_eval::script_is_empty` keep their signatures) and
     `Script` counts dropped statements instead of keeping a `Vec<usize>`, so a 16 MiB single-line junk
     script (`a|` repeated 8M times) finishes in ~41 MB peak RSS instead of aborting at ~380 MB
     (`streaming_statements_match_split_statements`, 2026-12-24). At most `MAX_SCRIPT_STATEMENTS`
     (100,000) valid statements are kept in total, counting the statements of each quoted `mix`
     script with the outer statements (an inner mix past the cap or pushing the total over it is
     refused, never truncated and run): a 16 MiB script of valid `mirror|` statements (2.4 million)
     used to reach 868 MB and time out at 60 s; the 100,001st valid statement stops parsing and the
     whole script is refused with exit 2 (`the script has more than 100000 statements; split it or
     use fewer statements; nothing written`) before the source is resolved or any output written
     (`script_with_more_than_max_statements_is_flagged_and_refused` in gk-lang;
     `a_script_over_the_statement_cap_is_refused_before_source_or_output` in
     `crates/gk-cli/tests/script_size_cap.rs`; measured 2026-12-24: 16 MiB `mirror|` script exits 2
     in 0.12 s at 67 MB peak RSS in a debug build, no output). A cut WAV/AIFF/W64 whose header claims more than the file is checked against the data present;
     M4A edit-list trims drop the `media_time` prefix during accumulation and WebM/Ogg Opus pre-skip
     and granule/DiscardPadding trimming count only returned samples. Measured context (2026-12-24):
     a 1.2 MB 5-minute 32 kbps mono 44.1 kHz MP3 decoded to 136 MB peak RSS, and the cap leaves a
     25-minute mono 44.1 kHz source inside while placing stereo 44.1 kHz at 12.68 minutes (the bot's
     largest gk input, 10-minute stereo 44.1 kHz = 52,920,000 samples, keeps 1.27x headroom). This is
     a deliberate divergence from the Python reference (which reads unbounded); `docs/release-notes-draft.md`
     records it. Verified 12-08 (curl, dev): itag 139 fetched as the full 117526-byte file; live tests
     `live_audio_download_fetches_a_whole_stream` (13.5 s) and `gk <jNQXAC9IVRw> ... amc m rw` pass.
   Known limit (owner ruling 2026-12-08 #705): some videos are refused by YouTube with 403 on every candidate url;
   a proof-of-origin token (BotGuard PO token) is needed and is out of pure-Rust scope for this release. The block
   is per video, not host-wide: on 12-08, jNQXAC9IVRw and dQw4w9WgXcQ downloaded while 9bZkp7q19f0 and aqz-KE-bpKQ
   answered 403 for every client tried (ANDROID, IOS, ANDROID_VR, WEB_EMBEDDED_PLAYER; MWEB, ANDROID_MUSIC,
   WEB_CREATOR and TVHTML5 answered UNPLAYABLE or LOGIN_REQUIRED). The `n` throttle parameter was absent, and the
   urls carried no `pot=`, so throttle decoding is ruled out. 12-09 05:40Z live re-test (master 4025644, release
   gk): jNQXAC9IVRw wrote `Me at the zoo_rw.wav` (584740 frames, 44100 Hz) and dQw4w9WgXcQ wrote the webm
   (3433755 bytes). 12-17 22:15Z live re-test (912b1ad): `gk -e 'grid 1 | pick 1'
   'https://www.youtube.com/watch?v=jNQXAC9IVRw' out.wav` exited 0 in 23 s (75 grains, 843412 frames at
   44.1 kHz, out.wav 3373692 bytes, out.mp3 767999 bytes). 12-18 07:38Z
   live re-test (71ec8e7): aqz-KE-bpKQ exits 2 in 37 s and 9bZkp7q19f0 exits 2 in 20 s, still 403 on every
   candidate url (logs `/mnt/mishe-scratch/grainneukeln/yt403-20261218/log_{aqz,9b}.txt`). 12-20 13:12Z live
   re-test (cc099e7, debug gk): both `9bZkp7q19f0` and `aqz-KE-bpKQ` again exit 2, `403 Forbidden` on every
   candidate url. 12-19 01:36Z live
   re-test (5a22f2b, release gk): the same watch-url command exited 0 in 13 s and produced the same 75 grains,
   843412 frames, out.wav 3373692 bytes, out.mp3 767999 bytes. 12-20 13:11Z live re-test (cc099e7, debug gk):
   `gk -e 'grid 1' 'https://www.youtube.com/watch?v=jNQXAC9IVRw' out.wav` exited 0 in 24 s, 75 grains,
   843412 frames at 44.1 kHz, out.wav 3373692 bytes (sha256 92262f15…), out.mp3 767999 bytes (sha256 f13ad01e…).
   12-21 14:41Z live re-test (release gk mtime 02:26Z from 6433e0b): same command exited 0 in 14 s with the same
   bytes (both sha256 equal); `9bZkp7q19f0` still exits 2 in 21 s (403, ANDROID stream refused).
   12-22 00:49Z live re-test (release gk from 07274fb): same command exited 0 in 13.5 s with the same bytes
   (sha256 92262f15… wav, f13ad01e… mp3). 12-22 10:38Z live re-test (release gk from 3fcf7cc): same
   command exited 0 in 13.2 s with the same bytes (both sha256 equal).
   12-23 18:29Z live re-test (debug gk from 153a11b): `jNQXAC9IVRw` now exits 2 in 4.9 s with
   `ANDROID: YouTube says LOGIN_REQUIRED: Sign in to confirm you're not a bot; IOS: …; ANDROID_VR: …`
   on all three clients. A direct innertube probe from the same host (2026-12-23, `/var/tmp/gkwavprobe/yt`)
   got the same `LOGIN_REQUIRED` for that video from ANDROID (20.10.38 and 21.05.33), IOS (20.10.4 and
   21.26.4), ANDROID_VR, VISIONOS, IOS_PRODUCER, WEB, MWEB (four further tries), TVHTML5,
   ANDROID_TESTSUITE, ANDROID_MUSIC and ANDROID_CREATOR; the watch page's own `ytInitialPlayerResponse`
   also says LOGIN_REQUIRED; WEB_EMBEDDED_PLAYER says unavailable and TVHTML5_SIMPLY_EMBEDDED_PLAYER
   returns 403. On the 18:22 probe MWEB answered OK once with 12 audio formats, none carrying a plain
   `url` (signature cipher), then returned `LOGIN_REQUIRED` on every repeat. yt-dlp 2026.12.12 fails on
   `jNQXAC9IVRw` with the same bot check. So this video itself is refused today (no `streamingData` at
   all; not a cipher problem). Not literally host-wide, but refusals are widespread: the `dQw4w9WgXcQ`
   probe on 12-23 18:38Z got status OK with plain-url audio from the three `PLAYER_CLIENTS` (ANDROID 6,
   IOS 5, ANDROID_VR 4 audio formats; range GET 206), VISIONOS and IOS_PRODUCER also answered OK there,
   and release gk downloaded its 3433755-byte webm (throttled to ~108 s for 3.4 MB) and rendered it
   locally (`-e 'grid 1'`: 408 grains, 10242432 frames at 48 kHz, 12 s). But a 12-23 18:58Z sample of 14
   public videos with ANDROID_VR 1.65.10 and IOS 20.10.4, each with its own watch-page `visitorData`
   (`/var/tmp/gkwavprobe/yt/spread.py`, `spread2.py`), refused 13 of 14: only `dQw4w9WgXcQ` played;
   `jNQXAC9IVRw`, `aqz-KE-bpKQ`, `9bZkp7q19f0`, `kJQP7kiw5Fk`, `RgKAFK5djSk`, `JGwWNGJdvx8`,
   `OPf0YbXqDm0`, `fRh_vgS2dFE`, `09R8_2nJtjg`, `hT_nvWreIhg`, `CevxZvSJLk8` and `pRpeEdMmmQ0` returned
   `LOGIN_REQUIRED: Sign in to confirm you're not a bot` on both clients (`XqZsoesa55w` was UNPLAYABLE on
   ANDROID_VR and LOGIN_REQUIRED on IOS). A 12-23 20:10Z repeat of the same 10-video sample
   (`spread2.py`: ANDROID_VR + IOS) refused 9 of 10 identically; only `dQw4w9WgXcQ` returned
   plain-url audio (ANDROID_VR 4, IOS 5). A 12-24 02:25Z live re-test (release gk 1739b22):
   `jNQXAC9IVRw` and `aqz-KE-bpKQ` still exit 2 in 4 s each with LOGIN_REQUIRED on ANDROID, IOS and
   ANDROID_VR. A 12-24 02:57Z re-test (release gk 9bdc114, `-e 'grid 1'`): `jNQXAC9IVRw` exits 2 in
   4.5 s with the same LOGIN_REQUIRED on ANDROID, IOS and ANDROID_VR. A 12-24 13:54Z re-test
   (release gk 57a1b17, `-e 'grid 1'`): `jNQXAC9IVRw` exits 2 in 3.8 s with the same LOGIN_REQUIRED
   on ANDROID, IOS and ANDROID_VR. A 12-25 11:07Z live re-test (release gk from master ab4ac05,
   `-e 'grid 1'`, logs `/mnt/mishe-scratch/grainneukeln/yt-retest-20261225/`): `jNQXAC9IVRw` still
   exits 2 in 5 s with the same LOGIN_REQUIRED on ANDROID, IOS and ANDROID_VR; `dQw4w9WgXcQ` still
   downloaded its webm and rendered (exit 0 in 122 s: 408 grains, 10242432 frames at 48 kHz, out.wav
   40969772 bytes, out.mp3 8537280 bytes). A 12-31 15:22Z live re-test (release gk mtime 11:37Z from
   code HEAD be9d51d, `-e 'grid 1'`): `jNQXAC9IVRw` again downloads and renders (exit 0 in 12.6 s,
   downloads/Me at the zoo.m4a 309288 bytes, out.wav 3373692 bytes, out.mp3 767999 bytes, 75 grains,
   843412 frames at 44.1 kHz — the same bytes as the 12-19/12-21 working runs); `--pick 1 -e 'grid 1'
   'me at the zoo'` downloads and renders (exit 0, downloads/me at - the zoo.webm 533588 bytes, 73
   grains, 1531248 frames at 48 kHz); `9bZkp7q19f0` still exits 2 with `download of 9bZkp7q19f0
   failed: ANDROID: GET https://…/videoplayback…`. The same video flips between refused and working with
   no code change, so the refusal varies on YouTube's side and is not a gk regression. The only other
   pure-Rust path is a BotGuard PO token, which the 12-08 owner ruling keeps out of scope, so no code
   change is scheduled until the owner revisits it; re-test after host egress changes and regularly
   (next: 2027-01).
   The earlier 12-17/12-19 commands wrote `pick 1`, which is not a valid pick form and is dropped with a note;
   `grid 1` alone gives the same bytes. A bare 11-character id is search text (as in the
   reference): `jNQXAC9IVRw` searched and downloaded hit #1, an unrelated 19 s video, so always pass the full URL.
   Open: the live download result is a sample, not a clean-machine proof (the live tests are manual, not CI);
   release and tag `v*` are cut by the operator, not the porter.

| By (UTC) | Work | One row per commit |
|---|---|---|
| 12-08 00:00 | the 7 TUI rows (B), C pattern grammar, E Run grind, A and J rows | yes |
| 12-08 03:00 | the 11 grind presets (H) | yes |
| 12-08 06:00 | native YouTube (F) | yes |
| 12-08 09:00 | `python-final` tag, then deletion of the Python tree (W4 end state, steps 0-2) | one deletion group per commit |
| 12-08 09:00-12:00 | README, docs, release candidate rc3 (smoke only, no tag) | yes |

Every row is `verified` by the oracle, or `owner decision pending`, before the tag.
6. `cargo fmt`, `clippy -D warnings`, no dead code, TODO, "not ported yet" strings or stray debug prints; crate docs,
   a good `--help`, LICENSE intact, CI badge green, release assets attached to a tag.

Capture (owner decision 2026-12-06: shell-out is fine): a pure-Rust audio-input path does not exist on every platform
without linking the system audio library (ALSA on Linux). Decided: capture is an
optional feature that shells out to the platform recorder (`arecord`, `ffmpeg`, `sox`), like `yt-dlp`, so the
shipped binary stays dependency-free.
Process work that is not the recorder itself goes native (owner decision 2026-12-07): the holders list reads
`/proc/<pid>/fd` instead of running `fuser`, and the SIGINT that stops a recorder is `libc::kill` (Unix; the
libc crate is bindings only), and the LAN addresses come from `/proc/net/fib_trie` instead of `ip addr`.
`yt-dlp` and, on Linux, the platform recorder and player stay external tools.
Owner order #705 (12-08): macOS (CoreAudio) and Windows (WASAPI) record natively through cpal, target-gated so Linux
never builds it (`crates/gk-capture/src/native.rs`, commit d1e9dc6). The native rung is wired: `plan_take` picks it on
macOS/Windows when no source is named and the backend is not pinned, `--record-backend native` selects it, and
`record_take` records in-process without an external recorder. `--list-inputs` lists the native rung first
on macOS/Windows, above the PATH ladder, matching `plan_take` (ordering tested on every OS through
`backend_report_lines`). Playback native through cpal is not started.

Cut list, applied in order if a checkpoint is at risk: (1) Uxn ROM control rows, (2) per-platform capture,
(3) the grind shell scripts as presets (keep the series grammar), (4) TUI polish beyond the Python screens.
Never cut: the hallucination character and the five shipping binaries. (The CLI `amc` grammar and the TUI's
screens were later removed by the owner on 2026-12-16; they are gone, not cut for budget.)

## L2: the renderers today (porter, 2026-12-10) — historical, superseded 2026-12-16

**Historical.** The amc modes named in this section (`m q`, `m poly`, `m rw`, `m lib`), their plan types,
renderers and pins (`tests/l2_pin_check.py`, `checks/l2-pin.py`, `tests/gong_render_pin_check.py`) were removed
with the amc command line on 2026-12-16. Current state is in `docs/language.md` "The model": scripts evaluate to
`gk_lang::Edit` played by `gk_eval::render`; `gk lib` builds `gk_grains::Edit` rows played by
`gk_mix::lib_plan::render_lib`; no other per-mode renderer exists. Sentences below that say `m q`/`m poly`
"are not yet" or that old renderers "stay in place" are the 2026-12-10 history, not current state.

Four renderers play edit lists, and each mode has its own plan type. Nothing here changes behaviour; this is the map
the L2 unification starts from. Checked by reading `crates/gk-cli/src/main.rs` and `crates/gk-mix/src/`.

| Renderer | Plan type (input) | Used by | Output for the log |
|---|---|---|---|
| `gk_mix::q_plan::render_q_edits_i16_src2` | `&[Edit]` from `q_grain_edit` over the `QGrain` list | `m q` / `pat` (`render_q_pattern`, main.rs) | `gk_grains::Edit` built from the same `QGrain` list |
| `gk_mix::poly_plan::render_poly_edits_i16` | `&[Edit]` from `poly_edits(plan_poly output)` | `m poly` (main.rs) | `gk_grains::Edit` from the poly plan |
| `gk_mix::lib_plan::render_lib` | `lib_edits` (library cluster sequence) | `m lib` (`render_lib`, main.rs:463) | `lib_edits` directly |
| `gk_mix::play_shaped`, `play_snap`, `play_unity`, `play_stretch` over `&plan.grains` (`&[gk_grains::Grain]`) | rw `plan` | `m rw` (main.rs render_m1_traced) | `gk_grains::edit_list` |
| `gk_cli::lang::render` (lang.rs, fn render) | `gk_lang::Edit` (place_ms, source_ms as Option, reversed, len_ms, env_pct, speed_milli) | `gk run` / `gk -e` script path | none |

Observations: the pattern path already has one canonical plan, `QGrain`, and projects it to the three log columns
(`gk_grains::Edit`: place_ms, source_ms, reversed). The script renderer uses a different Edit type.

Decision revised 2026-12-10 (porter, checked by reading the structs): `QGrain` cannot be the canonical plan as it
stands. It has no `speed_milli` (set by `ss`) and no `env_pct` (the taper set by `slice`), and the script path needs
both to produce the same bytes. Also `gk-lang` depends on `gk-mix` (gk-lang/Cargo.toml), so `gk_lang::Edit` cannot
become a projection of a `gk-mix` type without the dependency running the other way. Revised L2 step 1: define the
canonical edit-list type in the lowest shared crate (`gk-grains`, which both `gk-mix` and `gk-lang` can reach), with
the union of the fields the renderers read (place, source as Option, reversed, len, env, speed, and the `QGrain`
fields the mixer needs: cut, fill, shaped, slot). Then `gk_lang::Edit` becomes a re-export or a thin projection of it,
and `QGrain` maps onto it with the fields it lacks set to their defaults. No byte changes; each step must keep
`pattern_render_golden` (10 PCM hashes) and the other goldens byte-identical.

### L2 step 2 (porter, 2026-12-10): one renderer plays the canonical list for m q, m poly, m lib

Step 1 (cce149e, a49cf8b, 2c89d3b) gave `gk_grains::Edit` the fields `len_ms`, `env_pct` and `speed_milli`. Step 2
makes the three modes that already carry them play that list through one renderer:

- The renderer takes a `&[gk_grains::Edit]` and the render arguments (taper, speed, channel layout) and produces the
  PCM. The `m q`, `m poly` and `m lib` plans are converted into the list before rendering.
- The old per-mode renderers (`render_q_channels_i16_src2`, `render_poly_channels_i16`, `render_lib`) stay in place
  until the hash check passes. They are deleted in the step that follows, not in this one.
- Check before the old renderer is removed: `cargo test -j2 -p gk-cli --test pattern_render_golden` must report
  1 passed, and every PCM hash and log column must be byte-identical. The gong render pin
  (`tests/gong_render_pin_check.py`, oracle) runs when primaries exist.
- Stop rule: if a hash changes, revert the edit, not the golden. Do not loosen a tolerance.
- Not in this step: `m rw` (it has no edit list yet) and the script path (`gk_cli::lang::render`).

Status (porter, 2026-12-10 18:30Z), found while reading the renderers:

- `m lib` is already list-driven: `lib_plan::render_lib` takes `&[Edit]`. Its step needs only the hash check.
- `m q` and `m poly` are not yet. The `Edit` list lacks what their renderers read: `q` needs the fill flag (fill gain),
  the slot (accent per slot), the shaped flag (taper), `cut_ms` (snap stretch) and the src2 band choice; `poly` needs
  the stream index (which stream buffer), the shaped flag and the per-stream band. Renderer arguments cannot supply
  these per grain.
- Decision (porter): step 2a is `lib` alone (hash check). Step 2b extends `gk_grains::Edit` with the per-grain fields
  above, filled by the `q` and `poly` plans, and then routes `q` and `poly` through the same renderer. The constructors
  to update are in `gk-cli` (`main.rs`, the three `Edit {` sites), `gk-lang` (`lib.rs`) and the `gk-cli` lang tests.
  Oracle review is asked only if the list gains a field that changes what a script can express.

Progress (porter, 2026-12-10 19:22Z):

- Done, f559656: `gk_grains::Edit` gained `fill`, `slot`, `shaped`, `cut_ms` (defaults keep the other modes' bytes).
  `m q` plays its edit list through `render_q_edits_i16_src2`. `pattern_render_golden` 1 passed; the gk-mix,
  gk-grains and gk-cli tests pass. The old QGrain renderer remains and converts through `q_grain_edit`.
- Done, step 2b for `m poly` (porter, 2026-12-10 19:30Z): `gk_grains::Edit` gained `stream` and `band` (defaults 0 and
  None; `Edit` drops `Eq` because of the f64 band). `poly_edits` converts the poly plan to the list, and
  `render_poly_edits_i16` plays it; `render_poly_channels_i16` is now a thin wrapper over it. Checks: the
  `pattern_render_golden` test passes, and the gk-mix, gk-grains and gk-cli test runs (40 result lines, all ok, including
  `poly_ss_stereo_golden` and `grain_log`) pass.
- Open: the old `m poly` plan-based renderer stays as the wrapper's body until the hash check on the existing recipes is
  signed off by the oracle; then the per-mode renderers can be deleted in one commit.
  Deleted 2026-12-11 (porter): the plan-based wrappers `render_q_mono_i16`, `render_q_mono_i16_speed`,
  `render_q_channels_i16_speed`, `render_q_channels_i16_src2`, `render_poly_mono_i16` and
  `render_poly_channels_i16` are gone from production code (`#[cfg(test)]` shims remain for the unit tests).
  `l2_pin_check.py` on the rebuilt release binary is byte-identical to the pre-deletion baseline (12/12 SAME).
  Deleted 2026-12-11 (porter): the `m rw` plan wrappers `render_rw_shaped` (gone) and `render_rw_snap`/`render_rw_nobpf` (`#[cfg(test)]` shims) are replaced in production by `play_*` over the plan's grains (`rw_edits` later removed, see step 3); `l2_pin_check.py` 12/12 SAME before and after.
  Done 2026-12-11 (porter): the multi-channel `rw` path (`c` band list) no longer has a plan-based renderer:
  `gk_mix::channels::layer_slots` turns the start rows into the slot list and `play_layers` plays it
  (`render_rw_channels` removed; `src2_head_matches_oracle_golden` and the gk-cli and gk-mix suites pass).

### L2 step 3 (porter, 2026-12-11): the `m rw` edit list is `gk_grains::Grain`

Done in this wake, one commit. `m rw` had its own player input, `gk_mix::SnapEdit`, built by `rw_edits(plan)` as a
field-for-field copy of `Grain`. The four players (`play_shaped`, `play_snap`, `play_unity`, `play_stretch`) read
exactly `start_ms`, `cut_exact_ms`, `length_ms` and `reversed`, all of which `Grain` already has. So they now take
`&[Grain]` (`&plan.grains`) directly; `SnapEdit`, `from_grain` and `rw_edits` are deleted. No byte changes.

- The log is unchanged: `gk_grains::edit_list(&plan)` still builds the trace from the same plan.
- `gk_grains::Edit` has no `cut_exact_ms` (the float cut end pydub floors, e.g. 56.43 ms for `l /7`). It is not
  dropped: the players still read it from `Grain`. Add it to the shared edit type only if a second renderer needs it.
- Checks: `cargo test -j2 -p gk-mix` 78 unit + integration ok; `cargo test -j2 -p gk-cli` all result lines ok;
  `python3 -I tests/l2_pin_check.py --gk target/release/gk` 12/12 SAME (3 intentional lib rows after 88547fe).

### Script-path pin (oracle, 2026-12-12): `tests/lang_pin_check.sh`

The amc pin (`tests/l2_pin_check.py`) covered the amc path only (both removed with the amc command line on
2026-12-16). The L2 refactor must also keep the script path (`gk -e 'SCRIPT' SOURCE OUT.wav`) byte-identical, so `tests/lang_pin_check.sh` records the
sha256 of 11 fixed scripts (seed 7, `tests/reference/hallucination/real_rhythm_100bpm.wav`) in
`tests/reference/lang_pin_golden.json`, recorded at bee8b62, and exits 2 on any change. Tolerances: none;
do not edit the golden to pass. `sh tests/lang_pin_check.sh --gk target/release/gk` is 11/11
SAME at bee8b62, and a deliberately wrong hash goes RED (negative control run 2026-12-12). Ported
from Python to `/bin/sh` on 2026-12-21 (same 11 recipes, `--gk`/`--record`, exit 0/2/1; side-by-side
output byte-identical, `--record` reproduces the golden byte for byte).
Re-check 2026-12-12 03:48Z (HEAD a8cd2d1, release gk rebuilt from it): 11/11 SAME, so the two lang
commits since the recording (a8cd2d1's caps, no pattern in the pin near either bound) kept every byte.
A RED at HEAD came from the REPO-LOCAL `target/release/gk` (06:35Z, one day old), not from the
source: the default `--gk` path points there, so rebuild it before believing a RED. Bisected in a
scratch worktree at 0ec3e19 and at a8cd2d1 (with and without the uncommitted q_plan edit): all GREEN.
Not covered: `c` bands and `m lib sim|con lk` have no script analogue (amc-only; removed 2026-12-16).

Re-pin 2026-12-13 (oracle): at HEAD the pin went RED on `rw_snap_sw_analogue` only. Bisected by
building the debug gk at each candidate commit: GREEN through f393bfa's parent (6005ad6) and at
3656ed3, e8dedc3, 9076da8, f43199f, 7b5986d; DIFF from f393bfa (gk-stretch: subtract the two float32
angles before phi_advance). That is the same commit and the same recipe family that moved the amc
pin's `rw_snap_sw`; it was re-pinned there (8a39dcd) only after measuring against the Python reference
(max 2 LSB, 0 samples over 4, same frames and RMS ratio; before 249 LSB). The lang pin golden was
never updated for it, so only that one hash was re-recorded from the HEAD binary; the other ten still
equal the bee8b62 recording (`sh tests/lang_pin_check.sh --gk ...` 11/11 GREEN after).

Historical (amc pin, since removed): the same trap on the amc pin, 2026-12-12 18:25Z (porter): `checks/l2-pin.py` reported RED for
`rw_l_w_s_ss`, `rw_l_w_ss_long` and `rw_snap_sw` against a release gk built at 17:54Z, after e8dedc3
(16:55Z, the floor revert). A `cargo build -j2 --release -p gk-cli` (11 s, incremental) from e5a5698
gave 12/12 SAME again, so the 17:54Z binary was not built from a source tree at HEAD (all stale
worktrees are older: 3b849a3, f43199f, b8bc067, 3656ed3, 0eebdb4, 67af1f9). Nothing was wrong in
the source and no golden was re-pinned. The binary carries no commit stamp, so the only guard is
the mtime check in `checks/l2-pin.py`: rebuild the release before reading a RED.

Re-pin 2026-12-17 (oracle): HEAD's gk-lang commits through 6671272 moved the pin RED on `mirror`
only (10/11 SAME). 6671272 drops a mirror reflection that lands at or past the source end; on the
8 s fixture the partial last cycle's hit at 7852 ms reflected to 8381 ms, so `mirror` now gives
39 grains / 184800 frames / sha256 436dabbadd702912 instead of 40 / 198119 / 36137eb26e2efaa9.
The pre-change binary's dump matches HEAD's on all 39 kept lines (drops only `8381 7852 0`), which
matches docs/language.md's placement rule. Only `mirror` is re-pinned (TOLERANCES.md "lang pin
re-pin after 6671272 mirror past-end drop"); the other ten recipes are unchanged and the pin is
11/11 GREEN. The pin checker is manual (not in `gate.sh fast`), so behaviour-changing seams must
still be checked against it; report pin drift to oracle.

### gk-eval (porter, 2026-12-15): the script seam is a pure crate

`crates/gk-eval` holds what `gk -e`/`gk run`/`gk repl` and any wasm build share: `analyse` (the M1 beat
list, `gk_grid::grid_ms`, `gk_grains::beat_interval`), `evaluate` (parse + `evaluate_with_band`, onsets
detected only when a statement asks), `run_script` (the empty/no-grain refusals with their notes, then
`render`), `render`, `planned_frames` (the 2^26-frame / 25-minute-at-44.1kHz render memory limit), `fit_grain_to_slot`, `apply_taper` and
`grain_log` (the `place_ms source_ms reversed` columns). It does no file I/O and depends only on
gk-audio (without `mp3-encode`), gk-filter, gk-grains, gk-grid, gk-lang, gk-onset and gk-stretch
(gk-mix and gk-feedback were dependencies when the crate landed; both were removed on 2026-12-16),
so it checks for `wasm32-unknown-unknown` (`cargo check --target
wasm32-unknown-unknown -p gk-eval`, 2026-12-15). `crates/gk-cli/src/lang.rs` keeps the file and
terminal side: reading the script and source, levelling and writing the WAV/MP3, the grain log file,
the REPL and its preview player. No behaviour change: `tests/lang_pin_check.py` 11/11 SAME after the
move (release gk from this commit).

### gk-web (porter, 2026-12-15): the browser instrument is the same bytes

`crates/gk-web` is the wasm32 side of `web/`: `Session::load(name, bytes)` decodes with
`gk_audio::read_audio_bytes` (the in-memory twin of `read_source`: same extension rule, WAV repair,
M4A edit-list trim, WebM padding) and analyses once with `gk_eval::analyse`; `Session::eval(script)`
runs `gk_eval::run_script` and returns JSON `{ok, wav (base64), grains, notes, edits}` or
`{ok: false, code, error, notes}`. `WebGk` is the wasm-bindgen surface. The WAV is the CLI's exact
path (clamp and 16-bit quantise, `normalize_loudness`, `encode_wav_i16`), and the equality is
measured, not assumed: `seed 7 | grid 1 | pat tresillo` on `/mnt/mishe-scratch/wp/webs/src2s.wav`
gives sha256 `3df1e616…` from the wasm and from the release gk (oracle's pin), and a 3-minute
stereo 44.1 kHz source gives `678f5b55…` from both.

Measured 2026-12-15 in node 20 (wasm-bindgen 0.2.130 glue, release wasm 2.0 MB after wasm-bindgen):
2 s source load+render 6 ms; 30 s stereo load 2.6 s, render 0.3 s, peak RSS 140 MB; 3 min stereo
load 14.5 s, render 1.3 s, peak RSS 532 MB. The CLI on the same 3-minute source: 9.2 s, 171 MB.
Wasm is slower because wasm32-unknown-unknown has no threads and the module is single-threaded;
memory is the browser budget risk, so the page warns on long sources.

Update 2026-12-16 (7c7b9a8): the page decodes non-WAV audio (MP3/OGG/FLAC/M4A/AAC/opus) and a video file's audio
track in-page (`decodeAudioData` -> WAV16, then the same wasm WAV path); a video source also gets a picture
preview synced to the edit list and a grain timeline (playback only, no muxed export). "An example" generates
a fresh script each click (`web/examples.js`) and `web/explain.js` explains each script segment. Chromium-
verified: real mp3/ogg/flac/m4a load, generated example renders, video regression clean, zero console errors.

Update 2026-12-16 (snippet auto-preview, owner feedback via #2594): auto-preview no longer renders the
whole track per keystroke pause. `gk_eval::run_script_window` / `render_window` evaluate the script over
the whole source exactly as `run_script` (same grid, seed and draws), then render only edits placed before
the window into a window-length buffer, clipping a crossing grain; later grains are skipped before any
sample copy or `change_tempo`. Snippet samples equal the full render's prefix before loudness levelling
(tests in `gk-eval`, incl. reversed/tapered grains); `run_script_window(.., None)` and a window past the
last grain are byte-identical to `run_script`. `gk-web` `eval_preview` uses about 16 beats clamped to
8-20 s (12 s fallback with no beat), returns `preview`/`preview_ms` and window-filtered edits. The page
labels previews "Preview · first Ns", plays them, but disables WAV/grain downloads and saves no take;
Run (Ctrl+Enter) still renders the full take byte-identical to the CLI (pin test unchanged).
Browser proof (180 s wav, beat 511 ms): preview 12 ms / 8 s / 24 grains, downloads off, takes 0; full Run
141 ms / 180 s, downloads on, takes 1; 0 page errors.

Media grabbing in the web page (owner #2596, updated 2026-12-16): the page now has a link input.
Decision: (b) direct `http(s)` media URLs that permit CORS (e.g. archive.org) are fetched in-page;
(a) YouTube and non-CORS hosts go through an optional self-hosted grabber endpoint configured with
`?grabber=https://host/grab` (saved in `localStorage`): the page POSTs JSON `{"url"}` and receives
media bytes (`Content-Type` decides video/audio; `X-Gk-Filename` optional; CORS headers required).
The repo carries only the client protocol — a grabber using yt-dlp/ffmpeg stays outside the CC0
repo. (c) if neither path can fetch a link, the page shows a plain note naming the link and reason
and points at gk CLI / file drop; no silent fallback. Chromium proof (real page served locally,
2026-12-16): archive.org mp3 loaded directly as `mpthreetest.mp3` (12.4 s, beat 576 ms), 33 grains
rendered, downloads enabled; YouTube `jNQXAC9IVRw` via a local test grabber loaded as video
(19.1 s, beat 256 ms), 112 grains, 112 timeline bars, preview `currentTime` advanced 0.33 -> 1.83 s
with a live grain highlighted; a refused YouTube grab and a no-grabber YouTube/HTML link each showed
a plain note; dropped mp4 file still loaded with picture preview and timeline. Remaining deployment
step: the public GitHub Pages build has no grabber URL configured by default, so a public YouTube
paste needs the owner/operator to host a grabber and open/deploy the page with `?grabber=...`.

Update 2026-12-16 (owner feedback via operator, web mix-as-source): after a full Run, the page's
"Use mix as source" button sends the rendered WAV bytes through the worker's `load` again, so
`gk_eval::analyse` performs fresh beat detection on the mix as a new audio-only source named
`mix-<takeId>.wav`. Previews stay source-ineligible (they are not full takes and have no download).
The original source's analysis is never reused; the source line shows the mix's own duration and
beat ms. Chromium check: a 12 s click source (beat 499 ms) rendered with `seed 7 | grid 1 | stretch 0.5`
became `mix-aa3a9593.wav` at 24.5 s and beat 998 ms; a full Run over the mix rendered, and a preview
disabled the control. A 4 s video source became `mix-2300491e.wav` and turned the picture preview off.
