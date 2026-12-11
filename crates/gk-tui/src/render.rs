//! Draws the `App` model with ratatui. Nothing here changes state: the model is the source of truth, and the
//! oracle checks what is drawn through ratatui's `TestBackend` buffer.

use ratatui::{
    layout::{Constraint, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};

use crate::app::{App, Focus, Screen, SourceStop};
use crate::help::HELP_TEXT;

/// The numbered panels, in the Python order (`Ctrl+1`..`Ctrl+6`, then `Ctrl+O` for outputs).
/// The Params panel's input labels in Python's Grid order (`tui/widgets/params_panel.py`): the name, the range or
/// the choices. The field names in `app::PARAMS_FIELDS` are the keys; these are what the panel draws.
pub const PARAMS_LABELS: [&str; 7] = [
    "Speed (0.1-10)",
    "Sample speed (0.1-10)",
    "Window divider (1-10)",
    "Sample length (ms) · /2 /3 *2",
    "Envelope taper % (0-50)",
    "Reverse probability (0-1)",
    "Seed (blank = random)",
];
/// Index of the seed input in `PARAMS_LABELS`.
const PARAMS_SEED: usize = 6;
/// Python's seed Input placeholder, drawn while the seed is blank.
const SEED_PLACEHOLDER: &str = "e.g. 42 — same seed + params = identical render";
/// Python's series Input placeholder, drawn while the series is blank.
const SERIES_PLACEHOLDER: &str = "blank = one render;  l [/2,/3,/4]  → 3 renders";
/// The Script line's placeholder, drawn while it is blank.
const SCRIPT_PLACEHOLDER: &str = "blank = the amc line;  e.g. grid 2 | pick random";

pub const PANELS: &[(char, &str)] = &[
    ('1', "source"),
    ('2', "params"),
    ('3', "mixer"),
    ('4', "bands"),
    ('5', "run"),
    ('6', "uxn"),
    ('o', "outputs"),
];

pub fn draw(frame: &mut Frame, app: &App) {
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .split(frame.area());

    frame.render_widget(
        Paragraph::new("grainneukeln TUI  ·  F1 help  ·  F2-F8 panels  ·  Ctrl+R run  ·  q quit"),
        rows[0],
    );

    // Each panel's summary line, the focused one reversed. The Params panel keeps its seven inputs on separate
    // lines (Python `ParamsPanel` Grid: a label and an Input per field), so its line is only the heading.
    let mut body: Vec<Line> = PANELS
        .iter()
        .map(|(id, name)| {
            let focused = app.focus == Focus::Panel(*id);
            let style = if focused {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default()
            };
            let line = if *id == '1' {
                let status = app.source_status.as_deref().unwrap_or("");
                let picks = if app.source_picker.visible() {
                    format!("  {} results", app.source_picker.rows().len())
                } else {
                    String::new()
                };
                let b_status = app.source2_status.as_deref().unwrap_or("");
                format!(
                    "Ctrl+{id}  {name}: {}{picks}  {status}  B {}  {b_status}",
                    app.source_text, app.source2_text
                )
            } else if *id == '4' {
                let cursor = app.tracks.cursor();
                match app.tracks.tracks().get(cursor) {
                    Some(_) => {
                        let row = app.tracks.row(cursor);
                        format!(
                            "Ctrl+{id}  {name}: track {} {}-{} {} {}  low {} high {}  {}",
                            row[0],
                            row[1],
                            row[2],
                            row[3],
                            row[4],
                            app.track_text[0],
                            app.track_text[1],
                            app.tracks.status
                        )
                    }
                    None => format!("Ctrl+{id}  {name}"),
                }
            } else if *id == '5' {
                let ready = app.session_view().is_runnable(|_| false);
                let last = app.run.log.last().map(String::as_str).unwrap_or("");
                format!(
                    "Ctrl+{id}  {name}: series {}  [{}]  {last}",
                    app.series_text,
                    crate::run_panel::button_label(ready)
                )
            } else if *id == '6' {
                let status = crate::uxn::status_line(&crate::uxn::readiness(&app.uxn_rom_text));
                format!(
                    "Ctrl+{id}  {name}: rom {}  ticks {}  drive {}  closed-loop {}  {status}",
                    app.uxn_rom_text,
                    app.uxn_ticks_text,
                    if app.uxn_enabled { "on" } else { "off" },
                    if app.uxn_feedback { "on" } else { "off" }
                )
            } else if *id == 'o' {
                let selected = app.outputs.selected().unwrap_or("nothing listed");
                format!(
                    "Ctrl+{id}  {name}: {}  {} listed of {}  selected {selected}  {}",
                    app.outputs.status_line(app.player),
                    app.outputs.shown().len(),
                    app.outputs.total(),
                    app.outputs.note
                )
            } else if *id == '3' {
                use crate::app::{MixerStop, MIXER_FIELDS, MIXER_STOPS};
                match MIXER_STOPS[app.mixer_cursor] {
                    MixerStop::Mode => match &app.mixer_mode_highlight {
                        Some(h) => format!(
                            "Ctrl+{id}  {name}: mode = {} (open, highlight {h})",
                            app.mixer_pick.mode
                        ),
                        None => format!("Ctrl+{id}  {name}: mode = {}", app.mixer_pick.mode),
                    },
                    MixerStop::LibPolicy => match &app.mixer_lib_highlight {
                        Some(h) => format!(
                            "Ctrl+{id}  {name}: lib_policy = {} (open, highlight {h})",
                            app.mixer_pick.lib_policy
                        ),
                        None => format!(
                            "Ctrl+{id}  {name}: lib_policy = {}",
                            app.mixer_pick.lib_policy
                        ),
                    },
                    MixerStop::Text(i) => format!(
                        "Ctrl+{id}  {name}: {} = {}",
                        MIXER_FIELDS[i], app.mixer_text[i]
                    ),
                    MixerStop::Snap => format!("Ctrl+{id}  {name}: snap = {}", app.mixer_pick.snap),
                    MixerStop::Fill => format!("Ctrl+{id}  {name}: fill = {}", app.mixer_pick.fill),
                }
            } else {
                format!("Ctrl+{id}  {name}")
            };
            Line::from(Span::styled(line, style))
        })
        .collect();
    // The Params panel's seven inputs under its heading, one line each in the Python Grid order: the label, the
    // typed value, and the cursor `>` on the focused input (Tab moves it). `params_status` (a refusal, or
    // `applied`) is on the sample-length line, whose Enter resolves `/N` and `*N`.
    if let Some(params_row) = PANELS.iter().position(|(id, _)| *id == '2') {
        let lines: Vec<Line> = PARAMS_LABELS
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let mark = if i == app.params_cursor { ">" } else { " " };
                let status = if i == crate::app::SAMPLE_LENGTH {
                    app.params_status.as_deref().unwrap_or("")
                } else {
                    ""
                };
                // Python's blank seed Input shows its placeholder; the value is still empty.
                let value = if i == PARAMS_SEED && app.params_text[i].is_empty() {
                    SEED_PLACEHOLDER
                } else {
                    app.params_text[i].as_str()
                };
                Line::from(format!("    {mark} {label} = {value}  {status}"))
            })
            .collect();
        let at = params_row + 1;
        body.splice(at..at, lines);
    }
    // The Run panel's four render options (Python's checkboxes), on a line under the Run summary. Each mark is
    // `x` when on; they toggle on Space or Enter with Tab moving between them (`app.run_key`).
    let run_options = {
        let [wav, verbose, self_feed, low_mem] = app.run_options;
        let mark = |on: bool, label: &str| format!("[{}] {label}", if on { "x" } else { " " });
        Line::from(format!(
            "      {}  {}  {}  {}",
            mark(wav, "WAV"),
            mark(verbose, "Verbose"),
            mark(self_feed, "Self-feed"),
            mark(low_mem, "Low-mem")
        ))
    };
    // The Run panel's series input (Python `series_label` + `series_spec` Input) under the options: the grammar hint
    // with the typed value, marked `›` while Tab has the focus on it (`app.run_cursor == 4`).
    let run_series = {
        let mark = if app.run_cursor == 4 { "›" } else { " " };
        Line::from(format!(
            "      Series (optional) · l [/2,/3] · s [0.8:1.2:0.2] · m [rw,q]  {mark} [{}]",
            if app.series_text.is_empty() {
                SERIES_PLACEHOLDER
            } else {
                app.series_text.as_str()
            }
        ))
    };
    // The Run panel's Script line (docs/language.md "TUI script entry"): when not blank, Run renders it
    // through the script engine instead of the amc tokens. `›` marks it while Tab has the focus (`run_cursor == 5`).
    let run_script = {
        let mark = if app.run_cursor == 5 { "›" } else { " " };
        Line::from(format!(
            "      Script (optional) · grid 2 | pick random | backwards 0.3  {mark} [{}]",
            if app.script_text.is_empty() {
                SCRIPT_PLACEHOLDER
            } else {
                app.script_text.as_str()
            }
        ))
    };
    // The Uxn panel's controls (Python `UxnPanel`: two checkboxes, the ROM and tick inputs, the Preview button and
    // its status label), one group per line under the panel heading. `>` marks the control `app.uxn_cursor` is on
    // (Tab order: ROM, Ticks, Drive, Closed-loop, Preview).
    let uxn_lines = {
        let mark = |i: usize| if app.uxn_cursor == i { ">" } else { " " };
        let check = |on: bool| if on { "x" } else { " " };
        let status = crate::uxn::status_line(&crate::uxn::readiness(&app.uxn_rom_text));
        vec![
            Line::from(format!(
                "    {} [{}] Drive from ROM   {} [{}] Closed-loop",
                mark(2),
                check(app.uxn_enabled),
                mark(3),
                check(app.uxn_feedback)
            )),
            Line::from(format!(
                "    {} ROM   [{}]   {} Ticks [{}]",
                mark(0),
                app.uxn_rom_text,
                mark(1),
                app.uxn_ticks_text
            )),
            Line::from(format!(
                "    {} [ Preview plan (no render) ]   {status}",
                mark(4)
            )),
        ]
    };
    // The Source panel's capture Select (Python `SourcePanel` `_device_options`), drawn under the Source line: the
    // value shown is the chosen device (`auto (default input)` until one is picked), marked `▾` while the picker has
    // focus. While it has focus the option list is drawn under it, from the cached listing in
    // `app.record_device_options` (a draw never lists devices itself: that runs `pactl`); `›` marks the chosen one.
    let device_select = {
        let focused = app.focus == Focus::Panel('1') && app.source_stop == SourceStop::RecordDevice;
        let mark = if focused { "▾" } else { " " };
        let value = app
            .record_device
            .as_deref()
            .map(device_label)
            .unwrap_or_else(|| "auto (default input)".to_string());
        let mut lines = vec![Line::from(format!("      Record device {mark} [{value}]"))];
        if focused {
            let options = std::iter::once("auto (default input)".to_string())
                .chain(app.record_device_options.iter().cloned());
            for option in options {
                let chosen = match app.record_device.as_deref() {
                    None => option == "auto (default input)",
                    Some(device) => device == option,
                };
                let at = if chosen { "›" } else { " " };
                let label = device_label(&option);
                lines.push(Line::from(format!("        {at} {label}")));
            }
        }
        lines
    };

    // Each panel's sub-lines are spliced in panel order, immediately under its heading: a splice shifts every
    // later index, so walking PANELS once is what keeps each block under the right panel.
    for (row, (id, _)) in PANELS.iter().enumerate() {
        let lines: Vec<Line> = match *id {
            '1' => device_select.clone(),
            '4' if !app.tracks.tracks().is_empty() => {
                // Python `add_columns("#", "low Hz", "high Hz", "src", "filter")`.
                let mut table = vec![Line::from(format!(
                    "      {:>3}  {:>7}  {:>7}  {:<4}  {}",
                    "#", "low Hz", "high Hz", "src", "filter"
                ))];
                for i in 0..app.tracks.tracks().len() {
                    let [n, low, high, src, filter] = app.tracks.row(i);
                    let mark = if i == app.tracks.cursor() { ">" } else { " " };
                    table.push(Line::from(format!(
                        "    {mark} {n:>3}  {low:>7}  {high:>7}  {src:<4}  {filter}"
                    )));
                }
                table
            }
            '5' => vec![run_options.clone(), run_series.clone(), run_script.clone()],
            '6' => uxn_lines.clone(),
            _ => Vec::new(),
        };
        body.splice(row + 1..row + 1, lines);
    }
    let body_rows = body.len() as u16 + 2;
    // The Uxn panel's log (Python's RichLog under the panel) is kept in full in `app.uxn_plan`; it shows its tail
    // under the panel list, as many lines as fit.
    if app.uxn_plan.is_empty() {
        frame.render_widget(
            Paragraph::new(body).block(Block::bordered().title(" panels ")),
            rows[1],
        );
    } else {
        // The panels keep their room first, but the log never disappears into a zero-height area: on a short
        // terminal it keeps its border and one line, and the panel block clips (it is a fixed paragraph).
        let panels_h = body_rows.min(rows[1].height.saturating_sub(3));
        let parts =
            Layout::vertical([Constraint::Length(panels_h), Constraint::Min(0)]).split(rows[1]);
        frame.render_widget(
            Paragraph::new(body).block(Block::bordered().title(" panels ")),
            parts[0],
        );
        let visible = parts[1].height.saturating_sub(2) as usize;
        let skip = app.uxn_plan.len().saturating_sub(visible);
        let log: Vec<Line> = app.uxn_plan[skip..]
            .iter()
            .map(|l| Line::from(l.as_str()))
            .collect();
        frame.render_widget(
            Paragraph::new(log).block(Block::bordered().title(" uxn log ")),
            parts[1],
        );
    }

    let amc_title = match (&app.amc_status, app.focus == Focus::Amc) {
        (Some(status), _) => format!(" amc (Ctrl+E) · {status} "),
        (None, true) => " amc (Ctrl+E) · typing ".to_string(),
        (None, false) => " amc (Ctrl+E) ".to_string(),
    };
    // The live recipe (Python `CommandBar` `#recipe_line`): what Run will render, repainted from the panels.
    let recipe = crate::amc::format_amc(&app.full_session(), false);
    frame.render_widget(Paragraph::new(recipe), rows[2]);
    frame.render_widget(
        Paragraph::new(app.amc_line.as_str()).block(Block::bordered().title(amc_title.as_str())),
        rows[3],
    );

    let status = match &app.crash_notice {
        Some(notice) => format!("focus: {} · {notice}", describe_focus(app.focus)),
        None => format!("focus: {}", describe_focus(app.focus)),
    };
    frame.render_widget(Paragraph::new(status), rows[4]);

    if app.top() == Screen::Crash {
        let area = frame.area();
        frame.render_widget(Clear, area);
        frame.render_widget(
            Paragraph::new(app.crash_text.as_str())
                .wrap(Wrap { trim: false })
                .block(Block::bordered().title(" ⚠ last crash (Ctrl+T) · Esc or q closes ")),
            area,
        );
    }
    if app.top() == Screen::Help {
        let area = frame.area();
        frame.render_widget(Clear, area);
        frame.render_widget(
            Paragraph::new(HELP_TEXT)
                .block(Block::bordered().title(" ? · help — keys, the amc grammar, series, uxn ")),
            area,
        );
    }
}

fn describe_focus(focus: Focus) -> String {
    match focus {
        Focus::Amc => "amc bar".to_string(),
        Focus::Panel(id) => PANELS
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| id.to_string()),
    }
}

/// The Select's text for one device: a monitor (a loopback of this node's own playback) is marked `⟲ … (what this
/// node plays)`, as the Python Source panel and `docs/TUI_GUIDE.md` say, so it is never mistaken for the room.
fn device_label(id: &str) -> String {
    if gk_capture::is_monitor_id(id) {
        format!("⟲ {id} (what this node plays)")
    } else {
        id.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;

    fn screen_text(app: &App) -> String {
        // 32 rows: the panels plus the amc bar and the run log, with the Run panel's options, series and Script lines.
        let mut term = Terminal::new(TestBackend::new(90, 32)).expect("test terminal");
        term.draw(|f| draw(f, app)).expect("draw");
        let buf = term.backend().buffer().clone();
        buf.content().iter().map(|c| c.symbol()).collect()
    }

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    /// Old Terminal.app: 80x24 must show the whole frame, and a window shrunk to almost nothing must not panic.
    #[test]
    fn every_panel_draws_at_80x24_and_survives_a_tiny_window() {
        let mut app = App::new();
        for (id, _) in PANELS {
            app.focus = Focus::Panel(*id);
            for (w, h) in [(80, 24), (20, 5), (1, 1)] {
                let mut term = Terminal::new(TestBackend::new(w, h)).expect("test terminal");
                term.draw(|f| draw(f, &app)).expect("draw");
                if w == 80 {
                    let buf = term.backend().buffer().clone();
                    let text: String = buf.content().iter().map(|c| c.symbol()).collect();
                    assert!(text.contains("amc (Ctrl+E)"), "panel {id}: no amc bar");
                }
            }
        }
    }

    #[test]
    fn main_screen_lists_the_panels_and_the_amc_bar() {
        let app = App::new();
        let text = screen_text(&app);
        assert!(text.contains("Ctrl+1  source"));
        assert!(text.contains("Ctrl+o  outputs"), "outputs panel drawn");
        assert!(text.contains("amc (Ctrl+E)"));
        assert!(!text.contains("KEYS"), "help is closed on the main screen");
    }

    #[test]
    fn the_source_panel_line_shows_the_typed_source_its_status_and_source_b() {
        let mut app = App::new();
        for _ in 0..3 {
            app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        }
        app.handle_key(key(KeyCode::Char('x'), KeyModifiers::NONE));
        app.handle_key(key(KeyCode::Enter, KeyModifiers::NONE));
        let screen = screen_text(&app);
        assert!(screen.contains("Ctrl+1  source"));
        assert!(screen.contains("B x"));
        assert!(screen.contains("Source B: file not found — x"));
    }

    #[test]
    fn the_source_panel_draws_the_record_device_select_with_its_value() {
        // Python `SourcePanel` shows the capture Select under the source line; its value follows the picker.
        let mut app = App::new();
        assert!(
            screen_text(&app).contains("Record device   [auto (default input)]"),
            "the Select is drawn on the default auto"
        );
        app.record_devices = || vec!["mic-a".to_string()];
        app.focus = Focus::Panel('1');
        app.source_stop = SourceStop::RecordDevice;
        app.refresh_record_devices();
        app.settle_record_devices();
        app.handle_key(key(KeyCode::Down, KeyModifiers::NONE));
        app.settle_record_devices();
        let screen = screen_text(&app);
        assert!(
            screen.contains("Record device ▾ [mic-a]"),
            "value and focus mark drawn"
        );
    }

    #[test]
    fn a_monitor_is_marked_as_what_this_node_plays() {
        let mut app = App::new();
        app.record_devices = || {
            vec![
                "mic-a".to_string(),
                "alsa_output.pci.analog-stereo.monitor".to_string(),
            ]
        };
        app.focus = Focus::Panel('1');
        app.source_stop = SourceStop::RecordButton;
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        app.settle_record_devices();
        let screen = screen_text(&app);
        assert!(
            screen.contains("⟲ alsa_output.pci.analog-stereo.monitor (what this node plays)"),
            "the monitor is marked in the open list"
        );
        assert!(screen.contains("  mic-a"), "the room mic is not marked");
        assert!(!screen.contains("⟲ mic-a"), "the room mic is not marked");
    }

    #[test]
    fn the_open_record_device_picker_lists_auto_and_the_cached_devices() {
        // Python `Select` lists its options when focused; the list comes from the cache, not from a draw.
        let mut app = App::new();
        app.record_devices = || vec!["mic-a".to_string(), "monitor-b".to_string()];
        app.focus = Focus::Panel('1');
        app.source_stop = SourceStop::RecordButton;
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        app.settle_record_devices();
        let screen = screen_text(&app);
        assert!(
            screen.contains("› auto (default input)"),
            "auto is chosen on open"
        );
        assert!(screen.contains("  mic-a"), "listed device drawn");
        assert!(screen.contains("  monitor-b"), "second listed device drawn");
        app.handle_key(key(KeyCode::Down, KeyModifiers::NONE));
        app.settle_record_devices();
        let screen = screen_text(&app);
        assert!(
            screen.contains("› mic-a"),
            "the chosen device carries the mark"
        );
    }

    #[test]
    fn the_run_panel_line_shows_the_gate_and_the_last_log_line() {
        let mut app = App::new();
        assert!(screen_text(&app).contains("Run grind — load a source first"));
        app.handle_key(key(KeyCode::Char('r'), KeyModifiers::CONTROL));
        assert!(screen_text(&app).contains("Ctrl+5  run"));
        assert!(app.run.log[0].starts_with("Cannot run: "));
    }

    #[test]
    fn the_run_options_line_shows_each_checkbox_state() {
        // Python `RunPanel` checkboxes: WAV, Verbose, Self-feed, Low-mem, all off until toggled.
        let mut app = App::new();
        assert!(screen_text(&app).contains("[ ] WAV  [ ] Verbose  [ ] Self-feed  [ ] Low-mem"));
        app.run_options = [true, false, true, false];
        assert!(screen_text(&app).contains("[x] WAV  [ ] Verbose  [x] Self-feed  [ ] Low-mem"));
    }

    #[test]
    fn the_series_input_is_drawn_with_its_hint_value_and_focus_mark() {
        // Python `RunPanel`: the `series_label` hint and the `series_spec` Input, under the render options.
        let mut app = App::new();
        assert!(
            screen_text(&app).contains("Series (optional) · l [/2,/3]"),
            "hint drawn"
        );
        assert!(
            screen_text(&app).contains("  [ ]"),
            "blank series, unfocused"
        );
        app.series_text = "l [/2,/3]".into();
        app.run_cursor = 4;
        let screen = screen_text(&app);
        assert!(
            screen.contains("› [l [/2,/3]]"),
            "value and focus mark drawn"
        );
    }

    #[test]
    fn the_recipe_row_above_the_amc_bar_tracks_the_session() {
        // Python `test_recipe_line_tracks_the_state`: the recipe is what Run will render, and a panel edit repaints it.
        let mut app = App::new();
        app.mixer.mode = "poly".into();
        app.mixer.streams_spec = "4;3".into();
        app.params.sample_length_ms = 300;
        let screen = screen_text(&app);
        assert!(screen.contains("amc m poly l 300"), "recipe drawn");
        assert!(screen.contains("pr 4;3"), "streams in the recipe");
        assert!(!screen.contains(" c "), "no band yet");
        app.tracks.add_track();
        assert!(
            screen_text(&app).contains(" c "),
            "a panel edit repaints the recipe"
        );
    }

    #[test]
    fn the_bands_table_lists_each_track_and_marks_the_cursor() {
        // Python `TracksPanel` DataTable (`cursor_type="row"`): a header and one row per track, the cursor row marked.
        // The model always keeps one band (`set_tracks` refills an empty list), so the table is always drawn.
        let mut app = App::new();
        assert!(
            screen_text(&app).contains("low Hz  high Hz  src"),
            "header drawn on the default band"
        );
        app.tracks.add_track();
        app.tracks.add_track();
        app.tracks.move_cursor(1);
        let screen = screen_text(&app);
        assert!(screen.contains("low Hz  high Hz  src"), "header drawn");
        assert!(screen.contains("> "), "cursor row marked");
        let cursor_row = app.tracks.row(1);
        let drawn = format!("> {:>3}", cursor_row[0]);
        assert!(screen.contains(&drawn), "row 2 is the marked one: {drawn}");
    }

    #[test]
    fn the_params_panel_draws_its_seven_inputs_with_the_cursor_and_status() {
        // Python `ParamsPanel` Grid: a label and an Input per field; the focused Input shows the cursor and the
        // sample-length line carries the resolved value or the refusal.
        let mut app = App::new();
        let screen = screen_text(&app);
        for label in PARAMS_LABELS {
            assert!(screen.contains(&format!("{label} = ")), "{label} drawn");
        }
        assert!(
            screen.contains("> Speed (0.1-10) = 1.0"),
            "the focused input marked"
        );
        assert!(
            screen.contains("  Window divider (1-10) = 2"),
            "others unmarked"
        );
        app.handle_key(key(KeyCode::Char('2'), KeyModifiers::CONTROL));
        assert!(
            screen_text(&app).contains("> Speed (0.1-10) = 1.0"),
            "Ctrl+2 reaches the panel"
        );
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        assert!(
            screen_text(&app).contains("> Sample speed (0.1-10) = 1.0"),
            "Tab moves the cursor"
        );
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        app.params_status = Some("applied".into());
        let screen = screen_text(&app);
        assert!(
            screen.contains("> Sample length (ms) · /2 /3 *2 = 0  applied"),
            "status on the sample-length line"
        );
    }

    #[test]
    fn the_uxn_panel_draws_its_controls_with_the_cursor_and_rom_status() {
        let mut app = App::new();
        // F2..F8 are panels 1..6 then outputs: F7 is the Uxn panel (Ctrl+6 in Python).
        app.handle_key(key(KeyCode::F(7), KeyModifiers::NONE));
        let screen = screen_text(&app);
        for want in [
            "> ROM   []     Ticks [8]",
            "  [ ] Drive from ROM     [ ] Closed-loop",
            "  [ Preview plan (no render) ]   ✓ paramgen.rom",
        ] {
            assert!(screen.contains(want), "missing {want:?} in the Uxn panel");
        }
        app.handle_key(key(KeyCode::Tab, KeyModifiers::NONE));
        assert!(
            screen_text(&app).contains("  ROM   []   > Ticks [8]"),
            "Tab moves the cursor to the ticks field"
        );
        app.uxn_rom_text = "nope.rom".into();
        assert!(
            screen_text(&app).contains("⚠ ROM not found: nope.rom"),
            "the status warns on a missing ROM"
        );
    }

    #[test]
    fn scripted_amc_typing_shows_in_the_bar_and_help_overlays_the_screen() {
        let mut app = App::new();
        app.handle_key(key(KeyCode::Char('e'), KeyModifiers::CONTROL));
        for c in "m q".chars() {
            app.handle_key(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        assert!(screen_text(&app).contains("m q"));
        app.handle_key(key(KeyCode::F(1), KeyModifiers::NONE));
        let help = screen_text(&app);
        assert!(
            help.contains("grainneukeln TUI"),
            "help text drawn over the main screen"
        );
    }

    #[test]
    fn the_uxn_log_shows_its_tail_under_the_panels() {
        // The model keeps the whole plan; the screen shows the last lines that fit (Python's RichLog keeps them all).
        let mut app = App::new();
        app.uxn_plan = (0..40).map(|i| format!("[{i:2}] tick line")).collect();
        let text = screen_text(&app);
        assert!(text.contains(" uxn log "), "the log block is drawn");
        assert!(
            text.contains("[39] tick line"),
            "the newest line is on screen"
        );
        assert!(
            !text.contains("[ 0] tick line"),
            "the oldest lines scroll off the bottom"
        );
    }
}
