// Operator card text and the no-link default script, kept apart from app.js
// (which touches the DOM at import) so the Node tests can import them and
// check every example argument the page shows. `backwards` takes a
// probability 0..1 (docs/language.md), so its example must be in that range:
// a `backwards 2` here would teach a form gk drops.
export const OP_TEXT = {
  grid: "place grains on the beat grid: grid 2 (one grain at the start of every 2-beat window); grid 2 @ 25..50 touches only the second quarter, and grid 2 @ 25..50 from 50..75 reads its material from the third quarter",
  slice: "set each grain's length and edge taper: slice 250 env 8 (ms; /2 is half a beat, *1 one beat); add @ 25..50 to change only grains starting there",
  pick: "choose the source position of each grain: pick random or pick onset; pick random @ 25..50 draws only from that part",
  euclid: "Euclidean rhythm per beat window: euclid 3 8",
  pat: "a named or explicit pattern: pat tresillo or pat x..x",
  poly: "streams at different rates: poly 4 against 3",
  mute: "drop the grains on listed beats: mute 2,4; mute 2,4 @ 50..100 drops them only in the second half",
  backwards: "reverse about a fraction of the grains: backwards 0.2 (20%); backwards 0.5 @ 25..50 reverses only grains starting in that quarter",
  mirror: "reverse the order of hits within each cycle: mirror; mirror @ 50..75 only in that part",
  mix: "layer a second script over the same source: mix \"pat bembe\", or mix \"pat bembe @ 50..100\"",
  band: "band-pass the grains: band 300 4000; band 300 4000 @ 50..100 only on grains starting there",
  gain: "scale each grain's level: gain 0.5; gain 0.5 @ 0..25 fades only the opening quarter",
  ss: "speed of the grains: ss 0.9 (legacy name)",
  speed: "speed of the grains: speed 0.9",
  snap: "stretch each grain to fill its slot: snap",
  stretch: "spread or bunch the grain start times: stretch 1.3 (1.3 bunches, 0.7 spreads; lengths unchanged)",
};

// The no-link default; "An example" generates fresh scripts (web/examples.js).
export const DEFAULT_SCRIPT = "seed 7 | grid 1 | pat tresillo";
