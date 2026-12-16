# gk: a rhythmic scripting language

gk is a rhythmic scripting language. A script takes one audio file you already have (a song, a field recording, a voice memo) and rebuilds it into new audio, with each grain lined up to the source's beat. The same script on the same source with the same `seed` always gives the same bytes. Nothing else has to be installed for the core path: no Python, no ffmpeg, no runtime.

It is one self-contained program, `gk` (`gk.exe` on Windows), written in Rust.

A script is a few statements, one per line or separated by `|`,
each `operator arguments`. It turns one source into one edit list (each grain's output time, its read position
in the source, whether it plays backwards, its speed), and the same script on the same source with the same
`seed` always gives the same bytes. A script with no `seed` statement uses seed 0, so it repeats exactly on every run
(checked: two runs of `gk -e 'grid 2 | pick random'` are byte-identical). For a different take, write the seed in the
script: `seed 7 | grid 2 | pick random`. The script form has no `--seed` flag (it is rejected there, before or after
`-e`); `--dump-grains PATH` goes after `OUT.wav`.

The examples read a source file named `song.mp3`: put your own audio file there (or use its name in place of
`song.mp3`), or the run stops with `cannot read source song.mp3`.

One line:

```bash
gk -e 'slice /2 | grid 2 | pick random | backwards 0.2' song.mp3 out.wav
```

A file (`tresillo.gk`), run with `gk run FILE SOURCE OUT.wav`:

```
# a tresillo with a few reversed grains
seed 7
grid 1
pat tresillo
slice /8
backwards 0.3
```

```bash
gk run tresillo.gk song.mp3 out.wav
```

`gk repl SOURCE OUTDIR` reads one script per line over one source and writes the next free `OUTDIR/NNN.wav` (a reopened folder keeps its earlier takes; a missing OUTDIR is created); a bad line prints its note and the session goes on, `:q` leaves. `gk repl --play SOURCE OUTDIR` (a terminal) also auditions each render through the platform player, replacing the previous preview; `:stop` silences it. `gk -e -` and `gk run - SOURCE OUT.wav` read the script from stdin.

The TUI's Run panel has the same entry points: its Script line (Tab past the series input) runs a script over the loaded source into the output folder, through the same evaluator as `gk -e`, and the Run log shows every dropped statement and render error. A blank Script line keeps the amc line's route.

`gk -e` and `gk run` write `out.wav` (16-bit) and `out.mp3` (320 kbps, same stem). An OUT that is
an existing directory gets `out.wav` and `out.mp3` inside it; any other OUT is a WAV name whose
extension is replaced, so `out.mp3` also writes `out.wav` and `out.mp3`. Add
`--dump-grains cuts.txt` to get the edit list as text (`place_ms source_ms reversed`, one line per grain).

### Operators

| operator | what it does | example | status |
|----------|--------------|---------|--------|
| `grid N` | one window per N beats, a grain at each window's start (default 2) | `grid 2` | works (constant tempo) |
| `grid N fill` | tile each window with short grains, keeping the slots covered through speed and stretch changes | `slice /3 \| grid 1 fill` | works |
| `slice LEN [env PCT]` | grain length and edge taper for the grains after it | `slice /2`, `slice 250 env 0` | works |
| `pick random` | source position of each grain, uniform over the source | `pick random` | works |
| `pick onset` | the first sharp attack at or after each grain's own time | `pick onset` | works |
| `euclid K N` | K hits on N slots per window | `euclid 3 8` | works |
| `pat NAME` / `pat SLOTS` / `pat +g,g` | hits on a named or explicit cycle | `pat tresillo`, `pat +2,2,2,3` | works (`cyc`, `rot` and `acc` work) |
| `poly A against B` | streams at different rates, merged | `poly 4 against 3` | works |
| `mute K,K` | drop the grains that start exactly on the listed 1-based beats of each window (a window shorter than K beats has no beat K) | `mute 1` | works |
| `backwards [P]` | reverse each grain's sound with probability P (default 1) | `backwards 0.2` | works |
| `mirror` | reverse the order of the hits in time | `mirror` | works |
| `mix "SCRIPT"` | merge another script's hits into this list | `mix "pat bembe"` | works (no per-layer gain yet) |
| `ss R` | speed of every grain, pitch kept | `ss 0.9` | works |
| `snap` | stretch each grain to its slot | `snap` | works |
| `stretch R` | speed of the whole mix (`R < 1` slower; the output grows to fit the moved grains) | `stretch 0.5` | works |
| `band LOW HIGH` | band-pass every grain (Hz), as amc's `c`; `band raw` turns it off | `band 200 3000` | works |

Not in the language yet: `layer`, a second source, `lib` (the library mixer, still a mode), output format
names, live editing. The full design and open questions are in [docs/language.md](docs/language.md).

### Errors

A bad statement does not stop the script. It is dropped with a note and the rest runs:

```text
note: 'eucld 3 8' (statement 3): unknown operator 'eucld' (dropped); did you mean 'euclid'?
```

A bad argument to an operator (`backwards 2`, `ss 0`, `mirror 3`) is dropped the same way, and the list
stays as it was. Things that end the run with exit code 2 and no file: a source that cannot be read; a script that places no grains (`the script placed no grains: add a placement (grid, euclid, pat, poly, ...)`); a source with no beat grid, such as a file under 1 s (`no beat was found in a 0.2 s source; nothing written`); and an unknown `--flag` in the script form (`unknown flag --bogus`), which is never taken as an output name.
An empty or comment-only script says so instead: `the script is empty: add a placement (grid, euclid, pat, poly, ...)`.
A file that cannot be written (missing folder, no permission, or a path that is a directory) ends the run with exit code 3 and no file, and the message starts with `UNKNOWN:` (for example `UNKNOWN: cannot write /no/such/dir/o.wav: the directory /no/such/dir could not be created: permission denied`). That prefix is not a crash: check the path and run again.

## Why "rhythm hallucinator"?

Give it audio you already have (a song, a field recording, a voice memo) and it rebuilds it into new
audio. It slices the sound into tiny **grains** lined up to the beat, then stitches them back together
in a shuffled, re-filtered order. The result keeps the source's pulse and texture and becomes something
new. That is **granular resynthesis**, driven by the source's own rhythm.

Beat detection never *asks* whether the audio is rhythmic. It fits a pulse to whatever it finds, with a
default tempo near 120 BPM in mind. Feed it white noise and it hears a confident grid and grinds to it.
Feed it a real click track and it locks to the real tempo. It never says "no rhythm". That is the
instrument, not a bug. A source with fewer than 4 detected beats gets an even 500 ms grid, so noise and
silence still grind.

## Shorthand: amc commands

Two `amc` runs with the same settings give two different tracks (grain picks are random; a script is fixed by its `seed`, see below), and both stay locked
to the groove. Renders are **16-bit WAV and 320 kbps MP3** with the same name. The MP3 is stereo: a render with more than two channels is downmixed the way ffmpeg does it (centre and surround at -3 dB, LFE dropped, the matrix normalised so it does not clip) and the WAV keeps every channel. There is no `--mp3` or `--wav` flag: `amc --mp3` is rejected. The only
hidden switch is `--mp3-only` (TUI-internal, not in `gk --help`): it writes just the MP3 and is not meant for typing.

The older `amc` command line (below) keeps working unchanged. Each `amc` setting is a short form of a
script: `l` is `slice`, `w` is `grid`, `m q pat NAME` is `grid 1 | pat NAME`, `s` is `stretch`. The mapping is
in [docs/language.md](docs/language.md) (Existing modes as scripts). It is a sketch: an `amc` render and its
script are not byte-identical yet (checked: `gk --seed 7 song amc l /2` and the script
`seed 7 | grid 2 | slice /2 | pick random` give different files). Making them identical is the next step.

Status: `gk -e` and `gk run` are the language; `amc` stays the reference until the modes emit the same edit list.

## Install

Download the archive for your machine from the Releases page of
[genaforvena/grainneukeln](https://github.com/genaforvena/grainneukeln/releases). Each archive holds one
program, `gk`:

| machine | archive |
|---------|---------|
| Intel Mac, macOS 10.13 or newer | `grainneukeln-macos-x64.tar.gz` |
| Apple Silicon Mac, macOS 11 or newer | `grainneukeln-macos-arm64.tar.gz` |
| Linux x86_64 / arm64 | `grainneukeln-linux-x64.tar.gz` / `grainneukeln-linux-arm64.tar.gz` |
| Windows x86_64 | `grainneukeln-windows-x64.zip` |

macOS, in Terminal, in the folder with the download (`xattr` removes the "unidentified developer" block):

```bash
tar xzf grainneukeln-macos-x64.tar.gz
xattr -dr com.apple.quarantine grainneukeln-macos-x64
cd grainneukeln-macos-x64
chmod +x gk
./gk
```

Linux: the same without the `xattr` line. Windows: unzip, then run `gk.exe` in a terminal.

Running `gk` with no arguments opens the terminal UI. Running it with arguments does the command-line render.

Build from source: `cargo build --release -p gk-cli` produces `target/release/gk`.

## Terminal UI

```bash
gk                                   # the TUI; pick the source inside it
gk song.mp3 out/ --tui               # preload a source, render into out/
gk "Aphex Twin - Rhubarb" out/ --tui --seed 42
```

Quit with `q`, `Ctrl+Q` or `Ctrl+C`. `F1` shows the keys. The TUI reaches everything the command line
reaches. The `amc` line is a first-class input (command bar, `Ctrl+E`), and the live recipe above Run is
exactly what Run will render.

- **Source** (`Ctrl+1`): file, `artist - track` search, or the mic (**● REC**, or `Ctrl+G`).
- **Params / Mixer / Bands** (`Ctrl+2/3/4`): every `amc` knob, live.
- **Run** (`Ctrl+5`): WAV on or off, verbose, self-feed, low memory, the series sweep, progress and log.
- **Uxn ROM control** (`Ctrl+6`): drive the params from a Uxn sequencer ROM, with a dry-run Preview.
- **Outputs** (`Ctrl+O`): renders newest first, with play, pause and seek.

The session is checkpointed before every grind, so a crash loses only the render. `Ctrl+T` shows the
recipe that failed.

### amc examples

```bash
gk <audio file, or "artist - track" search> <output dir> [amc params]
```

```bash
gk song.mp3 output amc                         # default automix (raw grains, fast path)
gk song.mp3 output amc l /2 ss 1.2 s 0.9       # half-length grains, faster grains, slower mix
gk mono.wav output amc c 1,250;10000,15000 w 6 # two bands; needs a MONO source (a stereo file exits 2 for now)
gk song.mp3 output amc seed 42 l /2            # same seed and params give the same bytes
gk song.mp3 output amc l [/2,/3,/4]            # a sweep: one file per grain length
# a single render writes <stem>_rw.wav into the output dir whatever the mode (m q, m poly, m lib too):
#   give each render its own dir, or the next replaces it
# a sweep writes grain_cut<ms>_<label>_<YYYYMMDD-HHMMSS>.wav per value, with a new time stamp every run
#   (e.g. grain_cut273_l_2_20261210-023630.wav): the same seed gives the same audio in new files, so the dir fills up
gk --help                                      # every flag
```

`amc` params, in short:

| param | meaning | example |
|-------|---------|---------|
| `l`  | grain length; `/N` and `*N` scale the beat-derived default, a bare number is milliseconds | `l /2`, `l 250` |
| `s`  | whole-mix speed (pitch kept) | `s 0.8` |
| `ss` | per-grain speed (pitch kept) | `ss 1.2` |
| `c`  | band-pass bands `low,high;low,high` (omit for the raw fast path) | `c 0,250;250,15000` |
| `w`  | window divider | `w 4` |
| `m`  | mode: `rw` (default), `q`, `poly`, `lib` | `m q pat bembe` |
| `seed` | RNG seed | `seed 42` |

Other keys include `env` (grain taper), `rv` (reverse), `src2` (a second source), `snap`, `sw`, `ek`/`en`
(euclidean), `pat`/`cyc`/`rot`/`acc` (cyclic patterns), `pr`, `lib`/`lk`, and `[...]` sweeps.
`gk song.mp3 output amc m q pat list` prints the pattern library to the terminal and writes no file (the output path is unused by `pat list`).

Modes: `rw` picks a random beat per grain. `q` fires grains on a euclidean or named pattern. `poly` runs
phasing streams. `lib` clusters grains by features and sequences them by similarity or contrast.

## Cut: the interactive cutter

```bash
gk cut song.mp3 samples        # an interactive session; `help` lists the commands
```

The session plays, cuts and auto-cuts a source by hand (`p`, `f`, `r`, `cut`, `autocut`). `DEST_DIR`
defaults to `samples`. `gk cut --help` prints the usage.

## Live mic as a source

```bash
gk --list-inputs                              # the capture backends and sources this machine has
gk --record 15 output amc l /2               # 15 s off the mic, then grind it
gk --record 15 --record-device <dev> output amc
```

Every take is measured before it is used. A silent or too-short take is reported and refused, and kept on
disk so you can load it by hand. Backends are tried best first: `pw-record`, `parecord`, `ffmpeg`, then
`arecord` last, because raw ALSA is exclusive. Pin one with `--record-backend`.

## Pult: grind from a phone

```bash
gk output/ --pult                   # prints a URL with a token; open it on the phone
gk output/ --pult 9000              # another port
gk output/ --pult --pult-bind 127.0.0.1  # this host only
```

A single page with record, load and grind, and a player for the output. The token is not optional. Every
API route needs it. Pin your own with `$GRAINNEUKELN_PULT_TOKEN`. It is LAN only: there is no TLS and no
rate limiting. Do not port-forward it.

## Optional tools

The program runs on its own. These add playback and recording. Each one is looked up on `PATH`.

| for | macOS | Linux | without it |
|-----|-------|-------|------------|
| playing a render | `ffplay` first if installed; on macOS and Windows the built-in native output (cpal, in-process), then `afplay` (macOS) | `ffplay`, `paplay` or `aplay` | the TUI says no player was found; the file is still on disk |
| recording the mic | `ffmpeg` (AVFoundation) | `pw-record`, `parecord`, `ffmpeg` or `arecord` | recording reports that no capture backend was found |
| YouTube | built in (no external program) | built in (no external program) | a URL that YouTube refuses says so (see below); local files and searches are not affected |

**YouTube URL download works for many videos.** The program downloads the audio itself, with no `yt-dlp` or
`ffmpeg`. Some videos are refused by YouTube (HTTP 403: the video needs a proof-of-origin token, which this
program does not make). The program reports the failure and loads nothing. This is a known limit of this
release and stays an open follow-up. Local files and searches work as before.

## Learn more

| doc | what's in it |
|-----|--------------|
| [docs/language.md](docs/language.md) | the gk language: operators, syntax, errors, and the modes as scripts |
| [docs/PARAMETERS.md](docs/PARAMETERS.md) | every `amc` parameter and the mode matrix |
| [docs/ALGORITHMS.md](docs/ALGORITHMS.md) | how each mode works |
| [docs/HOW_IT_WORKS.md](docs/HOW_IT_WORKS.md) | the pipeline, the rhythm character, and performance |
| [docs/TUI_GUIDE.md](docs/TUI_GUIDE.md) | the TUI walkthrough |
| [docs/MAC_TEST.md](docs/MAC_TEST.md) | the manual macOS check for a release |
| [uxn_ctrl/README.md](uxn_ctrl/README.md) | driving a render sequence from a Uxn ROM (`--uxn-ctrl`) |
| [docs/rust-port.md](docs/rust-port.md) | the port: targets, rules, and what "the same" means |
| [docs/parity-matrix.md](docs/parity-matrix.md) | row by row, what is verified |

## Video

`gk` itself makes sound. To cut picture the same way, ask it where every grain came from:

```bash
gk --seed 7 --dump-grains cuts.txt song.wav output amc m q pat bembe
```

`cuts.txt` has one line per grain. For `m q`, `m poly` and `m lib` it is `place_ms source_ms reversed`: at
`place_ms` in the mix, show the source from `source_ms`. For the default rework it is
`window start_ms length_ms`: the grains play back to back, in window order. If `s` or `ss` change the mix's
length, stretch those times to match it.

The Telegram bot [@grainneukeln_bot](https://t.me/grainneukeln_bot) does this for you: send it a video, or a
YouTube link, pick a style and get the video back cut with the sound. The bot uses ffmpeg and yt-dlp and is not
part of this repository.

---

## Repository layout

| path | what it is |
|------|------------|
| `crates/` | the Rust workspace, one crate per seam (`gk-cli` is the `gk` program) |
| `tests/reference/` | golden data and tolerances the Rust output is judged against |
| `docs/` | user guides, the port plan, the parity matrix |
| `tools/`, `checks/` | the quality gate (`tools/gate.sh fast`, `tools/gate.sh full`) |
| `web/` | the same instrument in a browser tab (wasm; the script language, WAV/MP3/OGG/FLAC/M4A/opus/video in, WAV out): see `web/README.md` |
| `.github/` | CI on Linux, Windows and macOS, and the release bundles |

Build and test with `tools/gate.sh fast` (format, lint with `-D warnings`, tests). `tools/gate.sh full` also
checks every delivery target.

## License

grainneukeln's own code is dedicated to the public domain under [CC0 1.0](LICENSE). Bundled third-party
components keep their own licences; `THIRD-PARTY-NOTICES.txt` lists them (LAME is LGPL-3.0, symphonia is MPL-2.0).
Release archives contain `LICENSE` and `THIRD-PARTY-NOTICES.txt`.

## Contributing

Pull requests are welcome.
