//! The `?` / F1 help text, ported from `tui/screens.py` `HELP_TEXT`. Rich markup (`[b]`) is dropped;
//! the words and layout are the Python text verbatim, so the oracle can diff them.

pub const HELP_TEXT: &str = r##"grainneukeln TUI — a granular grinder. Load a source, shape the grain, press Run.

THE FIVE-SECOND VERSION
  1. Ctrl+1, type a path / YouTube or SoundCloud URL / "artist - track", press Enter.
  2. Ctrl+R.  That's a grind. Everything below is shaping.

KEYS (no mouse needed)
  Ctrl+1 source    Ctrl+2 params    Ctrl+3 mixer     Ctrl+4 bands
  Ctrl+5 run       Ctrl+6 uxn       Ctrl+O outputs   Ctrl+E amc bar
  F2..F8 are the same panels in this order, for terminals that cannot send Ctrl+1..3.
  Ctrl+R run grind      i info          F1 / ? this help
  Ctrl+T crash log      Ctrl+L jump to source     q quit    (Tab also cycles)

  In bands (Ctrl+4 first): a add · d remove · t source A/B · b raw⇄filtered · edit + Set
  In outputs (Ctrl+O first): space play/pause · s stop · . ff 10s · , back 10s · g refresh

THE amc COMMAND BAR (Ctrl+E) — the CLI's whole vocabulary, typed
  The line above the bar is the live recipe: exactly what Run will render, in the same grammar
  the command line takes. Type a recipe to apply it — the panels move to match. ↑/↓ = history.

    m rw|q|poly|lib   mixer: random-window · quantized grid · polyrhythmic · library/clusters
    l <ms> | /N | *N  grain length; /2 /3 *2 transform the CURRENT value (beat-relative)
    w <1-10>          window divider          s <0.1-10>   whole-track speed
    ss <0.1-10>       per-grain speed         c <bands>    e.g. 0,250;2:900,7000 · "raw"
    ek/en <n>          q: euclid E(k,n)        nofill/fill · fg <dB>  q: gap-fill
    pr <spec>         poly: 4:1-2000;3:6000-15000     lib sim|con · lk <n>  lib mixer
    snap/nosnap · sw <%>   placement: snap-to-slot, swing (66 = 2:1 shuffle)
    env <0-50>        grain attack/release taper %     rv <0-1>   per-grain reverse chance
    src2 <path>       Source B                seed <n>     reproducible RNG

  A c band is a real band-pass FILTER and costs ~27x a raw grind. "c raw" (the default) is the
  fast pass-through. The bands panel says which each row is.

SERIES — render a sweep, not one file
  Bracket any value, in the amc bar or the Run panel's Series field:
    l [/2,/3,/4]            → 3 renders          s [0.8:1.2:0.2]   → 3 renders (range start:stop:step)
    l [/2,/3] m [rw,q]      → 4 renders (cartesian product)
    seed [1,2,3,4,5]        → 5 takes of one recipe, different RNG each — the variance pack
  Every combination's label goes in its filename, so file ↔ recipe stays correlatable.

UXN ROM CONTROL (Ctrl+6) — the sequencer drives the params
  A Uxn ROM emits one amc line per tick and the grinder renders it; the ROM owns l w s c ss m,
  including m — so a run moves through cutting ALGORITHMS (rw → q → poly → lib, changing every
  4 ticks), not just one algorithm's knobs. Everything the ROM does NOT emit (env, rv, snap, swing,
  euclid, poly/lib settings, seed) is taken from your panels.
  Preview plan ticks the ROM without rendering — read the whole sequence, and smoke-test a
  hand-written ROM, before spending N grinds on it. Closed-loop feeds each tick a byte measured
  from the source's own rhythm density, so the band choice reacts to the audio.
  Per-track A/B tags and Source B do NOT apply in ROM mode — the ROM writes the band string itself.

OUTPUTS
  Newest first, with size and age. Space plays; playback is non-blocking and survives navigating.

CRASH-TOLERANCE
  The session is checkpointed before every grind, so a crash (even an OOM that takes the process)
  loses nothing but the render. Restart restores it. Ctrl+T shows what bombed, with the recipe.
"##;
