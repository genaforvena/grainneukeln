# Hand test on an Intel Mac (macOS 10.13 or newer)

About 10 minutes in Terminal. Download `grainneukeln-macos-x64.tar.gz` from the newest pre-release on the
[Releases page](https://github.com/genaforvena/grainneukeln/releases) into `Downloads`, then paste the
commands in order. Write down the first step that does not do what "Expect" says, and carry on if you can.

**1. Unpack and allow it to run**

```bash
cd ~/Downloads && tar xzf grainneukeln-macos-x64.tar.gz && xattr -dr com.apple.quarantine grainneukeln-macos-x64 && cd grainneukeln-macos-x64
```

Expect: no output. (`xattr: No such xattr` is also fine.)

**2. It starts**

```bash
./gk --help
```

Expect: a usage text that mentions `--tui` and `--seed`.

**3. Get two test clips** (a drum-like clip and plain white noise)

```bash
base=https://raw.githubusercontent.com/genaforvena/grainneukeln/master/tests/reference
curl -fLo beat.wav $base/m1/m1_F1_canonical.wav && curl -fLo noise.wav $base/hallucination/white_noise_seed00.wav
```

**4. Render and listen**

```bash
./gk --seed 1 beat.wav out amc && afplay out/beat_rw.wav
```

Expect: a line with `beats` and `tempo_bpm`, then `wrote out/beat_rw.wav`, then chopped-up rhythm from the speakers.

**5. Noise must still groove**

```bash
./gk --seed 1 noise.wav out amc && afplay out/noise_rw.wav
```

Expect: it also reports beats and a tempo, and renders. This is on purpose: the program invents a rhythm.
An error or "no beats" is a bug.

**6. Open the terminal UI**

```bash
./gk --tui
```

Expect: a screen listing panels (source, params, mixer, bands, run, uxn, outputs). Press `F1` (on a laptop,
`fn`+`F1`) for help, then `Esc` to close it.

**7. Load and grind**

Type `beat.wav`, press `Return`, wait for `Loaded`, then press `Ctrl+R`.

Expect: `Done: .../output/grain_cut<number>_<date>.wav`, where the number is the clip's beat in milliseconds
(a few hundred, not 0 or 1). `./gk beat.wav out --tui` does the loading for you and writes into `out`.

**8. Move around**

Press `F2` to `F8` (on a laptop, `fn`+the key): source, params, mixer, bands, run, uxn, outputs.

Expect: the highlighted line moves to that panel. `Tab` moves between fields inside a panel. Terminal does not
send `Ctrl+1` to `Ctrl+3`, which is why the function keys exist. If a function key does something else (volume,
brightness), hold `fn`.

**9. Quit**

Press `Ctrl+Q`. Then:

```bash
echo ok && ls out output
```

Expect: typing is visible, the prompt looks normal, and your renders are listed. If the terminal is garbled,
type `reset` and press `Return`, and report it.

## If something fails, send back

```bash
sw_vers; echo $TERM $TERM_PROGRAM; uname -m
```

- the output of that command,
- which terminal app you used (Terminal, iTerm2, other),
- the step number, the command, and everything it printed (copy and paste the text),
- a screenshot if it was the terminal UI,
- after a crash in the UI, the contents of `~/.mesh/` log files (`ls ~/.mesh`).

## Verified on real hardware (2026-12-08)

Intel Mac, macOS 10.13.6, release build rc3. Run by the porter on the machine and recorded from its report.
Not run on any other Mac.

- All four mixers and MP3 output run with an empty `PATH` (no Homebrew, no ffmpeg on the path).
- Noise, silence and music renders are byte-identical to the Linux build.
- The terminal UI loads a file, and `Ctrl+R` writes an MP3.
- Native search works.

Gap: this Mac has no ffmpeg, so recording cannot work there. Playback and recording need the platform
programs or a native path (see the release notes). Steps 4 and 5 above use `afplay`, which is the macOS
player and needs no install.
