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
for (let i = 0; i < 5; i++) takes = s.addTake(takes, { script: "s" + i, takeId: "w" + i }, 3);
assert.deepEqual(takes.map((t) => t.script), ["s4", "s3", "s2"], "capped at 3, newest first");
takes = s.addTake(takes, { script: "s2", takeId: "w2" }, 3);
assert.deepEqual(takes.map((t) => t.script), ["s2", "s4", "s3"], "a repeat moves to the front, no duplicate");
// The same script over two different sources is two takes, not one.
takes = s.addTake(takes, { script: "s2", takeId: "other" }, 3);
assert.equal(takes.filter((t) => t.script === "s2").length, 2, "one script over another WAV keeps both takes");

// Storage: saved script round-trips; empty storage gives the fallback; broken JSON is [].
const mem = new Map();
const storage = { getItem: (k) => (mem.has(k) ? mem.get(k) : null), setItem: (k, v) => mem.set(k, v) };
assert.equal(s.loadScript(storage, "fallback"), "fallback");
s.saveScript(storage, "kept");
assert.equal(s.loadScript(storage, "fallback"), "kept");
assert.deepEqual(s.loadTakes(storage), []);
s.saveTakes(storage, takes);
mem.set("gk.takes", JSON.stringify([{ script: "old", wavSha: "1a2b3c4d", grains: 1 }, { script: "new", takeId: "00ff", grains: 2 }]));
assert.deepEqual(s.loadTakes(storage).map((t) => t.script), ["new"], "takes saved before takeId are dropped");
s.saveTakes(storage, takes);
assert.deepEqual(s.loadTakes(storage), takes);
mem.set("gk.takes", "{not json");
assert.deepEqual(s.loadTakes(storage), [], "broken JSON reads as no takes");
assert.deepEqual(s.loadTakes(null), [], "no storage reads as no takes");

// URL links: YouTube hosts/forms are routed to the grabber; direct media URLs are not.
for (const u of ["https://www.youtube.com/watch?v=jNQXAC9IVRw", "https://youtu.be/jNQXAC9IVRw", "https://m.youtube.com/shorts/abc", "https://youtube.com/live/x", "https://music.youtube.com/watch?v=abc", "https://gaming.youtube.com/watch?v=abc", "https://www.youtube.com/embed/abc", "https://www.youtube-nocookie.com/embed/abc"]) {
  assert.equal(s.isYouTubeUrl(u), true, u);
}
for (const u of ["https://archive.org/download/testmp3testfile/mpthreetest.mp3", "https://example.test/video.mp4", "not a url", "https://www.youtube.com/feed/subscriptions"]) {
  assert.equal(s.isYouTubeUrl(u), false, u);
}
// Direct-fetch responses: media is handed to the decoder, web pages/JSON fall through.
for (const t of ["", "audio/wav", "video/mp4", "application/octet-stream", "AUDIO/MPEG", "audio/ogg; codecs=opus"]) {
  assert.equal(s.isDirectMediaType(t), true, JSON.stringify(t));
}
for (const t of ["text/html", "text/html; charset=utf-8", "application/json", "text/plain", "TEXT/HTML", "image/png", "application/xml", "application/pdf", "application/javascript"]) {
  assert.equal(s.isDirectMediaType(t), false, JSON.stringify(t));
}
assert.equal(s.mediaFilename("https://example.test/a/b/song.mp3?x=1"), "song.mp3");
assert.equal(s.mediaFilename("https://example.test/", "my clip.webm"), "my clip.webm");
assert.equal(s.mediaFilename("https://example.test/", "../../etc/passwd"), "passwd");

console.log("state.test: ok");
