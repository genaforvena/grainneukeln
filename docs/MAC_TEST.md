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

Expect: `Done: output/...wav`.

**8. Move around**

Try `Ctrl+1` to `Ctrl+6` and `Ctrl+O`, and `Tab` inside a panel. Write down which keys change the panel.

Known problem: Terminal does not send `Ctrl+1`, `Ctrl+2` and `Ctrl+3`, so the params and mixer panels may be
unreachable. `Ctrl+L` goes to the source, and `Ctrl+E` opens the command line where the same settings can be
typed (for example `amc l 200`, then `Return`).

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
