# Hand test on an Intel Mac (macOS 10.13 or newer)

About 5 minutes in Terminal. Download `grainneukeln-macos-x64.tar.gz` from the newest release on the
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

Expect: usage text for `gk -e`, `gk run`, `gk repl` and `gk --record` (the script language).

**3. Get two test clips** (a drum-like clip and plain white noise)

```bash
base=https://raw.githubusercontent.com/genaforvena/grainneukeln/master/tests/reference
curl -fLo beat.wav $base/m1/m1_F1_canonical.wav && curl -fLo noise.wav $base/hallucination/white_noise_seed00.wav
```

**4. Render and listen**

```bash
./gk -e 'seed 1 | slice *1 | grid 2 | pick random' beat.wav out/beat.wav && afplay out/beat.wav
```

Expect: the WAV and MP3 are written, then chopped-up rhythm from the speakers.

**5. Noise must still groove**

```bash
./gk -e 'seed 1 | slice *1 | grid 2 | pick random' noise.wav out/noise.wav && afplay out/noise.wav
```

Expect: it still renders a beat grid. This is on purpose: the program invents a rhythm.
An error or "no beats" is a bug.

**6. Reverse and stretch**

```bash
./gk -e 'seed 7 | grid 2 | pick random | backwards 0.5 | stretch 0.5' beat.wav out/reverse.wav && afplay out/reverse.wav
```

Expect: a slower mix with about half its grains reversed.

**7. The browser build**

Open <https://genaforvena.github.io/grainneukeln/> in a current browser, pick `beat.wav`, leave the
script as `grid 2 | pick random`, and press Run. Expect a WAV/MP3 download and a picture timeline.

## If something fails, send back

```bash
sw_vers; echo $TERM $TERM_PROGRAM; uname -m
```

- the output of that command,
- the step number, the command, and everything it printed (copy and paste the text).

## Verified on real hardware (2026-12-08)

Intel Mac, macOS 10.13.6, release build rc3. Run by the porter on the machine and recorded from its report.
Not run on any other Mac.

- All four mixers and MP3 output run with an empty `PATH` (no Homebrew, no ffmpeg on the path).
- Noise, silence and music renders are byte-identical to the Linux build.
- Native search works.

Gap: this Mac has no ffmpeg, so recording cannot work there. Playback and recording need the platform
programs or a native path (see the release notes).
