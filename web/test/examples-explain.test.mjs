// Node test for web/examples.js and web/explain.js: generated examples are
// varied and use only known operators with in-range arguments; the explainer
// describes each segment, uses the result when given, and calls out unknowns.
import { generateExample, EXAMPLE_PATTERNS } from "../examples.js";
import { explainScript, KNOWN } from "../explain.js";
import assert from "assert";

// Deterministic RNG (mulberry32) so the test never flakes.
function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const seen = new Set();
let sawAt = 0, sawFrom = 0;
for (let i = 0; i < 300; i++) {
  const script = generateExample(rng(1000 + i));
  seen.add(script);
  if (script.includes("@ ")) sawAt++;
  if (script.includes(" from ")) sawFrom++;
  const segs = script.split(" | ");
  assert.match(segs[0], /^seed \d+$/, script);
  for (const seg of segs) {
    const base = seg.split(" @ ")[0];
    const op = base.split(" ")[0];
    assert.ok(KNOWN.has(op), `${op} in ${script}`);
    if (op === "backwards" && base.split(" ")[1]) {
      const p = Number(base.split(" ")[1]);
      assert.ok(p >= 0 && p <= 1, `backwards probability in range: ${seg}`);
    }
    if (op === "euclid") {
      const [, h, s] = base.split(" ").map((x) => Number(x) || x);
      assert.ok(Number(h) >= 1 && Number(h) <= Number(s) && Number(s) <= 16, seg);
    }
    if (op === "pat") assert.ok(EXAMPLE_PATTERNS.includes(base.split(" ")[1]), seg);
    if (op === "slice") {
      // `slice *N` needs a positive whole number; `slice *0.5` is dropped by gk.
      assert.ok(["*1", "*2", "/2", "/4"].includes(base.split(" ")[1]), seg);
    }
    if (op === "grid") assert.ok([1, 2, 4].includes(Number(base.split(" ")[1])), seg);
  }
  // Every generated script explains without an unknown-operator line or a
  // dropped statement (ranges included).
  const lines = explainScript(script, null);
  assert.ok(lines.every((l) => !l.includes("I don't know")), script);
  assert.ok(lines.every((l) => !l.includes("drops")), `${script}\n${lines.join("\n")}`);
  // A range goes only where it acts: not on a `slice` before its placement, and not on a
  // `grid` that a later pat/euclid/poly replaces.
  assert.ok(!/slice [^|]* @ /.test(script), `ranged slice before placement: ${script}`);
}
assert.ok(seen.size > 250, `examples vary across clicks (${seen.size} distinct of 300)`);
assert.ok(sawAt > 50, `examples sometimes use @ ranges (${sawAt} of 300)`);
assert.ok(sawFrom > 5, `examples sometimes use from ranges (${sawFrom} of 300)`);

// Explainer: per-segment, concrete numbers from a result, unknowns called out.
const lines = explainScript("seed 7 | grid 2 | pat tresillo | backwards 0.5", {
  beatMs: 500, grains: 2, seconds: 2.0,
  edits: [
    { place_ms: 0, source_ms: 0, reversed: false, len_ms: 250 },
    { place_ms: 500, source_ms: 500, reversed: true, len_ms: 250 },
  ],
});
assert.ok(lines[0].includes("seed 7") && lines[0].includes("same"), lines[0]);
assert.ok(lines[1].includes("grid 2") && lines[1].includes("1000 ms"), lines[1]);
assert.ok(lines[2].includes("tresillo"), lines[2]);
assert.ok(lines[3].includes("50%"), lines[3]);
assert.ok(lines[4].includes("2 grains") && lines[4].includes("1 of them reversed"), lines[4]);

const bad = explainScript("grid 1 | frobnicate 3 | backwards 2", null);
assert.ok(bad[1].includes("frobnicate") && bad[1].includes("dropped"), bad[1]);
assert.ok(bad[2].includes("0 to 1"), bad[2]);
assert.deepEqual(explainScript("", null), explainScript("  \n ", null));
assert.ok(explainScript("", null)[0].includes("empty"));

// Ranges: ranged statements explain with the range in plain words; bad or misused
// ranges say the statement is dropped (docs/language.md Ranges).
const rl = explainScript("grid 1 | pat tresillo | grid 4 @ 75..100 | backwards 0.5 @ 25..50", null);
assert.ok(rl[2].includes("75%") && rl[2].includes("100%"), rl[2]);
assert.ok(rl[3].includes("25%") && rl[3].includes("50%"), rl[3]);
const fr = explainScript("grid 1 @ 0..25 from 50..75", null);
assert.ok(fr[0].includes("0%") && fr[0].includes("25%") && fr[0].includes("50%") && fr[0].includes("75%"), fr[0]);
const units = explainScript("grid 4 @ 30s..45s | grid 4 @ 16b..32b | grid 1 @25..50", null);
assert.ok(units[0].includes("30 s") && units[0].includes("45 s"), units[0]);
assert.ok(units[1].includes("16") && units[1].includes("32"), units[1]);
assert.ok(units[2].includes("25%") && units[2].includes("50%"), units[2]);
assert.ok(explainScript("grid 1 @ 50..25", null)[0].includes("drops"), "reversed range dropped");
assert.ok(explainScript("grid 1 @ 25s..50b", null)[0].includes("drops"), "mixed units dropped");
assert.ok(explainScript("grid 1 from 0..25", null)[0].includes("drops"), "from without @ dropped");
assert.ok(explainScript("stretch 0.5 @ 25..50", null)[0].includes("drops"), "ranged stretch dropped");
assert.ok(explainScript("backwards 0.5 @ 25..50 from 50..75", null)[0].includes("drops"), "from on transform dropped");
// Static bounds and parser details that mirror gk-lang (docs/language.md Ranges): percent
// outside 0..100, negative edges, empty range, uppercase FROM (gk only knows lowercase from),
// `from` before `@` (gk accepts either order), glued @ and decimal edges without a leading digit.
assert.ok(explainScript("grid 1 @ 0..150", null)[0].includes("drops"), "percent past 100 dropped");
assert.ok(explainScript("grid 1 @ -5..50", null)[0].includes("drops"), "negative edge dropped");
assert.ok(explainScript("grid 1 @ 50..50", null)[0].includes("drops"), "empty range dropped");
assert.ok(explainScript("grid 1 @ 0..25 FROM 50..75", null)[0].includes("drops"), "uppercase FROM dropped");
assert.ok(explainScript("grid 1 @ 0..25 from 50..75 extra", null)[0].includes("drops"), "extra range token dropped");
const fb = explainScript("grid 1 from 50..75 @ 0..25", null)[0];
assert.ok(fb.includes("0%") && fb.includes("25%") && fb.includes("50%") && fb.includes("75%"), fb);
assert.ok(explainScript("grid 1 @ .25..50", null)[0].includes("0.25%"), "leading-dot decimal accepted");
assert.ok(explainScript("grid 1 @25..50", null)[0].includes("25%"), "glued @ accepted");

console.log("examples-explain.test: ok");
