# gk: turn any audio into a new rhythm

gk takes a piece of audio you already have — a song, a field recording, a voice memo — finds its beat
(or invents one), cuts it into tiny pieces called **grains**, and stitches them back together into a
new track that keeps the original's pulse. You steer the result with a short scripting language, or
from a terminal UI if you prefer buttons.

It is one program with no runtime, no Python and no ffmpeg: download it, run it.

```bash
gk -e 'grid 2 | pick random' song.mp3 out.wav     # a first take, in one line
```

(`song.mp3` is your file; put your own name in its place. The run writes `out.wav` and `out.mp3`.)

## Install

Download the archive for your machine from the
[Releases page](https://github.com/genaforvena/grainneukeln/releases) (use the newest release).
Each archive holds one program, `gk`:

| your machine | archive |
|---|---|
| Windows | `grainneukeln-windows-x64.zip` |
| Linux (64-bit PC) | `grainneukeln-linux-x64.tar.gz` |
| Linux (64-bit ARM) | `grainneukeln-linux-arm64.tar.gz` |
| Mac with Apple silicon (M1 and later) | `grainneukeln-macos-arm64.tar.gz` |
| Mac with an Intel processor, macOS 10.13 or later | `grainneukeln-macos-x64.tar.gz` |

macOS, in Terminal, in the folder you downloaded to (`xattr` removes the "unidentified developer" block):

```bash
tar xzf grainneukeln-macos-arm64.tar.gz
xattr -dr com.apple.quarantine grainneukeln-macos-arm64
cd grainneukeln-macos-arm64
chmod +x gk
./gk -e 'grid 2 | pick random' song.mp3 out.wav
```

On Linux do the same without the `xattr` line. On Windows, unzip and run `gk.exe` in a terminal
(PowerShell or cmd).

Build from source instead: `cargo build --release -p gk-cli` writes `target/release/gk`.

## First take

A **script** is a few statements, one per line or joined by `|`, each an operator and its arguments.
You can pass it inline with `-e`:

```bash
gk -e 'slice /2 | grid 2 | pick random | backwards 0.2' song.mp3 out.wav
```

or save it as a file (`tresillo.gk`) and run it with `gk run FILE SOURCE OUT`:

```
# a tresillo with a few reversed grains
seed 7
slice /8
grid 1
pat tresillo
backwards 0.3
```

```bash
gk run tresillo.gk song.mp3 out.wav
```

Every run writes two files: a 16-bit WAV and an MP3 with the same name (320 kbps at 44.1 kHz; a lower
sample rate gets the MP3 format's highest rate for that rate, so a 22.05 kHz source renders at
160 kbps). If OUT is an existing folder you get `out.wav` and `out.mp3` inside it; if OUT is a name
ending in `.wav` or `.mp3`, the other file gets the same name with the other extension; any other name
gets both extensions. A missing output folder is created.

The same script on the same source always gives the same bytes: with no `seed` statement it uses seed 0.
For a different take each time, write a different seed: `seed 7 | grid 2 | pick random`.

`gk repl SOURCE OUTDIR` is the same loop in the terminal: type one script per line, and each render is
written as the next free `OUTDIR/001.wav`, `002.wav`, … (`:q` quits; `gk repl --play` also plays each
take). `gk -e -` and `gk run - SOURCE OUT` read the script from standard input.

## The language in one screen

Statements fall into four kinds, and they run left to right:

- **Settings** (`seed`, `slice`) affect the statements after them. Write `slice` *before* the placement
  it should shape: a `slice` after `grid` changes nothing (gk prints a note saying so).
- **Placements** put grains on the timeline: `grid`, `euclid`, `pat`, `poly`. Each replaces whatever
  was placed before.
- **Transforms** change each grain after it is placed: `pick`, `backwards`, `mirror`, `speed`, `snap`,
  `mute`, `mix`, `band`.
- **Whole mix**: `stretch` moves every grain's start, so the whole take gets slower or faster.

| operator | what it does | example |
|---|---|---|
| `grid N` | one grain at the start of each N-beat window (default 2); `grid N fill` packs several grains into each window | `grid 2`, `slice /3 \| grid 1 fill` |
| `slice LEN [env PCT]` | length of the grains that follow (`/2` = half a beat, `250` = 250 ms) and their edge taper in % | `slice /2`, `slice 250 env 0` |
| `euclid K N` | K hits spread evenly over N slots per beat | `euclid 3 8` |
| `pat NAME` | hits on a named or written rhythm | `pat tresillo`, `pat x..x..x.`, `pat +2,2,2,3` |
| `poly A against B` | streams at different rates, merged | `poly 4 against 3` |
| `pick random` | read each grain from a random place in the source | `pick random` |
| `pick onset` | read each grain from the next attack after its own place | `pick onset` |
| `backwards [P]` | play each grain backwards (probability P, default all) | `backwards 0.2` |
| `mirror` | reverse the order of the hits | `mirror` |
| `mute K,K` | remove the grains that start on the listed beats of each window | `mute 1` |
| `mix "SCRIPT"` | add another script's grains to this one | `mix "pat bembe"` |
| `speed R` | speed of every grain, pitch kept (`ss R` is the old name, still accepted) | `speed 0.9` |
| `snap` | stretch each grain so it fills its slot | `snap` |
| `stretch R` | whole-mix speed: `0.5` is half speed, the output grows to fit | `stretch 0.5` |
| `band LOW HIGH` | keep only frequencies between LOW and HIGH Hz; `band raw` turns it off | `band 300 4000` |

`backwards` reverses the **sound**; `mirror` reverses the **order of the hits**. To hear the same
rhythm with every grain backwards, write a bare `backwards`.

The pattern library (`tresillo`, `bembe`, aksak meters and more) is printed by
`gk song.mp3 out/ amc m q pat list`, so you can copy a name into a `pat`.

The full reference — every argument, its limits and its exact behaviour — is
[docs/language.md](docs/language.md).

## When something is wrong

A bad statement is dropped with a note and the rest still runs:

```text
note: 'eucld 3 8' (statement 1): unknown operator 'eucld' (dropped); did you mean 'euclid'?
```

A run stops with exit code 2 and writes nothing when the source cannot be read, the script places no
grains, the source is too short for a beat grid, or the script has an unknown flag. It stops with exit
code 3 when the output cannot be written; that message starts with `UNKNOWN:` — check the path.

## The terminal UI

```bash
gk                                    # no arguments: opens the UI, pick the source inside it
gk song.mp3 out/ --tui                # preload a source and an output folder
```

`q`, `Ctrl+Q` or `Ctrl+C` quits; `F1` lists the keys. The UI reaches everything the command line
reaches:

- **Source** (`Ctrl+1`): a file, an `artist - track` search, or the microphone.
- **Params, Mixer, Bands** (`Ctrl+2/3/4`): the settings as controls, live.
- **Run** (`Ctrl+5`): the Script line takes a gk script (blank uses the panel settings), plus progress
  and the run log.
- **Uxn ROM control** (`Ctrl+6`): drive the settings from a Uxn sequencer ROM.
- **Outputs** (`Ctrl+O`): the renders so far, newest first, with play and seek.

## The same instrument in a browser

A WebAssembly build of gk runs on GitHub Pages: load a local audio or video file, write a script, and
render in the tab, with no install. See [web/README.md](web/README.md) for what the page does and its
limits.

## Good to know

**It hears a beat in anything.** gk does not ask whether your audio is rhythmic; it fits a pulse to
whatever it finds, aiming for about 120 BPM when nothing better exists. A field recording, room hum or
noise gets a confident grid and grinds fine; a source with fewer than 4 detected beats falls back to an
even 500 ms grid. Real rhythms are followed accurately. That is the instrument, not a bug: beatless
material is a use case, not a failure.

**You can drive picture with it.** `--dump-grains cuts.txt` writes where every grain came from, so a
video can be cut with the same timing as the sound.

**Optional tools** add playback and recording; gk runs without them. Playing a render uses `ffplay`,
`paplay` or `aplay` (Linux) or the built-in output (macOS, Windows). Recording uses `ffmpeg`,
`pw-record`, `parecord` or `arecord` (Linux) or `ffmpeg` (macOS). YouTube links and `artist - track`
searches are fetched by gk itself, though YouTube refuses some videos.

## More

| doc | what is in it |
|---|---|
| [docs/language.md](docs/language.md) | the language: every operator, syntax, errors, and how the old amc settings map to scripts |
| [docs/HOW_IT_WORKS.md](docs/HOW_IT_WORKS.md) | the pipeline, the rhythm character, and performance |
| [docs/PARAMETERS.md](docs/PARAMETERS.md) | every `amc` setting and the mode matrix |
| [docs/TUI_GUIDE.md](docs/TUI_GUIDE.md) | the terminal UI, key by key |
| [docs/COMMANDS.md](docs/COMMANDS.md) | the cutter, the live microphone, the phone remote (pult), Uxn control, YouTube, and every flag |
| [web/README.md](web/README.md) | the browser build |
| [docs/MAC_TEST.md](docs/MAC_TEST.md) | a manual check for a release on an old Mac |

The Telegram bot [@grainneukeln_bot](https://t.me/grainneukeln_bot) does all of this for you from a
phone chat: send it audio, a video or a YouTube link and pick a style. The bot is a separate project.

## The repository

| path | what it is |
|---|---|
| `crates/` | the Rust workspace; `gk-cli` builds the `gk` program |
| `tests/reference/` | golden data and tolerances the output is judged against |
| `tools/`, `checks/` | the quality gate: `tools/gate.sh fast`, `tools/gate.sh full` |
| `web/` | the browser build |
| `docs/` | the user guides |

`tools/gate.sh fast` runs formatting, linting and all tests; `full` also checks every release target.

## License

grainneukeln's own code is dedicated to the public domain under [CC0 1.0](LICENSE). Bundled
third-party components keep their own licences (LAME is LGPL-3.0, symphonia is MPL-2.0);
`THIRD-PARTY-NOTICES.txt` lists them, and release archives include both files.

Pull requests are welcome.
