// Node test for web/operators.js: every example the page cards and the
// default script show must be a statement gk accepts (novice PROGRAM #2602:
// the card said `backwards 2`, but backwards takes a probability 0..1, so
// that statement is dropped). Also: the explainer already calls a saved
// `backwards 2` dropped — pinned here so the fix stays honest both ways.
import { OP_TEXT, DEFAULT_SCRIPT } from "../operators.js";
import { explainScript } from "../explain.js";
import assert from "assert";
import { readFileSync } from "fs";

// The card for backwards names a probability in range, never an Nth grain.
const bw = OP_TEXT.backwards;
assert.ok(bw, "backwards card exists");
const m = bw.match(/backwards\s+([0-9.]+)/);
assert.ok(m, `backwards card shows an example argument: ${bw}`);
const p = Number(m[1]);
assert.ok(p >= 0 && p <= 1, `backwards example probability in 0..1: ${bw}`);
assert.ok(!/every Nth/i.test(bw), `no Nth-grain form promised: ${bw}`);
assert.ok(!bw.includes("backwards 2"), `backwards example is not the dropped form: ${bw}`);

// The default script (no-link, fresh tab) runs without a dropped statement.
assert.ok(!DEFAULT_SCRIPT.includes("backwards 2"), `default script: ${DEFAULT_SCRIPT}`);
const defaultLines = explainScript(DEFAULT_SCRIPT, null);
assert.ok(defaultLines.every((l) => !l.includes("dropped")), `default explains clean: ${defaultLines.join(" | ")}`);

// A saved old script with `backwards 2` still explains as dropped, not accepted.
const bad = explainScript("seed 7 | grid 1 | pat tresillo | backwards 2", null);
assert.ok(bad.some((l) => l.includes("backwards") && l.includes("0 to 1")), `backwards 2 called out: ${bad.join(" | ")}`);

// index.html must not teach the dropped form either (placeholder example).
const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
assert.ok(!html.includes("backwards 2"), "index.html has no backwards 2 example");

// Every operator gk's page shows has a card, and the cards teach the real syntax:
// grid N is beats per window (not a divisor), slice sets grain length, gain is the
// 16th operator (the page once showed an empty gain card and the explainer called it
// unknown).
const OPERATORS = [
  "grid", "slice", "pick", "euclid", "pat", "poly", "mute", "backwards",
  "mirror", "mix", "band", "gain", "ss", "speed", "snap", "stretch",
];
assert.deepEqual(Object.keys(OP_TEXT).sort(), [...OPERATORS].sort(), "every operator has card text");
assert.ok(OP_TEXT.grid.includes("grid 2") && !OP_TEXT.grid.includes("DIV"), `grid card: ${OP_TEXT.grid}`);
assert.ok(OP_TEXT.slice.includes("slice 250"), `slice card: ${OP_TEXT.slice}`);
assert.ok(OP_TEXT.gain.includes("gain 0.5"), `gain card: ${OP_TEXT.gain}`);
// The cards teach ranges too: @ and from appear in their examples.
assert.ok(OP_TEXT.grid.includes("@ 25..50") && OP_TEXT.grid.includes("from 50..75"), `grid card ranges: ${OP_TEXT.grid}`);
assert.ok(OP_TEXT.backwards.includes("@ 25..50"), `backwards card range: ${OP_TEXT.backwards}`);
assert.ok(OP_TEXT.mute.includes("@ 50..100"), `mute card range: ${OP_TEXT.mute}`);

// The explainer accepts gain (scale) and refuses gain 0, and describes stretch as
// moving grain starts rather than stretching the whole take.
const gainLines = explainScript("grid 1 | gain 0.5", null);
assert.ok(gainLines.every((l) => !l.includes("I don't know") && !l.includes("dropped")), gainLines.join(" | "));
assert.ok(gainLines[1].includes("gain 0.5") && gainLines[1].includes("scaled"), gainLines[1]);
assert.ok(explainScript("grid 1 | gain 0", null)[1].includes("dropped"), "gain 0 dropped");
const stretchLine = explainScript("grid 1 | stretch 0.7", null)[1];
assert.ok(stretchLine.includes("start times") && !stretchLine.includes("whole take"), stretchLine);

console.log("operators.test: ok");
