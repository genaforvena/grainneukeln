# gk: turn any audio into a new rhythm

gk takes a piece of audio you already have — a song, a field recording, a voice memo — finds its beat
(or invents one), cuts it into tiny pieces called **grains**, and stitches them back together into a
new track that keeps the original's pulse. You steer the result with a short scripting language,
or in a browser tab.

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
160 kbps). The WAV keeps the source's rate; a source rate the MP3 format lacks (it has 8, 11.025, 12,
16, 22.05, 24, 32, 44.1 and 48 kHz) uses the nearest MP3 rate, tie to the higher one (12.345 kHz -> 12 kHz,
a 4 kHz WAV -> 8 kHz). If OUT is an existing folder you get `out.wav` and `out.mp3` inside it; if OUT is a name
ending in `.wav` or `.mp3` (either case, so `Friend.WAV` writes `Friend.WAV` and `Friend.mp3`), the other
file gets the same name with the other extension; any other name
gets both extensions. A missing output folder is created, and so is a missing folder for a
`--dump-grains` log; a misspelled folder name is therefore created, not reported as an error
(check the `wrote ...` paths if you did not mean to make a folder). `--dump-grains -` writes a file named
`-` in the current folder, not stdout (the `-` stdin placeholder is only for the script argument). An OUT or `--dump-grains` path that names the
source file (including `gk -e 'grid 2' song.mp3 song.wav`, whose `song.mp3` output would replace the
source), a `gk run` script file, or a `--dump-grains` path that names the render's WAV or MP3
output, is refused with exit 2 and nothing is written. An empty SOURCE, OUT, OUTDIR or
`--dump-grains` path is refused with exit 2 before anything runs (`OUT is empty: ...`), never
taken as the current folder; `gk --record` also refuses a duration outside `0 < SECONDS <= 3600`, an empty or missing OUT (e.g. `gk --record -e 'grid 2'`), an empty or missing `--dump-grains` path (a valid one writes the take's grain log after recording), an empty or blank `--record-device`, a missing capture backend or a `--record-device` name this audio server does not offer, or a missing, empty or placement-free script
before opening the microphone or creating the take folder (and before `● Recording`) — including a script that can place nothing (`bogus 3`, `pick random`, an empty `mix ""` layer, `euclid 0 8`), which
would only fail after the take (`the script placed no grains: ...`). A missing OUT name with a trailing separator (`newdir/`) is taken
as that name (`newdir.wav` and `newdir.mp3`), not a new folder with hidden `.wav`/`.mp3` files.
`--` ends options in every form: words after it are paths even when they start with `--`
(`gk -e 'grid 2' -- --song.wav --out.wav`).

The same script on the same source always gives the same bytes: with no `seed` statement it uses seed 0.
For a different take each time, write a different seed: `seed 7 | grid 2 | pick random`.

`gk repl SOURCE OUTDIR` is the same loop in the terminal: type one script per line, and each render is
written as the next free `OUTDIR/001.wav`, `002.wav`, … (a number whose WAV or MP3 path is the
source is skipped, so the script renders as the next free take; `:q` quits, `:stop` silences a `--play`
preview, `:help` lists the commands and `:patterns` lists the built-in pattern names; `gk repl --play`
also plays each take). A line starting
with `:` that is not one of these commands is refused with a note naming the commands, not run as
a script. `gk -e -` and `gk run - SOURCE OUT` read the script from standard input.
A script file, stdin script or REPL line is UTF-8 text and is capped at 16 MiB: `gk run` and
`gk repl` refuse a larger file or line (and an endless device such as `/dev/zero` piped to `-` or
the REPL) with exit 2, so passing a huge media file where the script belongs cannot exhaust
memory (for `gk run` before resolving SOURCE; for `gk repl` no take is written). A script file
must be a regular file: a pipe/FIFO, device or socket is refused before opening with `cannot read
script …: it is not a regular file (a pipe, device or socket), not a script file` instead of
blocking forever on a FIFO with no writer (pipe a script with `-` instead). At most 100 notes are
kept for one run; the rest are
counted in one final `note: N more note(s) not shown: ...` line, so a script of thousands of bad
statements cannot flood stderr. Each note is capped at 8192 bytes (keeping the start and the
diagnosis, with `… [N bytes omitted] …` between), so a note quoting a huge statement or argument
cannot echo it back in full.

SOURCE is a local file when it names an existing path or looks like one (a path prefix such as `./`,
`/` or `~/`, a trailing slash, or any file extension, not only audio). An existing path is read literally, including a name that begins or ends with a space (`" song.wav"`, `"song.wav "`), never trimmed into a different path; only URL and search text is trimmed. A leading `~/` (or a bare
`~`) in SOURCE, OUT, OUTDIR, a script file or `--dump-grains` is expanded to your home folder even
when quoted, so `'~/song.wav'` works like the unquoted shell path (repeated slashes after `~` stay in home); `~user` is not expanded. A path-like source is never
searched on YouTube: if it is missing or not audio, gk stops with `cannot read source …`. A source must be a regular file: a pipe/FIFO, device or socket is refused with `cannot read source …: it is not a regular file (a pipe, device, socket or folder); gk reads audio from regular files` before any open instead of blocking when the decoder reopens it. Other text
is an `artist - track` search. YouTube `http://` or `https://` URLs (`watch?v=`,
`youtu.be/`, `/shorts/`, `/embed/` and `/live/` links) are downloaded directly into `downloads/`
beside the output files (an existing-folder OUT gets `OUT/downloads/`; for `gk repl`, `OUTDIR/downloads/` beside the takes); any other `http://` or `https://` URL is fetched as an audio file there, named from the
URL's last path segment (its stem is capped at 150 UTF-8 bytes before the extension, so long Unicode names still fit the filesystem) or, when that has no audio extension, from the container's magic bytes; if the body's magic names a different container than the URL's audio extension (a `.mp3` link serving FLAC, an ID3v2-tagged FLAC included), the body's format wins and the saved file gets that extension. A
URL that returns a web page, WMA/ASF audio (which gk cannot decode) or unrecognised content stops with `download from HOST failed: …` (an
HTML page is refused even when the URL path has an audio extension). A response body over 512 MiB (by
`Content-Length` or while streaming) is refused with `response is too large` before it is saved, so a
huge link cannot make gk buffer the whole file in memory. Decoding also expands compressed audio to f32
samples in memory (duration × rate × channels × 4 bytes), so a decoded source is separately capped at
2^26 = 67,108,864 interleaved f32 samples (256 MiB, `MAX_SOURCE_SAMPLES`): a source that decodes past it
is refused before its sample vector grows past the cap, with `cannot read source …` naming the sample
count, channels and the 67,108,864-sample limit (exit 2, nothing written). A sample rate above
768,000 Hz (`MAX_SAMPLE_RATE`, the highest standard PCM audio rate) is refused at decode time with
`cannot read source …: the header declares N Hz, above the 768000 Hz (768 kHz) maximum sample rate gk
supports` (exit 2, nothing written): the beat tracker's 8-second tempogram window is `8 s * rate / hop`
frames, so an absurd WAV header rate like 13 MHz hung and a near-u32::MAX rate would exhaust memory.
A local source file larger
than 513 MiB on disk (512 MiB of 64-bit samples at the cap plus 1 MiB of header/tag headroom,
`MAX_SOURCE_BYTES`) is refused from its metadata before the whole-file decoders (`fs::read` for MP3,
Ogg, FLAC, M4A, AAC, WebM and the WAV repair pass) can buffer it, with `cannot read source …: the
source file is too large: N bytes exceeds …-byte file limit` (exit 2, nothing written). WAV/W64 ADPCM and G.711
expansions, and the WAV rebuild path for WAVE_FORMATEXTENSIBLE/64-bit/float layouts, check that decoded
count before allocating the expanded PCM or copying the data chunk. A cut WAV/AIFF/W64 whose header
claims more than the file is measured against the data actually present, and M4A edit-list/WebM/Ogg Opus
trims count only the samples returned. This is a deliberate divergence from the Python reference (which
reads unbounded): a 25-minute mono 44.1 kHz source fits, while the boundary is 12.68 minutes stereo at
44.1 kHz (the bot's largest gk input, 10-minute stereo 44.1 kHz, is 52,920,000 samples). The bot also
trims sources with ffmpeg before gk; `gk-web` warns on long sources.
Accepted source formats are WAV (8- to 32-bit PCM, 32/64-bit float, G.711 A-law/μ-law (tags 6/7, one byte per sample regardless of declared width), IMA ADPCM or mono/stereo MS ADPCM, RF64 `ds64` sizes, one or more channels; a leading ID3v2 tag is skipped), Wave64 (`.w64`, same layouts as WAV; a leading ID3v2 tag is skipped), AIFF/AIFC (big-endian PCM or fixed-width AIFC tags `sowt` 16-bit little-endian, `in24`/`in32`, 8-bit unsigned `raw `, `fl32`/`fl64` float, 8-bit μ-law/A-law, QuickTime `ima4` IMA4 ADPCM, Westwood `ADP4` IMA ADPCM, `CBD2`/`SDX2` DPCM, `MAC3`/`MAC6` MACE, `G722` G.722 (mono), `G726` G.726 (mono), `GSM ` GSM 06.10 13 kbit/s (mono), `Qclp` QCELP (mono, full or half rate), `QDMC` QDesign Music 1 and `QDM2` QDesign Music 2 (mono or stereo from its `wave` chunk); FORM size, SSND offset/length and rates as ffmpeg; `.aiff`, `.aif`, `.aifc`; a leading ID3v2 tag is skipped), MP3, OGG
(Vorbis or Opus; `.ogg`, `.oga` or `.opus`; a chained Ogg file's links are decoded and joined in order), FLAC (trailing ID3v1/APEv2/junk after the last FLAC frame is ignored), M4A, AAC (ADTS, `.aac`) and WebM (a leading ID3v2 tag is ignored); gk renders at the source's own sample rate. The decoder is chosen by the extension, not the content: a file with no extension or another extension is refused with a message naming these accepted extensions (rename the file if its content is one of them), and a file whose accepted extension does not match its content stops with `cannot read source …` saying it is not a readable file of that kind (for example `.mp3`) or that its content is not WAV, Wave64 or AIFF audio as that extension expects, instead of a parser error.

## The language in one screen

Statements fall into four kinds, and they run left to right:

- **Settings** (`seed`, `slice`) affect the statements after them. Write `slice` *before* the placement
  it should shape: a `slice` after the last placement changes nothing (gk prints a note saying so),
  while a `slice` before a later placement that places grains shapes that one (`grid 1 | slice 100 | grid 2`
  renders like `slice 100 | grid 2`; a later `euclid 0 8` or empty `mix` places nothing, so the note stays).
  A `seed` after an operator warns it changes nothing unless a later operator really takes effect: an empty or
  dropped `mix`, a zero-hit `euclid` or a `pick random`/`backwards` with no grains to draw does not suppress the
  note, a working placement or a draw that runs does.
  A later `seed` replaces an earlier one before any operator uses it (also inside a later `mix`'s quotes; an inner
  draw on an empty list does not count as using the earlier seed, while an inner draw that runs does even if its
  grains are later muted away), so the shadowed seed warns.
- **Placements** put grains on the timeline: `grid`, `euclid`, `pat`, `poly`. Each replaces whatever
  was placed before.
- **Transforms** change each grain after it is placed: `pick`, `backwards`, `mirror`, `speed`, `snap`,
  `mute`, `mix`, `band`, `gain`.
- **Whole mix**: `stretch R` moves every grain's start: `R > 1` is faster and shorter, `R < 1` is slower and longer (`stretch 2` does not make the file twice as long; `stretch 0.5` also grows the output to fit the last grain rather than exactly doubling it).

**Ranges** grind different parts of the track differently. Write `@ A..B` after a statement to
touch only that part: without a unit the edges are percent of the track (`@ 25..50` is the second
quarter); with a unit they are seconds (`@ 30s..45s`) or beats (`@ 16b..32b`). Statements paint
left to right, a ranged placement replaces only the grains inside its range, and `from C..D`
reads material from another part (`grid 1 @ 0..25 from 50..75`). A bad range drops the whole
statement with a note; scripts without `@` or `from` behave exactly as before.

```text
grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50
```

That keeps the tresillo groove, puts a plain 4-beat grid in the last quarter, and plays about
half of the second quarter's grains backwards. Every operator that acts on grains takes a range
(`grid`, `euclid`, `pat`, `poly`, `mix`, `pick`, `backwards`, `speed`/`ss`, `snap`, `gain`,
`mute`, `mirror`, `slice`, `band`); `seed` takes none and `stretch` with a range is dropped for
now. The full rules are in [docs/language.md](docs/language.md) under **Ranges**.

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
| `gain R` | scale the amplitude of the grains already placed (`0.5` is half, `2` doubles; last wins; inside `mix "..."` it scales only that layer) | `grid 1 \| pat tresillo \| gain 0.5` |
| `snap` | stretch each grain so it fills its slot | `snap` |
| `stretch R` | whole-mix speed factor: `R > 1` faster and shorter, `R < 1` slower and longer (`0.5` is half speed, output grows to fit) | `stretch 0.5` |
| `band LOW HIGH` | keep only frequencies between LOW and HIGH Hz; `band raw` turns it off | `band 300 4000` |

Export loudness-normalizes the whole mix to -16 dBFS RMS (peak-capped at -1 dBFS), so `gain` changes balance between layers or grains inside a mix (`mix "pat bembe | gain 0.5"`); a `gain` alone on the whole mix is normalized back.

`backwards` reverses the **sound**; `mirror` reverses the **order of the hits**. To hear the same
rhythm with every grain backwards, write a bare `backwards`; it prints a reminder pointing at
`mirror`, because the two names are easy to swap.

The pattern library (`tresillo`, `bembe`, aksak meters and more) is listed by `gk patterns`, which
also prints the slot characters for `pat SLOTS` and the `cyc`/`rot`/`acc` options; the REPL has the
same list as `:patterns`, and [docs/language.md](docs/language.md) has the table with notes.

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

## Scripts and the browser

The command line runs scripts (`gk -e`, `gk run`, `gk repl`), the separate library mixer
(`gk lib SOURCE OUT.wav`, which clusters measured grain features over the whole source and walks them
with `--policy sim|con`) and records a live microphone take (`gk --record`). The terminal UI, the
`amc` command line and the cutter were removed on 2026-12-16: the script language, `gk lib`, the REPL
and the browser build are the whole program. The browser version runs gk in a tab.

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
`paplay` or `aplay` (Linux) or the built-in output (macOS, Windows). Recording uses `pw-record`,
`parecord`, `ffmpeg` or `arecord` (Linux), or the built-in input through CoreAudio/WASAPI (macOS,
Windows, no external tool needed); `--record-backend` pins one, including `native` on macOS and
Windows. Ctrl-C (or SIGTERM/SIGHUP, or SIGINT sent to gk alone) stops the recorder child before gk
exits (130/143/129), so the microphone is not left held; the partial take is deleted (`partial
take discarded`), and if it cannot be removed gk names the path and the error instead. A recorded
take shorter than 0.5 s or silent (RMS below 8) is kept at its path but not rendered: gk prints
`TOO SHORT — …` or `SILENT capture — …`, then
`Refusing to grind it. Kept at PATH — pass that path to use it anyway.`, and exits 1; a usable
take prints `✓ …` and `Source ← PATH` before the render. YouTube links and `artist - track`
searches are fetched by gk itself, though YouTube refuses some videos.

## More

| doc | what is in it |
|---|---|
| [docs/language.md](docs/language.md) | the language: every operator, syntax and errors |
| [docs/HOW_IT_WORKS.md](docs/HOW_IT_WORKS.md) | the pipeline, the rhythm character, and performance |
| [web/README.md](web/README.md) | the browser build |
| [docs/MAC_TEST.md](docs/MAC_TEST.md) | a manual check for a release on an old Mac |

Every parameter and script operator is in [docs/language.md](docs/language.md); there is no separate TUI guide or parameter page (the terminal UI and `amc` command line were removed on 2026-12-16).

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
