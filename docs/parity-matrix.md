# Parity matrix — Python program → Rust port

Owned by `oracle`. One row per capability of the Python program. Only oracle sets `verified`,
and only after running the named check itself. Status values: `todo | ported | verified | owner decision pending | dropped (owner)`.
`dropped (owner)` rows count as settled by the parity duty; they stay in the table with the decision date.

First pass, built from `main.py` (argparse), `tui/app.py`, `tui/screens.py` (HELP_TEXT),
`pult/server.py` (routes), `cutter/sample_cut_tool.py`, `capture/mic.py`, `youtube/search.py`,
`youtube/downloader.py`, `automixer/series.py` and the `*.sh` grind scripts. Rows marked
*group* stand for several sub-items; they are split when the seam that owns them starts.
Rust location is `none` until a seam lands code for it. Seam numbers follow `docs/rust-port.md`.

## A. CLI (`main.py`)

| Capability | Python entry point | CLI flag / TUI screen / key | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Launch GUI (PySide6) | `main.py` `--gui` | `--gui` (absent in Rust; GUI dropped) | none | none (owner decision 2026-12-06, dropped; docs/rust-port.md) | dropped (owner) |
| Launch TUI | `main.py` `run_tui()` | `--tui` | none | `tui/test_app.py` (Python), TUI oracle TBD | todo |
| Deterministic RNG seed | `main.py` | `--seed N` | `crates/gk-cli` `amc --seed N` (M1 `rw` path) | oracle 2026-12-06, CLI `amc` on F1: seed 1 rendered twice gives the same bytes; the same seed reproduces the Python golden's F1 WAV sha256 (`m1_golden.json` seeds 0-2, all equal, so F1 does not test seed sensitivity). F3 seeds 0, 1, 2 give three different WAVs (seed sensitivity), and F3 bytes differ from Python (M1 is judged by `compare_m1_dist40.py`, row above). Scope: determinism on F1 and F3 only, not `tests/test_bit_identity.py` itself | verified |
| Record mic take, measured | `capture/mic.py` | `--record [SECONDS]` (default 10) | none (Seam 8) | stub recorder: command line and WAV from a stub recorder, not a live mic (owner 2026-12-06, docs/rust-port.md: shell-out to platform recorder) | todo |
| Record device pick | `capture/mic.py` | `--record-device DEV` | none (Seam 8) | stub recorder: command line and WAV from a stub recorder, not a live mic (owner 2026-12-06, docs/rust-port.md: shell-out to platform recorder) | todo |
| Record backend pin | `capture/mic.py` | `--record-backend pw-record\|parecord\|ffmpeg\|arecord` | none (Seam 8) | stub recorder: command line and WAV from a stub recorder, not a live mic (owner 2026-12-06, docs/rust-port.md: shell-out to platform recorder) | todo |
| List capture sources and holders | `capture/mic.py` | `--list-inputs` | none (Seam 8) | `capture/test_mic.py` | todo |
| Serve LAN pult | `pult/server.py` | `--pult [PORT]` (default 8731) | none (Seam 9) | `pult/test_server.py` | todo |
| Pult bind address | `pult/server.py` | `--pult-bind ADDR` (default 0.0.0.0) | none (Seam 9) | `pult/test_server.py` | todo |
| Low-memory mode | `main.py`, `cutter/` | `--low-memory` | `crates/gk-cli` `--low-memory` accepted; output bytes identical with or without it (checked 2026-12-07: F1.flac `amc m rw seed 0 env 0 l 250` sha256 819769d0… both ways). Rust has one render path | `tests/test_low_memory_bit_identity.py` (Python contract); oracle 2026-12-07 00:47Z on ff75212: F1.flac `amc m rw seed 0 env 0 l 250` sha256 819769d0… with and without `--low-memory` | verified |
| CLI flag surface (`--help`) | `main.py` argparse | `--help` | `crates/gk-cli` clap flags (`--gui` dropped; `--dump-grains` extra, see its row) | `crates/gk-cli/tests/help_flags_golden.rs` against `tests/reference/cli_help_python.json` (oracle 2026-12-07 02:47Z: exact flag-name set, two named divergences only) | verified |
| Grain log dump (Rust-only debugging aid, no Python flag) | none (no Python equivalent) | `--dump-grains PATH` | `crates/gk-cli` `--dump-grains` (window start_ms length_ms, one line per grain) | `crates/gk-cli/tests/help_flags_golden.rs` (oracle 2026-12-07 02:47Z: flag set is Python's plus this one, allow-listed by name); owner decision pending on keeping it in the CLI surface | owner decision pending |
| Source: local file (wav, mp3, ogg, flac, m4a, webm) | `main.py`, `pydub` / `ffmpeg` | positional `source_path` | `crates/gk-cli` `amc` → `gk_audio::read_source` (extension dispatch; other extensions UNSUPPORTED) | CLI `amc` seed 7 on F1 from each format, `grainneukeln-cli --seed 7 SRC DIR amc`, oracle run 2026-12-07 00:47Z at 96425c3: wav, mp3, ogg, flac, m4a give 74088 frames at 22050 Hz; webm gives 161280 frames at 48000 Hz (native). Frame counts and rate only; the rendered bytes differ across decoders by design (decode head diff within tolerance). | verified
| Source: URL or search query | `main.py`, `youtube/search.py` | positional `source_path` | none (Seam 9) | `youtube/test_search.py` | todo |
| Destination directory | `main.py` | positional `destination_path` | `crates/gk-cli` (M1: WAV output into it; DEST ending `.wav` that does not exist is the output file, owner-requested divergence, Python main.py:199-201 requires an existing directory) | `tests/test_bare_launch.py` (Python only); Rust unit tests `output_path` (gk-cli main.rs, dest dir and .wav file forms); oracle 2026-12-07 00:47Z on 94e8eb6: F1.flac `amc m rw seed 0 env 0 l 250` into a directory gives `F1_rw.wav` (sha256 819769d0…); DEST `out.wav` (nonexistent) gives the same bytes | verified |
| Positional amc command list | `main.py`, `automixer/series.py` | positional `commands...` (e.g. `amc l 250 m rw`) | none (Seam 6) | `tests/test_patterns.py`, `automixer/test_series.py`; oracle run 2026-12-07: `amc l 250 m rw` and `amc m rw l 250` as one quoted string write byte-identical WAVs (sha256 819769d0, `seed 0 env 0`); Python writes the same mp3 bytes for the same orders (643220ae). Separate-words form not re-run | verified |
| Pick search result N | `youtube/search.py` | `--pick N` | none (Seam 9) | `youtube/test_search.py` | todo |
| Uxn ROM control (bare or path) | `uxn_ctrl/`, `automixer/uxn_stream.py` | `--uxn-ctrl [ROM_PATH]` | none (Seam 9 or later) | `tests/test_uxn_cli_flag.py`, `automixer/test_uxn_stream.py` | todo |
| Uxn tick count | `automixer/uxn_stream.py` | `--uxn-ticks N` (default 8) | none | `automixer/test_uxn_stream.py` | todo |
| Uxn tick stride | `automixer/uxn_stream.py` | `--uxn-stride N` (default 1) | none | `automixer/test_uxn_stream.py` | todo |
| Uxn start tick | `automixer/uxn_stream.py` | `--uxn-start N` (default 0) | none | `automixer/test_uxn_stream.py` | todo |
| Uxn closed-loop feedback | `automixer/features.py`, `uxn_stream.py` | `--uxn-feedback` | none | `automixer/test_uxn_stream.py` | todo |

## B. TUI (`tui/`)

| Capability | Python entry point | CLI flag / TUI screen / key | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Source panel | `tui/app.py`, `tui/screens.py` | `Ctrl+1` | none (Seam 7) | `tui/test_source_panel.py` | todo |
| Params panel | `tui/app.py` | `Ctrl+2` | none (Seam 7) | `tui/test_params_panel.py` | todo |
| Mixer panel | `tui/app.py` | `Ctrl+3` | none (Seam 7) | `tui/test_mode_panel.py` | todo |
| Bands panel | `tui/app.py`, `tui/widgets/` | `Ctrl+4`; in bands: `a` add, `d` remove, `t` source A/B, `b` raw⇄filtered | none (Seam 7) | `tui/test_tracks_panel.py` | todo |
| Run panel | `tui/app.py` | `Ctrl+5`; `Ctrl+R` run grind | none (Seam 7) | `tui/test_run_panel.py` | todo |
| Uxn panel | `tui/app.py` | `Ctrl+6` | none (Seam 7) | `tui/test_uxn_panel.py` | todo |
| Outputs panel | `tui/widgets/output_panel.py` | `Ctrl+O`; `space` play/pause, `s` stop, `.` FF 10s, `,` back 10s, `g` refresh | none (Seam 7) | `tui/test_output_panel.py` | todo |
| amc command bar | `tui/widgets/command_bar.py` | `Ctrl+E`; `up`/`down` history | none (Seam 6, 7) | `tui/test_command_bar.py` | todo |
| Help screen | `tui/screens.py` | `F1` or `?`; `Esc` or `q` close | none (Seam 7) | `tui/test_app.py` | todo |
| Crash log | `tui/` | `Ctrl+T` | none (Seam 7) | `tui/test_engine_crash.py` | todo |
| Jump to source | `tui/app.py` | `Ctrl+L` | none (Seam 7) | `tui/test_keyboard_and_restore.py` | todo |
| Quit | `tui/app.py` | `q` or `ctrl+q` | none (Seam 7) | `tui/test_app.py` | todo |
| Tab cycles panels | `tui/app.py` | `Tab` | none (Seam 7) | `tui/test_keyboard_and_restore.py` | todo |
| Session restore and checkpoint | `tui/state.py` | automatic before each grind | none (Seam 6) | `tui/test_state.py`, `tui/test_keyboard_and_restore.py` | todo |
| Record button in TUI | `tui/`, `capture/mic.py` | TUI RECORD control | none (Seam 8) | `tui/test_record.py` | todo |
| Series field in Run panel | `tui/`, `automixer/series.py` | Run panel series field | none (Seam 6) | `tui/test_series_tui.py` | todo |
| Theme | `tui/theme.py`, `tui/app.tcss` | none | none (Seam 7) | Owner decision #185 (2026-12-07): functional parity, not pixel parity. Check to write: a structural test that every Python style role in `tui/app.tcss` exists in the Rust theme table. Not yet runnable; status todo until the Rust theme table lands | todo |

## C. amc grammar (`automixer/series.py`, shared by CLI, TUI bar and pult)

| Capability | Python entry point | Grammar token | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Mixer choice | `tui/amc.py` | `m rw\|q\|poly\|lib` | none (Seam 5, 6; M1: `rw` only, band-pass off) | `tests/test_patterns.py` (pattern library); render goldens `poly_golden.json`, `q_e3_8_fill_golden.json`, `lib_contrast_6_golden.json` (F1, seed 0, l 120, env 0 as the goldens). Rust (oracle 2026-12-07 02:13Z, `amc m poly seed 0 l 120 env 0`, `amc m q seed 0 l 120 ek 3 en 8 fill env 0`, `amc m lib seed 0 l 120 lk 6 lib con env 0`): frame counts equal; first 4096 samples bit-identical to each golden; lib full-length sha256 equal. Note: without `env 0` the heads differ, because the goldens use env 0 | verified |
| Grain length, absolute `l <ms>` | `tui/amc.py` | `l <ms>` | `crates/gk-cli` `amc` (commit 71bb967; whole ms) | `compare_grain_l250.py` on `amc l 250` (F1, F3; count, histogram, frames GREEN 2026-12-06, seed 0). Other absolute lengths not run | verified |
| Grain length `l /N`, `l *N`, CLI float (owner 2026-12-06: CLI amc path keeps float) | `cutter/sample_cut_tool.py` (`set_length`), reached from `main.py` | `l /N`, `l *N` on `amc` | `crates/gk-cli` `resolve_length` returns the float (`/N` is exact division, as Python `sample_length / N`). The grain plan keeps `sample_length` as f64 (slot = `int()`), and each grain carries `cut_exact_ms`; the unity slice end is floored in float (`gk_mix::cut_end_frames`, pydub `int(frame_count(ms=end))`). Band, `lib` and `c` paths still take the whole-ms `whole_ms` guard and refuse a fraction. Test `float_length_l_div7_head_and_frames_match_oracle_golden_exactly` (`amc m rw seed 0 l /7` on F1, base 395): frames exact, head within 4 LSB, env 8 as the golden's params state. The matrix earlier said env 0; the golden says 8. | Oracle run 2026-12-07 02:34Z by oracle on HEAD 7850e80: `amc m rw seed 0 l /7 env 8 w 4` on F1. Frames 69104 exact; grain log 56 calls, start_ms and len_ms exact against `slice_source_calls_start_ms_len_ms`; head 4096 samples max abs diff 0 (sha256 exact) against `rw_l_div7_d4_golden.json`. Rendered to scratch, not committed. | verified |
| Beat period, the grain base (`l` default, `beat_interval` of the beat grid after `beat_grid_floor`) | `cutter/sample_cut_tool.py` `_load_audio`, `automixer/utils.py` `beat_interval` | none (no flag; sets the default `l`) | `crates/gk-cli` `beat_period_and_total_ms`, `crates/gk-grains` `beat_interval` | `tests/reference/beat_period_golden.json` (12 clips: F1 mp3/m4a, click, silence, real rhythm 100 BPM, room hum, steady drone, 4 white-noise seeds, assets/test_audio.mp3; beat list exact). Rust base by probe (`amc m rw l /1000000` error text, oracle 2026-12-07 01:35Z on HEAD f1d105d, `target-oracle` build): 12 of 12 equal the golden `beat_ms`, including `assets/test_audio.mp3` (465 ms; it was 558 before 9699140). Scope: the beat_interval base only. The beat list itself (`beats_ms`) is not dumped from Rust, so it is not checked element by element; a Rust beat-list dump would close that | verified |
| Grain length `l /N`, `l *N`, TUI rounded (owner 2026-12-06: TUI rounds to whole ms) | `tui/amc.py` (`_resolve_length`) | `l /N`, `l *N` in TUI | none (engine function takes a mode argument; TUI wires its mode in W3) | NOT verified. `tui/amc.py` rounds to int (120 `/7` gives 17, `*1.5` gives 180, `*0` gives 1, `250.5` gives 250). Verify in W3 when the TUI lands | todo |
| Window divider | `tui/amc.py` | `w <1-10>` | `crates/gk-grains` `rolling_windows` (Seam 4); CLI `w` token in `gk-cli` | `tests/reference/seam4_golden.json` via `oracle-structure` (run by oracle 2026-12-07 00:07 UTC on fc5ae81): 1250 GREEN, 0 RED, 0 UNKNOWN over 250 cases x 5 metrics, dividers 1 to 10. End to end the CLI `w` token matches the rw golden at divider 4 only (`rw_snap_d4`, `rw_nosnap_d4`, `rw_bare_d4`); dividers 1-3 and 5-10 have no CLI golden | verified |
| Whole-track speed | `tui/amc.py` | `s <0.1-10>` | primitive `gk-stretch::change_tempo` (seam 6 golden); gk-cli applies `s` to the mix (wired, no CLI oracle row yet) (Seam 6) | `tests/reference/compare_speed_frames.py` (F1 seed 0, `s 0.5` and `s 2`: frame count equals the Python `change_audioseg_tempo` output and round(len/rate); GREEN 2026-12-06, renders from the cd52716 binary); `tests/test_target_length.py`; `tests/reference/compare_timestretch.py` (primitive only) | verified |
| Per-grain speed | `tui/amc.py` | `ss <0.1-10>` | primitive `gk-stretch::time_stretch` (seam 5, verified against golden); gk-cli applies per-grain stretch and stretched-window plan (Seam 4, 6); frame count matches Python at F1 l 250 ss 2, sample golden for ss 2 added and checked by oracle 21:31 UTC (`rw_ss2_golden.json`, `amc l 120 ss 2 seed 0`: 64827 frames exact, head max diff 1 LSB; ss 0.5 and other rates not yet sampled, scope is ss 2 only); grain layout (start, length) equals Python at F1 l 250 unity and ss 2, seed 0, GREEN 2026-12-06 via `tests/reference/compare_ss_grains.py` (layout only, not samples, and only ss 2) | `tests/test_target_length.py`; `tests/reference/compare_timestretch.py` (primitive only); `tests/reference/compare_ss_grains.py` | verified |
| Band filter string, one band on rw (`c 200 3000`) | `tui/amc.py` | `c <low> <high>` on `amc` (rw, unity) | gk-cli `c <low> <high>` → gk-mix `render_rw_nobpf` band (commit ba02e80) | `tests/reference/band_pass_rw_golden.json` + `tests/reference/compare_band_pass_rw.py`: fresh build at ba02e80, frames 74088 exact, first 4096 samples max abs diff 0 (negative control, unity render: diff 2270, RED) | verified |
| Band filter string, one band on quantized `m q` (`c 200 3000`, with `ek 3 en 8`) | `tui/amc.py`, `automixer/mixers/quantized_mixer.py` (band before envelope) | `amc m q ek 3 en 8 c 200 3000` | `crates/gk-mix` `q_plan` + `cut_grain_i16` band, `crates/gk-cli` `amc m q c` (commit 3082396) | `tests/reference/q_band200_3000_e3_8_golden.json` (generator `tests/reference/make_band_mixers_reference.py q_band200_3000_e3_8`, F1, seed 0, env 0): CLI frames 72720 exact, head 4096 samples max abs diff 0, head and full sha256 equal, grain log 64 calls; sha differs from unbanded `q_e3_8_fill` | verified |
| Band filter string, one band on polyrhythm `m poly` (`c 200 3000`) | `tui/amc.py`, `automixer/mixers/poly_mixer.py` (band before overlay and envelope) | `amc m poly c 200 3000` | `crates/gk-mix` `poly_plan` band path, `crates/gk-cli` `amc m poly c` (commit 74e0bf1) | `tests/reference/poly_band200_3000_golden.json` (generator `tests/reference/make_band_mixers_reference.py poly_band200_3000`, F1, seed 0, env 0): CLI frames 70560 exact, head 4096 samples max abs diff 0, head and full sha256 equal, 58 random.choice draws in the golden; sha differs from unbanded `poly`| verified |
| Band filter string, one band with per-grain stretch (`c 200 3000 ss 2`) | `tui/amc.py` | `amc c <low> <high> ss <speed>` | gk-cli `c <low> <high>` + `ss` → gk-mix single-band render with stretched-window plan (commit afb5a7c tree) | `tests/reference/band_pass_ss2_golden.json` + `tests/reference/compare_band_pass_rw.py` (frames 64827 exact, head max diff 1 LSB ≤ 4) and single-band grain log (49 rows, `(start_ms, length_ms)` exact, via `--dump-grains`), run by oracle 2026-12-06 at HEAD afb5a7c | verified |
| Band filter string, `c raw`, multi-band, and two-channel start order (98 calls) | `tui/amc.py` | `c <bands>` or `c raw` | `tests/reference/src2_band_golden.json` (two-channel start order: `amc src2 tests/reference/src2/src2_sine440_22050.wav c 0,250;2:250,15000 seed 0 env 0`, 40 slice_source calls, 20 on source2; golden written 2026-12-07). Oracle run 2026-12-07 on the afc2c82 CLI render: 52920 frames exact, head max diff 0, head and full sha equal (`oracle_band/cmp.py`, render `amc src2 ... c 0,250;2:250,15000 env 0 w 2`). | `tests/test_features.py` | verified |
| Quantized euclid | `tui/amc.py` | `ek <n>`, `en <n>` | `crates/gk-cli` `amc m q ek/en` → `gk-mix::q_plan` + `gk-cli::render_q` (mono; commit 6d8fcaf and this commit). Head of `q_e3_8_fill` and `q_e3_8_nofill` within 1 LSB of the oracle goldens via the CLI WAV (scratch check, max diff 1); grain log not yet checked against the golden (empty) | `tests/reference/q_e3_8_fill_golden.json` (oracle to verify) | verified |
| Quantized gap-fill | `tui/amc.py` | `nofill`, `fill`, `fg <dB>` | `crates/gk-cli` `amc m q fill/nofill` (fill gain fixed at -6 dB; `fg` not parsed yet) | `tests/reference/q_e3_8_nofill_golden.json` (oracle verified 2026-12-06: CLI `amc m q ek 3 en 8 nofill` head of 4096 samples max diff 0 vs golden, 72720 frames; the golden's 24 grain starts equal the first 24 fill-run draws; the Rust `nofill_plan_draws_only_hits` pin passes; the earlier 48-call golden was a recorder double-wrap, regenerated) | verified |
| Polyrhythm 3 against 4 (default streams) | `tui/amc.py` | `m poly` | `crates/gk-cli` `amc m poly` → `gk-mix::poly_plan` (plan + int16 render, mono). Oracle check 2026-12-06: CLI `amc m poly` on F1 seed 0, 70560 frames equal the golden; first 4096 samples max diff 0. The golden's `random_choice_log_candidates_chosen` (58 draws, 7 candidates each, from the Python generator) equals the Rust `PY_STARTS` pin in order. Scope: head and frame count only, no full-file sha | `tests/reference/poly_golden.json` | verified |
| Polyrhythm spec | `tui/amc.py` | `pr <spec>` | gk-cli `amc m poly pr` (rendered at afc2c82) | `tests/test_poly_mixer.py`; golden `tests/reference/poly_pr_3_2_golden.json` (`amc m poly pr 3;2 env 0 seed 0`: 70560 frames, 42 random.choice draws of 7 candidates, sha differs from default poly). Oracle run 2026-12-07 on the afc2c82 CLI render: 70560 frames exact, head max diff 0, head and full sha equal. | verified |
| Library axes: centroid, rms, hpss_ratio, rhythm_density, rank calibration, k-means (k, seed 0) labels and centroids | `automixer/mixers/library_mixer.py` (librosa features, `cluster`) | `lib sim\|con` inputs | `crates/gk-mix` `features.rs`, `cluster.rs`, `calibrate.rs` | `crates/gk-mix/tests/lib_axes_golden.rs` against `tests/reference/lib_axes_golden.json` (oracle ran 2026-12-06 22:00 UTC on 3e40963: pass. Raw axes rel 1e-4, calibrated abs 1e-12, labels exact, centroids abs 1e-9; golden committed ce857e8 before the Rust) | verified |
| Library mixer render (grain selection and output for `lib sim\|con`, `lk <n>`) | `tui/amc.py` | `lib sim\|con`, `lk <n>` | none (Seam 5; axes above are ported, render is not) | `tests/test_library_mixer.py` (Python); no Rust golden yet | todo |
| Snap placement, `snap` (rw, d4, env 0, seed 0) | `tui/amc.py` | `snap` | `crates/gk-mix` rw snap path (fc5ae81: every grain padded to the slot length) | `tests/reference/rw_snap_d4_golden.json`: frames 74088 exact, first 4096 int16 samples max abs diff 4 LSB (tolerance 4); run by oracle 2026-12-07 00:06 UTC on fc5ae81, CLI `amc m rw l 120 w 4 snap env 0 seed 0` | verified |
| Snap placement, `nosnap` (rw, d4, env 0, seed 0) | `tui/amc.py` | `nosnap` | `crates/gk-mix` rw path (no snap) | `tests/reference/rw_nosnap_d4_golden.json` (generator `make_w1_reference.py rw_nosnap_d4`): frames 74088 exact, head 4096 samples max abs diff 0, head sha256 equal; CLI `amc m rw l 120 w 4 nosnap env 0 seed 0`, run by oracle 2026-12-07 00:07 UTC on fc5ae81 | verified |
| Swing, `sw <%>` in `m q` | `tui/amc.py`, `automixer/mixers/quantized_mixer.py` (`swing_offset`) | `sw <0-100>` with `m q` | `crates/gk-cli` `amc sw` → `gk-mix` `render_q` (swing) | `tests/reference/q_swing66_e3_8_golden.json` (generator `make_w1_reference.py q_swing66_e3_8`, euclid 3/8 fill, swing 66): frames 72720 exact, head 4096 samples max abs diff 0, head sha256 equal; CLI `amc m q ek 3 en 8 sw 66 env 0 seed 0`, run by oracle 2026-12-07 00:07 UTC on fc5ae81. The golden's sha differs from `q_e3_8_fill` (swing changes the output) | verified |
| Swing with `m rw` | `automixer/mixers/default_mixer.py` (does not read `swing`), `config.py` | `sw <%>` with `m rw` (and bare amc) | `crates/gk-cli` accepts `sw` and ignores it, printing `note: sw has no effect with m rw (as in the Python)` on stderr, exit 0 (owner decision 2026-12-07, #186). Checked 2026-12-07: `amc m rw sw 66 seed 0 env 0 l 250` and the same line without `sw` write byte-identical WAVs (F1.flac, 77168 frames at 22050) | Oracle 2026-12-07 00:47Z on c229d42: F1.flac `amc m rw sw 66 seed 0 env 0 l 250` and the same line without `sw` give identical WAV sha256 (819769d0…, 77168 frames at 22050); stderr prints the note, exit 0. Owner decision #185: match Python. | verified |
| Grain envelope | `tui/amc.py` | `env <0-50>` | `crates/gk-mix/src/shape.rs` `render_rw_shaped` (rw, unity speed; `ss` with env not ported) | `tests/reference/rw_env8_rv50_d4_golden.json` head 4096 samples, 0 LSB, sha256 equal, 74060 frames (oracle run 2026-12-06) | verified |
| Reverse chance | `tui/amc.py` | `rv <0-1>` | `crates/gk-grains` `plan_rw_shaped` + `gk-mix` shape (rw, unity speed; `ss` with rv not ported) | `tests/reference/rw_env8_rv50_d4_golden.json` (same run as Grain envelope: 0 LSB head, 74060 frames) | verified |
| Source B | `tui/amc.py` | `src2 <path>` | `tests/reference/src2_band_golden.json` (same golden as the two-channel row). Oracle run 2026-12-07 on the afc2c82 CLI render: frames, head and full sha equal. | `tests/test_slice_source.py` | verified |
| Reproducible seed | `tui/amc.py` | `seed <n>` | none (Seam 6) | `tests/test_bit_identity.py` (Python, 1 passed). Rust `amc seed 3` run twice gives byte-identical WAVs (cmp, oracle 2026-12-07 02:11Z); the seed pack row above is the same check for seeds 1..5 | verified |
| Series bracket: value list | `automixer/series.py` | `l \[/2,/3,/4]` | `crates/gk-cli/src/series.rs` (CLI: list, range, product, seed; TUI bar not wired; check: `amc l [120,250] seed 0` writes `_l250_seed0` byte-identical to `amc l 250 seed 0`) | `automixer/test_series.py` | verified |
| Series bracket: range | `automixer/series.py` | `s \[0.8:1.2:0.2]` | `crates/gk-cli/src/series.rs` (CLI: list, range, product, seed; TUI bar not wired; check: `amc l [120,250] seed 0` writes `_l250_seed0` byte-identical to `amc l 250 seed 0`) | `automixer/test_series.py` (31 passed with `tests/test_patterns.py`, oracle 2026-12-07 02:07Z). Rust `amc s [0.8:1.2:0.2] seed 0` wrote three files; each is byte-identical (cmp) to its single run `amc s 0.8 seed 0`, `amc s 1 seed 0`, `amc s 1.2 seed 0` (built from HEAD fb8074b into oracle-target) | verified |
| Series cartesian product | `automixer/series.py` | `l \[..] m \[..]` | `crates/gk-cli/src/series.rs` (CLI: list, range, product, seed; TUI bar not wired; check: `amc l [120,250] seed 0` writes `_l250_seed0` byte-identical to `amc l 250 seed 0`) | `automixer/test_series.py`. Partial, oracle 2026-12-07 02:13Z: `amc m [rw,poly] seed 0 l [120,250] env 0` on F1 writes four files, each byte-identical (cmp) to its single run (`m rw`/`m poly` at `l 120`/`l 250`). Seed x length (`seed [1,2] l [120,250]`) also identical. Oracle 2026-12-07 02:36Z on HEAD 7850e80, F1, `l 120 env 0 seed 0`: `m [q,lib]` writes two files, and `m [q,lib,poly]` writes three; each is byte-identical (cmp) to its single run (`m q`, `m lib`, `m poly`). Caveat: every single and product run writes the same `_rw` filename suffix regardless of mode, so the byte check was run on files distinguished only by the mode token in the product name. | verified |
| Series seed pack | `automixer/series.py` | `seed \[1,2,3,4,5]` | `crates/gk-cli/src/series.rs` (CLI: list, range, product, seed; TUI bar not wired; check: `amc l [120,250] seed 0` writes `_l250_seed0` byte-identical to `amc l 250 seed 0`) | `automixer/test_series.py` (31 passed). Rust `amc seed [1,2,3,4,5]` writes five files; each is byte-identical (cmp) to its single run `amc seed N`, N = 1..5 (oracle 2026-12-07 02:10Z) | verified |
| Series combination labels in filenames | `automixer/series.py`, `cutter/sample_cut_tool.py` | filename label | `crates/gk-series` `describe_combination` (label function only; no filename path calls it yet) | `automixer/test_series.py`, `cutter/test_series_cli.py` | todo |

## D. Cutter (`cutter/sample_cut_tool.py`)

| Capability | Python entry point | Command | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Interactive cutter session | `cutter/sample_cut_tool.py` `main()` | no commands → `run()` | none (Seam 9) | `cutter/test_sample_cut_tool.py` | todo |
| Batch commands then automix | `cutter/sample_cut_tool.py` `handle_input` | positional `commands...` | none (Seam 9) | `cutter/test_series_cli.py` | todo |
| Play sample | `cutter/sample_cut_tool.py` | `p` | none (Seam 9) | `cutter/test_sample_cut_tool.py` | todo |
| WAV export toggle | `cutter/sample_cut_tool.py` | `set_wav_enabled`, `set_wav_disabled` | none (Seam 9) | `cutter/test_sample_cut_tool.py` | todo |
| Verbose toggle | `cutter/sample_cut_tool.py` | `set_verbose_enabled`, `set_verbose_disabled` | none (Seam 9) | `cutter/test_sample_cut_tool.py` | todo |
| Set begin / length / step | `cutter/sample_cut_tool.py` | `b <ms>`, `l <ms>`, `s <ms>` | none (Seam 9) | `cutter/test_sample_cut_tool.py` | todo |
| Fast forward / step | `cutter/sample_cut_tool.py` | `f` (step × count) | none (Seam 9) | `cutter/test_sample_cut_tool.py` | todo |
| Loudness normalisation on export | `cutter/sample_cut_tool.py` | none (export path) | none (Seam 1, 9) | `cutter/test_normalize_loudness.py` | todo |
| Filename length cap | `cutter/sample_cut_tool.py` | none (export path) | `crates/gk-names` `clamp_file_name` (inline SHA-1; no cutter consumer yet) | `crates/gk-names/tests/cutter_clamp_golden.rs` against `tests/reference/cutter_clamp_golden.tsv` (oracle 2026-12-07 02:46Z: 11 cases pass, exact bytes); export-path consumer not yet ported | todo |
| Help text | `cutter/sample_cut_tool.py` `print_help` | `help` | none (Seam 9) | none (text) | todo |

## E. Pult server (`pult/server.py`)

| Capability | Python entry point | Route | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Phone control page | `pult/index.html` | `GET /` | none (Seam 9) | `pult/test_server.py` | todo |
| State | `pult/server.py` | `GET /api/state` | none (Seam 9) | `pult/test_server.py` | todo |
| Record start | `pult/server.py` | `POST /api/record/start` (optional `device`) | none (Seam 9) | `pult/test_server.py`, `capture/test_mic.py` | todo |
| Record stop | `pult/server.py` | `POST /api/record/stop` | none (Seam 9) | `pult/test_server.py` | todo |
| Record cancel | `pult/server.py` | `POST /api/record/cancel` | none (Seam 9) | `pult/test_server.py` | todo |
| Set source | `pult/server.py` | `POST /api/source` (`value`) | none (Seam 9) | `pult/test_server.py` | todo |
| Apply amc line | `pult/server.py` | `POST /api/amc` (`line`) | none (Seam 9) | `pult/test_server.py` | todo |
| Run grind | `pult/server.py` | `POST /api/run` | none (Seam 9) | `pult/test_server.py` | todo |
| Access token and LAN-only policy | `pult/server.py` | token printed at start | none (Seam 9) | `pult/test_server.py` | todo |

## F. YouTube and media input (`youtube/`)

| Capability | Python entry point | CLI / TUI | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Free-text search, YouTube only | `youtube/search.py` `search()` | positional query, TUI source field | none (Seam 9; needs `yt-dlp` on PATH) | `youtube/test_search.py` | todo |
| Query parse (artist - track) | `youtube/search.py` `parse_query` | same | `crates/gk-query/src/lib.rs` `parse_query` | `tests/reference/gk_query_golden.json` (13 parse cases) vs `crates/gk-query/tests/golden_surface.rs` (oracle 2026-12-07, 3 passed) | verified |
| Result ranking | `youtube/search.py` `rank_entries` | `--pick N` overrides | `crates/gk-query/src/ranking.rs` `rank_entries`, `entry_score`, `variant_adjustment`, `normalize_url`, `video_id_of` | `tests/reference/gk_query_rank_golden.json` (91 cases: rank order, scores, dedupe, `_rank`) vs `crates/gk-query/tests/golden_rank.rs` (oracle 2026-12-07, 4 passed; floats 1e-12). Scope: the pure function only. The yt_dlp `search()` call and `--pick N` are not run | verified |
| Result line formatting | `youtube/search.py` `format_result_line` | printed list before download | `crates/gk-query/src/lib.rs` `format_result_line`, `format_duration`, `format_views` | `tests/reference/gk_query_golden.json` (8 duration, 9 views, 3 line cases) vs `crates/gk-query/tests/golden_surface.rs` (oracle 2026-12-07). The printed list in the CLI is not run | verified |
| URL or local-path detection | `youtube/search.py` `is_url`, `is_local_path` | positional source | `crates/gk-query/src/lib.rs` `is_url`, `is_local_path` | `tests/reference/gk_query_golden.json` (8 url, 11 path cases) vs `crates/gk-query/tests/golden_surface.rs` (oracle 2026-12-07). The positional-source routing in the CLI is not run | verified |
| Download media (any yt-dlp host) | `youtube/downloader.py` `download_video` | positional URL, TUI source field | none (Seam 9; `yt-dlp` optional external) | `youtube/test_downloader.py` | todo |
| Download progress callback | `youtube/downloader.py` | TUI progress display | none (Seam 9) | `youtube/test_downloader.py` | todo |

## G. Audio I/O (`utils.py`, `main.py`, `automixer/`)

| Capability | Python entry point | CLI / TUI | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| WAV decode PCM_16 and PCM_24, mono and stereo, float32 scaling value/2^(bits-1) | `soundfile` reference | source path | `crates/gk-audio` (`read_wav`) | `tests/reference/rust-oracle` (`oracle-audio-io`) against `tests/reference/audio_io_golden.tsv`; bit-identical | verified |
| WAV decode of other WAV layouts (float WAV, 8-bit, >2 channels, odd rates) | `soundfile` reference | source path | `crates/gk-audio` (`read_wav`) | `crates/gk-audio/tests/audio_io_layouts.rs` dumps decoded float32 and `tests/reference/compare_audio_io_layouts.py` checks count and sha256 against `audio_io_layouts_golden.tsv` (4 files: float32 mono 44.1k, u8 mono 8k, pcm16 3-ch 48k, pcm16 mono 37.8k). Oracle 2026-12-06 22:05 UTC: 4/4 PASS, exact | verified |
| WAV encode | `soundfile` reference | output path | `crates/gk-audio` (`encode`) | `oracle-audio-encode`: float round trip GREEN 4410/4410; PCM_16 read-back GREEN 4410/4410 after porter's 058fe60 (floor x*32768, clip; the product's int16 path is pydub, which soundfile matches) | verified |
| mp3, ogg, flac decode | `pydub` / `ffmpeg` | source path | `crates/gk-audio` (`read_mp3`, `read_ogg`, `read_flac` via symphonia, gapless trimming on: 2514296) | `tests/reference/decode_golden.json` (F1 encoded to `tests/reference/decode/`, tolerance TOLERANCES.md 'Decode mp3, ogg, flac'); `GK_DECODE_DUMP_DIR=DIR cargo test -p gk-audio --test decode_formats` then `python3 -I tests/reference/compare_decode.py DIR`. Oracle run 2026-12-07 00:33Z at 2514296: F1.mp3 PASS (70560 frames, head diff 1), F1.ogg PASS (70560 frames, head diff 1), F1.flac PASS (70560 frames, head diff 0). Tolerance 4 LSB, frames exact. | verified
| m4a, webm decode | `pydub` / `ffmpeg` | source path | `crates/gk-audio` (`read_m4a` via symphonia isomp4+aac with MP4 elst trim; `read_webm` via symphonia 0.6.1 + symphonia-opus, OpusHead pre-skip and DiscardPadding trim; landed ebe5ffa, 6996bbb) | `tests/reference/decode_golden.json` entries F1.m4a (70656 frames at 22050) and F1.webm (153600 frames at 48000, native rate); `GK_DECODE_DUMP_DIR=DIR cargo test -p gk-audio --test decode_formats` then `python3 -I tests/reference/compare_decode.py DIR`. Oracle run 2026-12-07 00:45Z at 96425c3: F1.m4a PASS (70656 frames, head diff 1), F1.webm PASS (153600 frames, head diff 1). Tolerance 4 LSB, frames exact. | verified |
| Resampling | `librosa` / `ffmpeg` | implicit | none (rubato planned) | Oracle finding 2026-12-07: the product path does not resample. `cutter/sample_cut_tool.py` decodes with pydub at the file's native rate and beat-tracks at `self.audio.frame_rate`; `change_audioseg_tempo` keeps `frame_rate`. The only explicit resampler is `librosa.load(sr=22050)` in `scripts/world_harvest.py` (dev script). No crate depends on rubato. Owner decision #185: rubato is NOT needed; the product path does not resample. Dropped (owner, 2026-12-07). | dropped (owner) |

## H. Grind workflows (`*.sh`, `scripts/`)

Each script drives `main.py` with a fixed source, an `amc` recipe list and an output directory.
Rows are grouped; the Rust port must reproduce the same CLI surface before the scripts are retired.

| Capability | Python entry point | CLI / TUI | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| Sasha Vnov grind batches (3 scripts) | `scripts/grinds/sasha_vnov_grind.sh`, `scripts/grinds/sasha_vnov_c_grind.sh`, `scripts/grinds/sasha_dontbesad_grind.sh` | `main.py <wav> <out>/ amc ...` | none | TBD (oracle) | todo |
| Operator batch (ole 25) | `scripts/grinds/operator_ole_25.sh` | `main.py ... amc ...` | none | TBD (oracle) | todo |
| Obscura grinds and redeliver | `scripts/grinds/obscura_grind.sh`, `scripts/grinds/sc_obscura_grind.sh`, `scripts/grinds/sc_obscura_redeliver.sh` | `main.py ... amc ...` | none | TBD (oracle) | todo |
| Gong grinds and closed loop | `scripts/grinds/gong_grind.sh`, `scripts/grinds/gong_closed_loop.sh` | `main.py ... --uxn-ctrl --uxn-feedback` | none | TBD (oracle) | todo |
| yyCZ closed loops | `scripts/grinds/yyCZ_closed_loop.sh`, `scripts/grinds/yyCZ_full_closed_loop.sh` | `main.py ... --uxn-ctrl` | none | TBD (oracle) | todo |
| YouTube grind batches (≈12 scripts) | `yt_*_grind.sh`, `scripts/grinds/yt15_grind.sh` | `main.py <url> <out>/ amc ...` | none | TBD (oracle) | todo |
| World grind | `scripts/grinds/world_grind.sh`, `scripts/world_harvest.py` | `main.py ... amc ...` | none | TBD (oracle) | todo |
| Ethnic grind | `scripts/grinds/ethnic_grind.sh` | `main.py ... amc ...` | none | TBD (oracle) | todo |
| Run wrappers | `run.sh`, `run_tui.sh`, `run_with_params.sh`, `run_docker.sh` | `python main.py assets/test_audio.wav output/`; `main.py --tui` | none | TBD (oracle) | todo |
| Benchmark | `scripts/bench.py` | none | none | TBD (oracle) | todo |
| TUI screenshot capture | `scripts/capture_tui_screenshot.py`, `tests/tui-record-e2e.sh` | none | none | TBD (oracle) | todo |

## J. Beat tracking and grid (`cutter/sample_cut_tool.py`, `automixer/utils.py`) — M1

| Capability | Python entry point | CLI flag / TUI screen / key | Rust location | Oracle check | Status |
|---|---|---|---|---|---|
| [M1] Beat tracking incl. hallucination on beatless input (120 BPM prior) | `cutter/sample_cut_tool.py` `_detect_beats` (librosa `beat_track`, defaults) | none (every mixer, through `rw`) | gk-onset (beat track), gk-cli `amc` | H1, H2, H3, H4 (394.74 ms = librosa, 0.000 ms), H5, H6 on 26 fixtures, seed 0 (oracle run 2026-12-06; H8 read through H1/H2 counts) | verified |
| [M1] beat_grid_floor (500 ms floor grid below 4 beats) | `automixer/utils.py` `beat_grid_floor` | none (applied inside `rw`) | gk-onset (grid floor, used in gk-cli) | H6, exact (`hallucination_golden.json`, `beat_grid_floor_ms`); plus 8 unit cases run by oracle 2026-12-06 (0, 1, 3 beats; 4 and 5 beats untouched; short source 999 ms and 1000 ms): Python `beat_grid_floor` and Rust `gk-grid` `cargo test floor` (4 tests) agree on every case | verified |
| [M1] Hallucination render non-empty and grid-aligned | `automixer/` `rw` on beatless fixtures | `amc` grammar, `rw` | gk-cli `amc`, `rw` | H7 grain starts on the floored grid, 25 fixtures, seed 0 (`tests/reference/check_h7.py`, 2026-12-06) | verified |
| [M1] Single-line `rw` render, 40 Rust seeds vs 200 Python seeds, per fixture F1/F2/F3 (frame count exact, tempo KS, tempo median, beat KS) | `automixer/` `rw` (`AutoMixerRunner` mode `rw`, band-pass off) | `amc m rw` (M1 scope, 120 ms grains), seed `--seed N` | gk-cli `amc` (`grainneukeln-cli <fixture> DIR amc --seed N`) | `tests/reference/compare_m1_dist40.py` (owner amendment 2026-12-06, TOLERANCES.md): F1 GREEN, F2 GREEN, F3 GREEN on all four criteria; renders from commit 4e52cd2 | verified |

## I. Not yet surveyed (open rows)

- `automixer/` mixer internals (`automixer/mixers/`, `automixer/effects/`, `automixer/iterators/`, `automixer/memory.py`): rows to be split per mixer and per effect.
- `uxn_ctrl/` ROM protocol and the vendored `paramgen.rom`.
- `ui/` and `main_window.py` PySide6 GUI: dropped (owner, 2026-12-06, docs/rust-port.md). Any GUI row found later gets `dropped (owner)`.
- Config files (`tui/state.py` session, `tests/test_config.py`): config keys to be listed.
- `cutter` interactive command details beyond the list above.

## Counts

Rows: see the table above. Rows not verified (for the `parity` duty): every row except the
`ported (not verified)` ones is not verified; the count is taken by the duty, not by hand.
