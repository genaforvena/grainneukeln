// Operator card text and the no-link default script, kept apart from app.js
// (which touches the DOM at import) so the Node tests can import them and
// check every example argument the page shows. `backwards` takes a
// probability 0..1 (docs/language.md), so its example must be in that range:
// a `backwards 2` here would teach a form gk drops.
export const OP_TEXT = {
  grid: "place grains on the beat grid: grid DIV (1 = beats, 2 = halves)",
  slice: "cut the source into windows of N beats: slice *1 (or /2)",
  pick: "choose among the placements: pick random",
  euclid: "Euclidean rhythm: euclid HITS STEPS",
  pat: "a named pattern: pat tresillo (bembe, son, ...)",
  poly: "two rhythms against each other: poly 4 against 3",
  mute: "drop the grains on listed beats: mute 1 3",
  backwards: "reverse about a fraction of the grains: backwards 0.2 (20%)",
  mirror: "reflect the placements in the cycle: mirror",
  mix: "mix a second source: mix ... (see docs/language.md)",
  band: "band-pass the grains: band LOW HIGH",
  ss: "speed of the grains: ss 0.9 (legacy name)",
  speed: "speed of the grains: speed 0.9",
  snap: "stretch each grain to the slot: snap",
  stretch: "whole-take stretch: stretch 1.3",
};

// The no-link default; "An example" generates fresh scripts (web/examples.js).
export const DEFAULT_SCRIPT = "seed 7 | grid 1 | pat tresillo";
