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

console.log("operators.test: ok");
