# gk language: design draft (L1)

Status: draft for review. Nothing here is implemented. Today's modes (`amc m rw|q|poly|lib`) keep working
until L2-L3 say otherwise. This page is short on purpose; open questions are listed, not decided.

## The model

A script takes one source and produces one **edit list**: a sequence of grains, each with

- `out_ms`: where it lands in the output,
- `src_ms`: where it is read from in the source,
- `reversed`: whether it plays backwards.

This is exactly what `--dump-grains` already logs (`place_ms source_ms reversed`). Every operator reads an
edit list and returns an edit list, or creates one from the source's beat grid. One renderer plays the list
(L2). Nothing else touches audio.

## Syntax

A script is statements separated by `|` (one line) or by newlines (a file). A statement is an operator name
and its arguments. `#` starts a comment.

```
grid 2 | pick random | reverse 0.2 | stretch 0.9
```

```
seed 42        # the only source of randomness, drawn in statement order
grid 1
euclid 3 8
slice 250ms    # grain length
```

Any text is an input: a file path, a URL or a search string is the source, as the CLI already does. The
script is the second argument (`gk SRC OUT 'script'`). A file is `gk run FILE` (L3).

## Operators (9 in v1)

| operator | arguments | what it does |
|---|---|---|
| `grid N` | beats per window (`N`, default 2) | starts a pipeline: the source's beat grid, windows of N beats (replaces `w`). |
| `slice LEN` | ms, or `/N`, `*N` of a beat | sets the grain length for the grains that follow. |
| `pick random` / `pick onset` | — | picks a source position per grain: a random beat, or the next onset. |
| `euclid K N [cyc C]` | hits, slots, beats per cycle | places grains on a euclidean grid; `N-K` rests are filled by default (`nofill` is a flag). |
| `poly A:B …` | phasing streams | runs streams at different rates; `A:B` means A against B. |
| `reverse P` | probability 0..1 | reverses each grain with probability P. |
| `repeat N` | count | plays the current grains N times in order. |
| `layer { … }` | a block of statements | runs a block on the same grid and overlays its output (bands, `c`). |
| `stretch R` | ratio | whole-mix speed, pitch kept (`s`). |

Per-grain speed (`ss`), envelope (`env`) and `snap` are not in v1 (open question 4).

## Errors

A statement that does not parse or fails at run time is **dropped with a note**, and the rest runs:

```
line 3: unknown operator 'eucld' (dropped)
```

The bot already works like this. The note goes to the terminal or the chat, never to a log with user content.

## Determinism

One seed, one RNG stream, drawn in statement order. The same script, the same source and the same seed
give the same bytes. Operators that draw no random numbers (`grid`, `slice`, `euclid`) leave the stream alone.

## Examples

1. Default automix (today's `amc` with no flags):
   `grid 2 | slice /2 | pick random`
2. Euclidean tresillo, 8 slots, grains of a quarter beat:
   `grid 1 | slice /4 | euclid 3 8`
3. Clave on a 4-beat cycle (16 pulses):
   `grid 4 | euclid 5 16 cyc 4 | slice /8`
4. Half-speed mix with reversed grains:
   `grid 2 | pick random | reverse 0.5 | stretch 0.5`
5. Phasing 4 against 3:
   `grid 1 | poly 4:3 | slice 80ms`
6. Two bands, the bass from the primary and the top from a second source (open question 2):
   `grid 2 | layer { slice 250ms | pick random } | layer { slice 60ms | pick onset }`
7. Repeat a bar's grains four times, seeded:
   `seed 7 | grid 4 | pick random | repeat 4`
8. Sparse, mostly reversed:
   `grid 2 | euclid 2 8 | reverse 0.8 | slice 400ms`
9. Slowed, staccato grains on a 5-against-4 cycle:
   `grid 1 | poly 5:4 | slice 60ms | stretch 0.8`
10. A bad line, kept with a note:
    `grid 2 | eucld 3 8 | slice 200ms` → the middle statement is dropped, the other two run.

## Existing modes as scripts

| today | script (sketch) | notes |
|---|---|---|
| `amc` (default, `rw`) | `grid 2 \| slice /2 \| pick random` | `w` becomes the `grid` argument; `l` becomes `slice`. |
| `m q` with `pat` or `ek`/`en` | `grid 1 \| euclid 3 8` | named patterns need a `pat NAME` operator or a `euclid` that accepts a name (open question 3). |
| `m poly pr 4;3` | `grid 1 \| poly 4:3` | `pr` streams map to `poly`. |
| `c` bands | `layer { … }` per band | `2:` (second source) is open question 2. |
| `rv P` | `reverse P` | today's reverse is drawn once per grain in `q`/`poly`/`lib`; the script draws it in statement order. Same stream order changes bytes, so L2 must keep today's order for the parity rows. |
| `snap` | not in v1 | open question 4. |
| `lib` (`m lib`) | not in v1 | needs features and clustering; open question 1. |
| `hs`, `tr`, `bm`, `py`, `ls`, `lc` | **unknown** | the name list came from the wall; I could not find these mode names in the repo at c72fa2c. Owner or oracle to name them before this table is final. |
| grid modes (`w`, `s`, `ss`) | `grid`, `stretch`, `slice` | direct. |

## Open questions (not decided)

1. `lib` mode: is clustering a language operator (`lib K`) or a separate tool that writes an edit list?
2. Second source: a `source2` name in the script, or `layer` with a per-block source?
3. Named patterns: a string argument to `euclid`, or a separate `pat` operator?
4. Per-grain speed, envelope and `snap`: in v1, or later? They change grain shape, not placement.
5. Errors that are not per-statement (an unreadable source): fail the whole script, yes or no?
6. Should a script be able to name an output format, or stay with the CLI's `--mp3` and `--wav`?
7. Is `repeat` enough for loops, or will a real recipe need a loop? The owner said no loops in v1 unless a
   recipe cannot be written without one; none of the ten examples needs one.

## What this draft deliberately leaves out

No variables, no functions, no conditionals, no live editing. A live loop is L4 at the earliest.
