// A random example script for the "An example" button: a fresh, valid script on every
// click instead of one of a fixed handful. Pure and testable in node (state.js style):
// `generateExample(rng)` takes a [0,1) random source so tests can be deterministic.
//
// Validity (checked against crates/gk-lang/src/lib.rs parse rules):
// - seed is a plain integer 0..9973.
// - slice factors are beat fractions the parser accepts: *1, *2, /2, /4 (`*N` needs a
//   positive whole number; `slice *0.5` is dropped with a note, so it must not be generated).
// - grid divisor is 1, 2 or 4 beats per window.
// - placements: a named pattern from the pattern library, `euclid H S` with
//   1 <= H <= S <= 16, or `poly A against B` with small counts (A,B in 2..5, A != B).
// - pick random/onset, backwards with a probability in 0..1 (a bare `backwards`
//   means every grain), snap, mirror, speed/stretch with plain factors.
// Order matters: slice before the placement it shapes; transforms after it.

const PATTERNS = [
  "tresillo", "cinquillo", "bembe", "bell6", "clave32", "clave23", "rumba32",
  "bossa", "shiko", "soukous", "gnawa", "maqsum", "colotomic",
  "aksak9", "aksak7", "aksak5", "buleria", "freylekhs", "polka2", "reel",
  "jig", "polska", "tarantella", "waltz3", "habanera", "surdo", "sesquialtera",
  "huayno", "teental", "keherwa", "dadra",
];

const SLICES = ["*1", "*2", "/2", "/4"];
const GRIDS = [1, 1, 2, 2, 4];
const RANGES = ["0..25", "25..50", "50..75", "75..100", "25..75", "0..50", "50..100"];
// Ranges that stay inside the track and never overlap their own `from` window.
const RANGE_PAIRS = [
  ["0..25", "50..75"], ["25..50", "0..25"], ["50..75", "0..25"],
  ["50..100", "0..50"], ["25..75", "0..25"], ["0..50", "50..100"],
];
const MATERIAL = new Set(["grid", "euclid", "pat", "poly", "pick"]);

function pick(rng, list) {
  return list[Math.floor(rng() * list.length)];
}

function int(rng, lo, hi) {
  return lo + Math.floor(rng() * (hi - lo + 1));
}

export function generateExample(rng) {
  const rand = typeof rng === "function" ? rng : Math.random;
  const parts = [`seed ${int(rand, 0, 9973)}`];
  // Slice first (it shapes the placement that follows); not on every script.
  if (rand() < 0.55) parts.push(`slice ${pick(rand, SLICES)}`);
  parts.push(`grid ${pick(rand, GRIDS)}`);
  const placement = rand();
  if (placement < 0.45) {
    parts.push(`pat ${pick(rand, PATTERNS)}`);
  } else if (placement < 0.72) {
    const steps = int(rand, 4, 16);
    parts.push(`euclid ${int(rand, 1, steps)} ${steps}`);
  } else if (placement < 0.88) {
    let a = int(rand, 2, 5);
    let b = int(rand, 2, 5);
    if (b === a) b = a === 5 ? 4 : a + 1;
    parts.push(`poly ${a} against ${b}`);
  }
  // Transforms, each only sometimes, in an order the evaluator accepts.
  if (rand() < 0.4) parts.push(pick(rand, ["pick random", "pick onset"]));
  if (rand() < 0.3) {
    parts.push(rand() < 0.4 ? "backwards" : `backwards ${(rand() * 0.9 + 0.1).toFixed(2)}`);
  }
  if (rand() < 0.22) parts.push("snap");
  else if (rand() < 0.18) parts.push("mirror");
  if (rand() < 0.18) parts.push(`speed ${(0.5 + rand() * 1.5).toFixed(2)}`);
  if (rand() < 0.15) parts.push(`stretch ${(0.6 + rand() * 1.1).toFixed(2)}`);
  // Ranges: sometimes touch only part of the track, and on a material operator
  // sometimes read the material from another part (`from` needs an `@`).
  // `seed` and `stretch` take no range.
  const hasLaterPlacement = parts.some((p) => ["pat ", "euclid ", "poly "].some((op) => p.startsWith(op)));
  const rangeable = parts.map((_, i) => i).filter((i) =>
    i !== 0
    && !parts[i].startsWith("stretch ")
    // A ranged `slice` before the placement acts on no grains yet, and a ranged `grid`
    // before `pat`/`euclid`/`poly` is replaced by that placement: both were no-ops.
    && !parts[i].startsWith("slice ")
    && !(parts[i].startsWith("grid ") && hasLaterPlacement));
  if (rangeable.length && rand() < 0.55) {
    const i = pick(rand, rangeable);
    const op = parts[i].split(" ")[0];
    if (MATERIAL.has(op) && rand() < 0.4) {
      const pair = pick(rand, RANGE_PAIRS);
      parts[i] += ` @ ${pair[0]} from ${pair[1]}`;
    } else {
      parts[i] += ` @ ${pick(rand, RANGES)}`;
    }
    // Sometimes a second statement gets its own range.
    const rest = rangeable.filter((j) => j !== i);
    if (rest.length && rand() < 0.3) {
      const j = pick(rand, rest);
      if (!parts[j].includes(" @ ")) parts[j] += ` @ ${pick(rand, RANGES)}`;
    }
  }
  return parts.join(" | ");
}

export const EXAMPLE_PATTERNS = PATTERNS;
