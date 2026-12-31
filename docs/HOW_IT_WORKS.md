# grainneukeln — how it works (and why it hallucinates rhythm)

> Pipeline note: the gk language ([`language.md`](language.md)) is the program's front end, available as
> `gk -e`, `gk run` and `gk repl`. The legacy `amc` CLI, TUI, cutter and pult were removed on 2026-12-16.

The [README](../README.md) is the quick tour. This doc is the longer story: **what the instrument's
character actually is**, the measured proof of it, the step-by-step pipeline, and the performance
numbers. If you want the code-level machinery of each mixer, that's [`ALGORITHMS.md`](ALGORITHMS.md);
if you want every knob, that's [`language.md`](language.md).

---

## What it *is*: a rhythm-seeking maniac

The mechanics are only half the story. The other half is its **character**, and it explains most of
what you'll hear.

**It sees rhythm everywhere — including where there is none.** Beat detection doesn't *ask* whether
the audio is rhythmic. It fits a pulse to whatever fluctuation it can find, and it always has a
default tempo in mind (librosa's prior, ~120 BPM). Hand it a beatless field recording, room hum, or
literal white noise, and it will not shrug — it will hear a beat and commit to it:

| what you feed it | what it "hears" |
|---|---|
| white noise (no rhythm whatsoever) | **23 beats, 112 BPM** — a confident pulse, invented |
| 8 real room recordings (ambient hum, no music) | **15–53 beats each; median 123.0 BPM** (range 80.7–184.6) — it never once said "no rhythm here" |
| a real 400 ms click track | **400.1 ms** — dead accurate, when the rhythm is genuinely there |
| a steady drone, or digital silence | *nothing* (0 beats) — it needs some flutter to latch onto |

*(Measured, not asserted — `librosa.beat.beat_track` on real captures, 2026-07-15.)*

So there are two regimes, and it never tells you which one it's in: when a real pulse exists it
locks to it faithfully; when none exists it **hallucinates** one near its 120 BPM prior. Both feel
equally confident downstream. This is not a bug to be fixed — it is the instrument. The imagined
grid is what lets you grind a rainstorm or a room's silence into something that *grooves*.

**Then it cuts everything it hears to fit that rhythm.** Real or imagined, the beat grid becomes the
skeleton: placements put grains on beat positions, grain lengths are measured in beats or milliseconds,
and even a beatless or noise source gets an even 500 ms grid when it yields fewer than 4 beats.
Nothing survives off-grid. Whatever went in comes out marching.

**And subdividing the grid doesn't break it.** `slice /2`, `slice /3`, `slice *2`, `slice *3` scale the grain length
against the beat period by **integer ratios** — so the grains stay metrically coherent with the
pulse it imagined. A grain of `T/3` still lands on the grid every third grain; the *felt* rhythm of
the original (real or invented) is preserved while the texture changes completely. That's why `/3`
sounds like a new reading of the same groove rather than a different tempo: you're re-reading the
grid, not moving it. Change `stretch` if you want to move the hits; `speed` changes each grain's
playback without moving them.

> Practical upshot: **beatless input is not a failure mode, it's a use case**. Noise gets a confident
> 500 ms grid; only a source too short for a beat grid stops (exit code 2, nothing written). Anything
> with a few beats — real or hallucinated — will grind.

---

## The pipeline, step by step

What happens when you run a script (`gk -e`, `gk run` or `gk repl`):

1. **Find the beat — or invent one.** The source is decoded and analysed into a list of beat positions
   (milliseconds) with the same defaults as the original `librosa.beat.beat_track` call. Everything
   downstream is anchored to these beats: the rhythm of the source becomes the skeleton of the output.
   Fewer than 4 beats are replaced by an even 500 ms grid (`beat_grid_floor`), so noise still gets a
   confident grid (see [rhythm-seeking maniac](#what-it-is-a-rhythm-seeking-maniac)).
2. **Evaluate the script into one edit list.** Statements run left to right. Settings (`seed`, `slice`)
   affect the statements after them; placements (`grid`, `euclid`, `pat`, `poly`, or `mix` inside
   them) put grains on a timeline; transforms (`pick`, `backwards`, `mirror`, `speed`, `snap`,
   `mute`, `band`, `gain`) shape those grains; `stretch` moves every grain's start. The result is a
   list of edits: output time, source time, reverse flag, grain length and taper, speed, gain.
   A statement may carry a **range**: `@ A..B` touches only that part of the track (percent of the
   source by default, or `s` seconds and `b` beats), and material operators may add `from C..D`.
   For example, `grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50` keeps the
   tresillo opening, puts a sparser grid in the last quarter and reverses grains starting in the
   second quarter; `grid 1 @ 0..25 from 50..75` places grains in the opening quarter but reads
   their sound from the third quarter (6 grains on the 12 s click fixture). Ranges snap to the
   beat grid, and a bad range drops the whole statement with a note instead of falling back to the
   whole track. See [`language.md`](language.md) under **Ranges**.
3. **Cut and render the grains.** The renderer reads each edit from the source, reverses it when asked,
   applies per-grain speed and the band filter, and places it at its output time. All channels read
   the same source position; `mix` layers add their grains to the same timeline.
4. **Normalize and export.** The finished mix is loudness-normalized and written as a 16-bit WAV and an
   MP3 with the same name (320 kbps at 44.1 kHz; a lower sample rate gets the highest rate the format
   allows for it).

```
source audio
  │  decode → detect beats (500 ms floor below 4 beats)
  │  script → edit list: out_ms, src_ms, reversed, length, env, speed, gain
  │  render: cut grain │ reverse │ speed │ band │ place at out_ms
  │  mix layers onto one timeline → whole-mix stretch
  ▼
new track = WAV + MP3 (loudness-normalized)
```

> Every export is loudness-normalized (RMS to −16 dBFS, capped at a −1 dBFS sample peak so the encode
> never clips) — raw mixes are near-inaudible otherwise. Tunable via `GRAINNEUKELN_TARGET_DBFS` /
> `GRAINNEUKELN_PEAK_DBFS` (finite numbers; missing or invalid values keep the defaults). When the peak
> ceiling stops an explicit target being reached, gk prints a `note:` on stderr naming the achieved RMS
> and both variables. Because the whole mix is normalized, a `gain` on the only layer is undone on
> export; `gain` changes relative balance between grains or `mix` layers.

The separate library tool `gk lib` is the surviving of the old mixers: it clusters measured grain
features over the whole source and walks them (`sim` or `con` policy). The other legacy mixer modes
(`rw`, `q`, `poly`) were removed with the `amc` command line on 2026-12-16; their algorithms are
described in [`ALGORITHMS.md`](ALGORITHMS.md) as a historical reference to the Python program. For
every current operator, argument and error, see [`language.md`](language.md).

---

## Performance

The renderer's grain placement is **O(n)** in output length. The dominant optional cost is the
per-grain band-pass filter, enabled only by `band LOW HIGH`. Short clips render in milliseconds.
