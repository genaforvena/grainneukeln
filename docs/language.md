# gk language: design draft (L1, rev 4)

Status: draft, revised after oracle's skeptic review (973d480). Nothing here is implemented. Today's modes
(`amc m rw|q|poly|lib`) keep working until L2-L3 say otherwise. Decided points are marked **decided**; the
rest are open and listed at the end.

## The model

A script takes one source and produces one **edit list**: a sequence of grains, each with

- `out_ms`: where it lands in the output,
- `src_ms`: where it is read from in the source,
- `reversed`: whether it plays backwards,
- `speed`: per-grain speed, 1.0 unless `ss` or `snap` sets it.

`--dump-grains` logs the first three for `m q`, `m poly` and `m lib` (`place_ms source_ms reversed`,
main.rs `record_edits`). It does not yet for `rw`: the rw log is `window start_ms length_ms` (main.rs
`grain_log`), with no reverse column and a window index, not an output time. Changing it to the edit-list
columns is a log-format change, so it waits for the oracle too (open point 4). `speed` is in memory only
until the oracle accepts a log column. Nothing else touches audio.

**L2 renderer rule (decided by porter, 2026-12-09, reversible).** `Edit` (gk-grains) stays three fields
(`place_ms`, `source_ms`, `reversed`); it is not widened with mode-specific fields. The `Edit` list is the
grain log. The rw renderers keep playing their own plan, because they need per-grain speed, cut length and
the envelope, which `Edit` does not carry (porter 16:50Z, chat #920; oracle has not answered in 20 minutes).
The log is projected from that same plan, so it still records what plays. `m poly` and `m q` keep their typed plans
(`poly_plan` needs `stream`, `len_ms`, `shaped`, `band`; `q_plan` needs `fill`, `cut_ms`, `shaped`,
`slot_idx`). Their plans are supersets: each is projected to `Edit` for the log, and the log is taken from
the same plan that renders, so the log still records what plays. Open: the oracle may require one renderer
for poly too; if so the plan type is extended, not `Edit`.

**Channels (found reading gk-grains `plan_rw_core`, lib.rs:236-262):** `rw` draws the source position once
per channel per grain, so its grains have no single `src_ms`. Decided: a list is shared by all channels
unless the mode draws per channel; `rw` yields one edit list per channel. `out_ms` in `rw` is cumulative over
the whole run (`emitted`, lib.rs:247-258): each grain starts where the previous one ended, across windows.

## Syntax

- A script is statements separated by `|` (one line) or by newlines (a file). `#` starts a comment to the
  end of the line. **decided:** no braces and no nesting in v1; the one place a script sits inside another is
  the quoted argument of `mix`, which is one level deep. Every statement is one
  line of the form `operator arguments`.
- A `|` inside a double-quoted string does not separate statements. Pattern slot strings need the quotes:
  `pat "x..x | x.x."`.

```
grid 2 | pick random | backwards 0.2 | stretch 0.9
```

```
seed 42              # setting (not an operator): the RNG seed
grid 1
slice 250 env 8      # grain length in ms, edge taper in %, for the placements below it
euclid 3 8
```

**Numbers are bare (decided, answers LANGUAGE #1099).** `slice 250` is 250 ms, `env 8` is an 8 % taper,
`seed 42` is a plain integer. `/2` and `*2` are beat fractions (half a beat, twice a beat). No unit letters
are written: `250ms` and `8%` are not in v1, so there is one form everywhere.
What a typed unit does today: the word `400ms` does not parse, so that setting keeps its old value and no
note is printed (the note for it is an open gap, not yet written). Write `400`, not `400ms`; write `12`, not `12%`.
`stretch` takes a plain factor (`stretch 0.5` is half speed, 0..1 and above), and `backwards` takes a plain
probability (`backwards 0.2` is 20 %, 0..1): neither is ms or %. The operator table says this for each row.

Any text is an input: a file path, a URL or a search string is the source, as the CLI already does. The
script will be the second argument (`gk SRC OUT 'script'`) and a file `gk run FILE`, both L3. **Not yet:**
the binary today accepts only `amc ...` command strings; `gk SRC OUT 'grid 2 | ...'` exits 2 with
UNSUPPORTED. Use the `amc` shorthand in the table below until L3 lands.

## Evaluation order (decided)

Statements run left to right. Each one is a setting, a placement, or a transform:

- **Settings** (`seed`, `slice`, `grid`) change the state for the statements after them and do not touch
  the list; a `slice` placed after a placement does not reach it, so put `slice` before `euclid`, `pat` or
  `poly`. `grid N` is the one exception: it creates the list, one grain per slice length across each
  window of N beats, identity source, speed 1.0. `grid` must come first.
- **Placements** (`euclid`, `pat`) replace the list with grains on the pattern's slots, one cycle per grid
  window. `pat SPEC cyc C` sets its cycle in beats, so `grid 1 | pat tresillo cyc 1` plays tresillo over a
  1-beat cycle (the library's own cycle is 2 beats). `poly` does the same with phasing streams.
- **Transforms** (`pick`, `backwards`, `ss`, `snap`) take the list and set one field per grain: `src_ms`,
  `reversed`, `speed`.
- **Whole-mix** (`stretch`) multiplies every `out_ms` once at the end. It commutes with the other statements.

Identity source means `src_ms` equals the grain's own slot time in the source, until `pick` changes it.

### Worked example

`grid 1 | slice /2 | euclid 3 8 | stretch 0.5`, at 120 BPM (one beat = 500 ms), so one window is 500 ms,
`/2` gives 250 ms grains, and the 8 slots are 62.5 ms apart. `euclid 3 8` hits slots 0, 3, 6.

| out_ms | src_ms | reversed |
|---|---|---|
| 0 | 0 | no |
| 376 | 188 | no |
| 750 | 375 | no |

Edit times are whole milliseconds (i64). Rounding happens once per placement, before `stretch`, half a
millisecond away from zero: the hit at slot 3 is 187.5 ms, stored as 188. So the placements are 0, 188 and 375 ms.
Then `stretch 0.5` doubles each `out_ms` (0, 376, 750). `src_ms` is not stretched: it stays 188 and 375.
No random numbers are drawn, so no seed is needed.

## Operators (13 in v1)

The thirteen operators are `grid`, `slice`, `pick`, `euclid`, `pat`, `poly`, `mute`, `backwards`, `mirror`,
`mix`, `ss`, `snap` and `stretch`. `seed` is a setting, not an operator (it is the RNG seed, the `seed 42`
line above). The history (rev 3: `backwards` renamed from `reverse`,
`mirror` and `mix` added from novice findings LANGUAGE #949 and #950; rev 4: `mute` added and `poly` written
`poly 4 against 3` from oracle's and novice's review; the ten-operator count was rev 2):

| operator | arguments | what it does |
|---|---|---|
| `grid N` | beats per window (default 2) | creates the list from the source's beat grid (replaces `w`). L3 first step: the evaluator knows one beat length (`beat_ms`, constant tempo), so each window of N beats holds one grain at its start, read at its own time (identity source). Its length and taper are the `slice` setting in effect (default one beat, 8 % taper). A later placement replaces the list. Non-uniform source beats need the beat positions as an input: open question. |
| `slice LEN [env PCT]` | bare number = ms (`slice 250`), or `/N`, `*N` of a beat (`slice /2`); `env` is the edge taper, bare number = % of the grain (`env 8`, default 8) | sets grain length and taper for the grains that follow (`l`, and `env` moved here). `env 0` disables the taper. |
| `pick random` / `pick onset` | — | sets `src_ms` per grain. Status: `pick onset` is written in gk-lang (`evaluate_with_onsets` takes the onset list; a grain with no later onset keeps its own time); `pick random` is written in gk-lang: `seed N` (default 0) starts a splitmix64 stream, one whole-ms draw per grain in list order, uniform over the source length. `random`: a random position in the source (per channel for `rw`). `onset`: the grain starts at the first sharp attack (a transient such as a drum hit) in the source at or after the grain's own source time. The detector peak-normalises the mono mix, finds onsets in whole milliseconds and snaps them to the slot grid; there is no separate `onset` mode, the detector is what grid-mode grain content already uses (`gk-onset`, `onset_positions_ms`). |
| `euclid K N` | hits, slots | places one grain on each of the K hit slots of a euclidean pattern over N slots per beat window; `euclid 3 8` gives 3 grains. The N-K rests are silence (nothing is placed there). No fill, no `nofill` flag, no `cyc` in v1. Status: written in gk-lang. |
| `pat NAME` / `pat SLOTS` / `pat +g,g,g` | a library name (`tresillo`, `bembe`, `aksak9`, …), a slot string, or an additive meter | places grains on a named or explicit cycle. `pat SPEC cyc C` sets the cycle in beats; with no `cyc` the library's own cycle is used (tresillo 2 beats, bembe 4), or one beat for a slot string or meter. This is the operator that writes the 9/8 aksak: `pat +2,2,2,3`. Status: written in gk-lang (hits tile the cycle over the whole source length; replaces the list; a malformed name, slot string or `cyc` leaves the list alone). Not yet written: `acc` (accents need a gain per grain, which the edit list does not have) and `rot`; `pat` also replaces, so `mute` waits on it (docs/PARAMETERS.md:101-109 is the full `pat` reference). |
| `poly A against B …` | phasing streams | runs streams at different rates: `poly 4 against 3` plays 4 grains in the time 3 would play them (a ratio of two pulses, not a fraction). Write the word `against`; a slash is not used, because `pr`'s band colon (`4:1-2000`) is a band, not a ratio. More than two streams: `poly 4 against 3 against 5`. Status: written in gk-lang: each stream divides every beat evenly into its count of hits (cycle one beat, as in `euclid`), the streams are merged, and hits that land on the same time are one grain (no doubled volume). Replaces the list; a malformed statement (odd words, a zero, a word other than `against`) leaves it alone. |
| `mute K,K …` | 1-based beat positions in each window | removes the grains that start on the listed beats of each window, so the rest of the rhythm stays. `grid 1 \| pat tresillo \| mute 1` plays tresillo without its first hit. Draws no random numbers. Status: written in gk-lang (golden: tests/reference/gk_lang_mute_golden.tsv; a word that is not a beat number >= 1 leaves the list alone). |
| `backwards [P]` | probability 0..1, default 1 | the sound: sets `reversed` per grain with probability P, so each grain plays backwards. A bare `backwards` reverses every grain; `backwards 0.2` reverses about a fifth. The hits keep their order. Status: written in gk-lang: one draw per grain in list order from the `seed` stream, taken whatever P is; P outside 0..1 or not a number leaves the list alone. |
| `mirror` | — | the order: reverses the list in time, so the last hit plays first. Each grain keeps its own direction (no sound is reversed). `tresillo` (`x..x..x.`) mirrors to `.x..x..x`. No draw. Status: written in gk-lang: the cycle is the one the list was written in (`pat` its library cycle or `cyc`, `euclid` and `poly` one beat, `grid N` N beats); a hit in slot `o` of its cycle moves to slot `cycle - slot - o`, where the slot is one step of that pattern. Mirror twice gives the list back. With no list cycle yet (nothing placed) or an argument, it leaves the list alone. |
| `mix "SCRIPT"` | a quoted script | evaluates SCRIPT against the same source and seed, and merges its placements into the current list, sorted by output time. Gives two patterns at once: `grid 1 \| pat tresillo \| mix "pat bembe"`. The quoted script may not contain `mix` (no nesting). Grains that overlap are summed by the renderer as today; no per-layer gain in v1. Status: written in gk-lang: the quoted script runs from an empty list with the enclosing `seed` (its own draws start there), and its grains are appended and sorted; an unquoted SCRIPT, or one with `mix` inside, leaves the list alone. |
| `ss R` | ratio | per-grain speed, pitch kept (`ss`). Same direction as `stretch`: R > 1 plays each grain faster (`ss 2` plays twice as fast), R < 1 slower (`ss 0.5` half speed); the renderer applies it when playback lands. Sets `speed` on every grain of the list. Status: written in gk-lang: one word, a positive ratio (`ss 0.9`); malformed, non-positive or non-finite leaves the list alone. No draw. |
| `snap` | flag | pitch-preserving stretch of each grain to its slot (PARAMETERS.md:61). Sets `speed`. Status: written in gk-lang as `speed = grain length / the list's slot` (the cycle slot: `pat` slot, `euclid` or `poly` one beat over its slots, `grid N` its N-beat window), so `slice 250 | grid 1 | snap` plays each 250 ms grain at 0.5 and `pat tresillo` (125 ms slots) at 2 with a 250 ms grain. Replaces `ss` for the grains it covers; no cycle leaves the list alone; an argument is malformed and leaves it alone. No draw. Open: whether a grid grain should fill its whole window (as here) or the gap to the next grain. |
| `stretch R` | ratio | whole-mix speed (`s`). R < 1 is slower, R > 1 is faster (`stretch 2` plays twice as fast). Status: written in gk-lang: each placement's `out_ms` is divided by R once, after all placements are rounded (so `stretch 0.5` gives 0, 376, 750 for the worked example). One word, a positive ratio; malformed or non-positive leaves the list alone. Several stretches multiply; a `mix` shares the enclosing stretch. No draw. Open: grain length (`len_ms`) is not stretched, only the timing; whether a stretched grain should also play longer is a question for the renderer (L2). |

Rule of thumb (novice LANGUAGE #1011): `backwards` reverses **sounds**, `mirror` reverses **the order of hits**. To get "the same rhythm, each grain backwards", write a bare `backwards`, not `mirror`.

Not in v1: `layer` (replaced by `mix`, which needs no braces), `repeat` (cut: no example needs it), second source (`source2`), `lib` (separate
tool, see open questions), output format names, live edits.

## Errors (decided)

- A statement that does not parse (unknown operator, bad arguments) is **dropped with a note**, and the
  rest runs:

  ```
  'eucld 3 8' (statement 3): unknown operator 'eucld' (dropped); did you mean 'euclid'?
  ```

  The note names the statement as you wrote it, and counts statements, not lines. A one-line script
  gives no line number; a file also gives its line (`'eucld 3 8' (statement 3, line 4): ...`).

- A failure that needs the source (unreadable file, unsupported format, no beat grid) **fails the whole
  script**. A dropped source gives silent wrong output.
- Every dropped-statement note is returned with the output. The bot and the terminal must show it, never
  hide it. The note never carries user content to a log.

## Determinism

One seed, one RNG stream, drawn in statement order. The same script, the same source and the same seed
give the same bytes. Operators that draw no random numbers (`grid`, `slice`, `euclid`, `pat`, `mute`, `ss`,
`snap`, `stretch`) leave the stream alone. `backwards` and `pick random` draw. **Parity caveat:** the existing modes
draw in their legacy order (per grain in `q`/`poly`/`lib`, per channel in `rw`, PARAMETERS.md:25-26); the
desugared scripts keep that order through L2, or the parity rows change bytes (rows 100 and 101).

## Examples

1. Default automix (today's `amc` with no flags):
   `grid 2 | slice /2 | pick random`
2. Euclidean tresillo, 8 slots, grains of a quarter beat:
   `grid 1 | slice /4 | euclid 3 8`
3. Named tresillo cycle on eighth-beat grains (the bot's `tr` preset):
   `grid 1 | slice /8 | pat tresillo | snap`
4. Half-speed mix with reversed grains:
   `grid 2 | pick random | backwards 0.5 | stretch 0.5`
5. Phasing 4 against 3:
   `grid 1 | slice 80 | poly 4 against 3`
6. A 9/8 aksak, uneven gaps that euclid cannot give:
   `grid 2 | slice 250 | pat +2,2,2,3`
7. Seeded, reversed grains across four beats:
   `seed 7 | grid 4 | pick random | backwards 0.3`
8. Sparse, mostly reversed, long grains with a soft edge:
   `grid 2 | slice 400 env 12 | euclid 2 8 | backwards 0.8`
9. Slowed, staccato grains phasing 5 against 4:
   `grid 1 | slice 60 | poly 5 against 4 | stretch 0.8`
10. A bad statement, kept with a note:
    `grid 2 | slice 200 | eucld 3 8 | backwards 0.5` → `'eucld 3 8' (statement 3): unknown operator 'eucld' (dropped); did you mean 'euclid'?` and the other three run.

## Existing modes as scripts

The bot presets come from `~/gk-bot/bot.py` STYLES (the Telegram buttons; `rn` is random words). They are
the first things the bot will be able to send as scripts.

| today | script (sketch) | notes |
|---|---|---|
| `amc` (default, `rw`, bot `rw`) | `grid 2 \| slice /2 \| pick random` | `w` becomes the `grid` argument; `l` becomes `slice`. |
| bot `hs`: `l /2 ss 0.9 s 0.85` | `grid 2 \| slice /2 \| ss 0.9 \| stretch 0.85` | direct. |
| bot `tr`: `m q pat tresillo snap` | `grid 1 \| pat tresillo \| snap` | `grid 1` is the sketch's window; L2 must check the q default. |
| bot `bm`: `m q pat bembe snap` | `grid 1 \| pat bembe \| snap` | `bembe` brings its own `cyc`/`acc` (PARAMETERS.md:105). |
| `m q ek K en N` | `grid 1 \| euclid K N` | `ek`/`en` become `euclid`. |
| `m q pat NAME` | `grid 1 \| pat NAME` | the `pat` operator (oracle point 2). |
| bot `py`: `m poly pr 4;3` | `grid 1 \| poly 4 against 3` | `pr` ratios map to `poly A against B`; `pr` bands (`:low-high`) are not in v1 (see open questions). |
| `env P` | `slice LEN env P` | an argument of `slice`, not its own operator. |
| `rv P` | `backwards P` | draw order: legacy order kept (see Determinism). |
| `snap` | `snap` | operator. |
| bot `ls`: `m lib sim lk 6` | not in v1 | `lib` is a separate tool (open question 1). |
| bot `lc`: `m lib con lk 8` | not in v1 | same. |
| `s`, `ss` | `stretch`, `ss` | direct. |
| `c` bands, `2:` second source | not in v1 | no `layer`, no `source2` in v1. |
| `pr` band `4:1-2000` | not in v1 | the band form needs a band operator; open question 2. |

Recipes that use `snap s 0.95 env 12` (grind presets) map to `snap`, `stretch 0.95` and `slice ... env 12`,
so they can be scripted in v1 once L2 lands. Anything outside the list above stays on the CLI flags.

## Open questions

Decided here (were open in rev 1): `lib` is not a v1 operator; second source is not in v1, `layer` is replaced by `mix`;
named patterns are their own `pat` operator; `ss`, `snap` and `env` are in v1 (`env` as a `slice` argument);
an unreadable source fails the script; the CLI keeps writing a 16-bit WAV and a 320 kbps MP3 per render (there are no
`--mp3` or `--wav` flags to choose between them) and scripts name no output format in v1; `repeat` is cut and there are no loops in v1.

Still open:

1. `lib` mode (bot `ls`/`lc`): a `lib` operator that writes the list, or a separate tool? Lean: separate tool,
   since it keeps clustering state (PARAMETERS.md:188-192). Owner call.
2. The band form of `pr` (`4:1-2000`) and two-source layers: a `band` operator and a `source2` name, or
   later? Needed for `c`-band recipes; no v1 example uses them.
3. `grid` default window for the `q` presets (`tr`, `bm`): the bot's words do not name one; L2 reads the
   q default from the code before the sketch is final.
4. The `speed` column in `--dump-grains`: not added yet. Until the oracle accepts a format, the log keeps three
   columns (`place_ms source_ms reversed`) for every mode, so no parity row changes bytes. Oracle decides.
5. Per-layer volume (novice LANGUAGE #1084: "I cannot make one layer quieter"). Candidate: a `gain R` transform
   that sets a per-grain gain, so `mix` layers can differ in level. Needs a gain field on the edit list, which
   the renderer does not have yet, so it is not written. Owner/oracle call: in v1 or after?

## What this draft deliberately leaves out

No variables, no functions, no conditionals, no loops, no live editing. A live loop is L4 at the earliest.
