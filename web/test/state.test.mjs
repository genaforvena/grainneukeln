// Node test for web/state.js: the share link round-trips, a bad hash is refused, takes are
// deduplicated and capped, and the saved script falls back when storage is empty.
import * as s from "../state.js";
import assert from "assert";

// Share link: the script survives the fragment, its hash is checked.
for (const script of ["seed 7 | grid 1 | pat tresillo", "a | b\nc 1", "unicode: é ♪ | mirror"]) {
  const link = s.shareLink("https://example.test/web/", script);
  const hash = link.slice(link.indexOf("#"));
  assert.equal(s.scriptFromHash(hash), script, script);
  assert.equal(s.hashScript(script), hash.slice(1, 9), "hash prefix is the script hash");
}
assert.equal(s.scriptFromHash("#deadbeef=nope"), null, "a hash that does not match its script is refused");
assert.equal(s.scriptFromHash(""), null);
assert.equal(s.scriptFromHash("#"), null);

// Takes: newest first, one per (script, wav), capped.
let takes = [];
for (let i = 0; i < 5; i++) takes = s.addTake(takes, { script: "s" + i, wavSha: "w" + i }, 3);
assert.deepEqual(takes.map((t) => t.script), ["s4", "s3", "s2"], "capped at 3, newest first");
takes = s.addTake(takes, { script: "s2", wavSha: "w2" }, 3);
assert.deepEqual(takes.map((t) => t.script), ["s2", "s4", "s3"], "a repeat moves to the front, no duplicate");

// Storage: saved script round-trips; empty storage gives the fallback; broken JSON is [].
const mem = new Map();
const storage = { getItem: (k) => (mem.has(k) ? mem.get(k) : null), setItem: (k, v) => mem.set(k, v) };
assert.equal(s.loadScript(storage, "fallback"), "fallback");
s.saveScript(storage, "kept");
assert.equal(s.loadScript(storage, "fallback"), "kept");
assert.deepEqual(s.loadTakes(storage), []);
s.saveTakes(storage, takes);
assert.deepEqual(s.loadTakes(storage), takes);
mem.set("gk.takes", "{not json");
assert.deepEqual(s.loadTakes(storage), [], "broken JSON reads as no takes");
assert.deepEqual(s.loadTakes(null), [], "no storage reads as no takes");

console.log("state.test: ok");
