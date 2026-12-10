# grainneukeln — a rhythm hallucinator

Give it audio you already have (a song, a field recording, a voice memo) and it rebuilds it into new
audio. It slices the sound into tiny **grains** lined up to the beat, then stitches them back together
in a shuffled, re-filtered order. The result keeps the source's pulse and texture and becomes something
new. That is **granular resynthesis**, driven by the source's own rhythm.

Two runs with the same settings give two different tracks (grain picks are random), and both stay locked
to the groove. Renders are **16-bit WAV and 320 kbps MP3** with the same name. The MP3 is stereo: a render with more than two channels is downmixed the way ffmpeg does it (centre and surround at -3 dB, LFE dropped, the matrix normalised so it does not clip) and the WAV keeps every channel. There is no `--mp3` or `--wav` flag: `amc --mp3` is rejected. The only
hidden switch is `--mp3-only` (TUI-internal, not in `gk --help`): it writes just the MP3 and is not meant for typing.

It is one self-contained program, `gk` (`gk.exe` on Windows), written in Rust. Nothing else has to be
installed for the core path: no Python, no ffmpeg, no runtime.

## Why "rhythm hallucinator"?

Beat detection never *asks* whether the audio is rhythmic. It fits a pulse to whatever it finds, with a
default tempo near 120 BPM in mind. Feed it white noise and it hears a confident grid and grinds to it.
Feed it a real click track and it locks to the real tempo. It never says "no rhythm". That is the
instrument, not a bug. A source with fewer than 4 detected beats gets an even 500 ms grid, so noise and
silence still grind.

## A small language

gk is becoming a minimal rhythmic scripting language. A script is a few statements, one per line or
separated by `|`, each of the form `operator arguments` (for example `grid 2 | pick random | backwards 0.2`).
The script turns one source into one edit list: each grain's output time, its read position in the
source, whether it plays backwards and its speed. The design is in [docs/language.md](docs/language.md).

Status: early. `gk -e 'SCRIPT' SOURCE OUT.wav` and `gk run FILE SOURCE OUT.wav` run the operators marked
"written in gk-lang" (see the document); the modes in [Command line](#command-line) keep working unchanged.
Still planned: every mode emitting the same edit list with unchanged audio; `pick onset` and the rest of
the operator table; then the terminal UI, the Telegram bot and the command line reworked around the language.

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

## Command line

```bash
gk <audio file, or "artist - track" search> <output dir> [amc params]
```

```bash
gk song.mp3 output amc                         # default automix (raw grains, fast path)
gk song.mp3 output amc l /2 ss 1.2 s 0.9       # half-length grains, faster grains, slower mix
gk mono.wav output amc c 1,250;10000,15000 w 6 # two bands; needs a MONO source (a stereo file exits 2 for now)
gk song.mp3 output amc seed 42 l /2            # same seed and params give the same bytes
gk song.mp3 output amc l [/2,/3,/4]            # a sweep: one file per grain length
# a single render writes <stem>_rw.wav into the output dir: give each render its own dir, or the next replaces it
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
| `.github/` | CI on Linux, Windows and macOS, and the release bundles |

Build and test with `tools/gate.sh fast` (format, lint with `-D warnings`, tests). `tools/gate.sh full` also
checks every delivery target.

## License

grainneukeln's own code is dedicated to the public domain under [CC0 1.0](LICENSE). Bundled third-party
components keep their own licences; `THIRD-PARTY-NOTICES.txt` lists them (LAME is LGPL-3.0, symphonia is MPL-2.0).
Release archives contain `LICENSE` and `THIRD-PARTY-NOTICES.txt`.

## Contributing

Pull requests are welcome.
