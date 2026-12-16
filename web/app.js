// The page: one source, one script, one worker. The worker owns the wasm module; this file
// owns the DOM, the saved script and the take history.
import { hashScript, addTake, loadScript, saveScript, loadTakes, saveTakes, shareLink, scriptFromHash } from "./state.js";
import { generateExample } from "./examples.js";
import { explainScript } from "./explain.js";

// The no-link default; "An example" generates fresh scripts (web/examples.js).

// One line per operator for the panel; a name with no line shows just the name.
const OP_TEXT = {
  grid: "place grains on the beat grid: grid DIV (1 = beats, 2 = halves)",
  slice: "cut the source into windows of N beats: slice *1 (or /2)",
  pick: "choose among the placements: pick random",
  euclid: "Euclidean rhythm: euclid HITS STEPS",
  pat: "a named pattern: pat tresillo (bembe, son, ...)",
  poly: "two rhythms against each other: poly 4 against 3",
  mute: "drop the grains on listed beats: mute 1 3",
  backwards: "reverse every Nth grain: backwards 2",
  mirror: "reflect the placements in the cycle: mirror",
  mix: "mix a second source: mix ... (see docs/language.md)",
  band: "band-pass the grains: band LOW HIGH",
  ss: "speed of the grains: ss 0.9 (legacy name)",
  speed: "speed of the grains: speed 0.9",
  snap: "stretch each grain to the slot: snap",
  stretch: "whole-take stretch: stretch 1.3",
};

const $ = (id) => document.getElementById(id);
const els = {
  drop: $("drop"), file: $("file"), sourceInfo: $("source-info"), script: $("script"),
  run: $("run"), auto: $("auto"), example: $("example"), share: $("share"), clear: $("clear"),
  status: $("status"), notes: $("notes"), player: $("player"), preview: $("preview"),
  previewTitle: $("preview-title"), timeline: $("timeline"), explain: $("explain"),
  dlWav: $("dl-wav"), dlGrains: $("dl-grains"), dlGk: $("dl-gk"), outputInfo: $("output-info"),
  takes: $("takes"), operators: $("operators"),
};

const storage = (() => { try { return window.localStorage; } catch (e) { return null; } })();
const worker = new Worker("worker.js", { type: "module" });
let source = null;       // {name, videoUrl|null, isVideo}
let takes = loadTakes(storage);
let last = null;        // {wavUrl, grainsText, script, takeId, grains, seconds, edits}
let sourceBeatMs = null;
let jobId = 0;
let sourceJob = 0;
let previewTimer = null;
let syncRaf = null;
const PREVIEW_DELAY_MS = 600;
const DEFAULT_SCRIPT = "seed 7 | grid 1 | pat tresillo";

init();

function init() {
  const fromLink = scriptFromHash(location.hash);
  const badLink = fromLink == null && location.hash.length > 1;
  els.script.value = fromLink != null ? fromLink : badLink ? DEFAULT_SCRIPT : loadScript(storage, DEFAULT_SCRIPT);
  if (badLink) setStatusAfterInit("That share link could not be read; showing the default script instead.");
  if (fromLink != null) saveScript(storage, fromLink);
  updateExplain(null);
  renderTakes();
  els.script.addEventListener("input", () => {
    saveScript(storage, els.script.value);
    updateExplain(last && last.script === els.script.value ? lastResult(last) : null);
    armPreview();
  });
  els.auto.addEventListener("change", () => { if (!els.auto.checked) { clearTimeout(previewTimer); previewTimer = null; } });
function armPreview() {
    clearTimeout(previewTimer);
    if (els.auto.checked && source) previewTimer = setTimeout(() => { if (els.auto.checked) run(true); }, PREVIEW_DELAY_MS);
  }
  els.script.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter") { e.preventDefault(); run(); }
  });
  els.run.addEventListener("click", run);
  els.drop.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); els.file.click(); } });
  els.file.addEventListener("change", () => els.file.files[0] && loadSource(els.file.files[0]));
  ["dragenter", "dragover"].forEach((t) => els.drop.addEventListener(t, (e) => { e.preventDefault(); els.drop.classList.add("over"); }));
  ["dragleave", "drop"].forEach((t) => els.drop.addEventListener(t, (e) => { e.preventDefault(); els.drop.classList.remove("over"); }));
  els.drop.addEventListener("drop", (e) => {
    const f = e.dataTransfer.files[0];
    if (!f) return;
    // A pasted path is not readable from the page; only a file object is.
    loadSource(f);
  });
  els.example.addEventListener("click", () => {
    els.script.value = generateExample();
    saveScript(storage, els.script.value);
    updateExplain(null);
    run(true);
  });
  els.share.addEventListener("click", async () => {
    const link = shareLink(location.href.split("#")[0], els.script.value);
    try {
      await navigator.clipboard.writeText(link);
      setStatus("Share link copied: " + link);
    } catch (e) {
      setStatus(link);
    }
  });
  els.clear.addEventListener("click", () => {
    clearTimeout(previewTimer); previewTimer = null;
    els.script.value = "";
    saveScript(storage, "");
    setStatus("");
    els.notes.replaceChildren();
    updateExplain(null);
  });
  worker.onmessage = onWorker;
  worker.postMessage({ type: "operators", id: ++jobId });
}

function onWorker(e) {
  const msg = e.data;
  if (msg.type === "operators") {
    els.operators.replaceChildren(...msg.operators.flatMap((name) => {
      const dt = document.createElement("dt"); dt.textContent = name;
      const dd = document.createElement("dd"); dd.textContent = OP_TEXT[name] || "";
      return [dt, dd];
    }));
  } else if (msg.type === "loaded") {
    if (msg.id !== sourceJob) return;
    sourceBeatMs = msg.beat_ms;
    els.sourceInfo.textContent = `${source.name} (${msg.seconds.toFixed(1)} s, beat ${Math.round(msg.beat_ms)} ms).`;
    setStatus("Source ready. Run the script.");
    if (msg.seconds > 300) noteOnce(`Long source (${Math.round(msg.seconds)} s): the browser holds the decoded audio in memory; a very long source may run out.`);
    updateExplain(last ? lastResult(last) : null);
    if (els.auto.checked) run(true);
  } else if (msg.type === "rendered") {
    if (msg.id !== jobId) return;
    show(msg);
  } else if (msg.type === "failed") {
    clearOutput();
    setStatus("");
    els.notes.replaceChildren(...(msg.notes || []).map((n) => Object.assign(document.createElement("li"), { textContent: n })));
    if (msg.error) els.notes.appendChild(Object.assign(document.createElement("li"), { textContent: msg.error }));
    if (!msg.notes || !msg.notes.length) setStatus(msg.error || "failed");
    updateExplain(null);
  }
}

let noted = false;
function noteOnce(text) {
  if (noted) return;
  noted = true;
  els.notes.appendChild(Object.assign(document.createElement("li"), { textContent: text }));
}

function setStatusAfterInit(text) { queueMicrotask(() => setStatus(text)); }

function lastResult(t) {
  if (!t) return null;
  return { beatMs: sourceBeatMs, grains: t.grains, seconds: t.seconds, edits: t.edits };
}

function updateExplain(result) {
  if (!els.explain) return;
  const script = els.script ? els.script.value : "";
  const res = result && result.beatMs == null && sourceBeatMs != null ? { ...result, beatMs: sourceBeatMs } : result;
  els.explain.replaceChildren(...explainScript(script, res).map((line) => {
    const li = document.createElement("li"); li.textContent = line; return li;
  }));
}

function clearOutput() {
  if (last && last.wavUrl) URL.revokeObjectURL(last.wavUrl);
  last = null;
  els.player.removeAttribute("src");
  els.player.load();
  els.outputInfo.textContent = "";
  stopPictureSync();
  els.timeline.replaceChildren();
  for (const el of [els.dlWav, els.dlGrains, els.dlGk]) { el.removeAttribute("href"); el.classList.add("disabled"); }
}

async function loadSource(file) {
  const isVideo = file.type.startsWith("video/") || /\.(mp4|mov|webm|mkv)$/i.test(file.name);
  const isWav = file.type === "audio/wav" || file.type === "audio/x-wav" || /\.wav$/i.test(file.name);
  sourceBeatMs = null;
  els.sourceInfo.textContent = `${file.name} (${(file.size / 1048576).toFixed(1)} MB) loading...`;
  stopPictureSync();
  if (source && source.videoUrl) URL.revokeObjectURL(source.videoUrl);
  source = null;
  if (isVideo) {
    const videoUrl = URL.createObjectURL(file);
    els.preview.src = videoUrl;
    els.preview.hidden = false;
    els.previewTitle.hidden = false;
    els.timeline.hidden = false;
    try {
      const buf = await file.arrayBuffer();
      const wav = await videoAudioWav(buf);
      source = { name: file.name, videoUrl, isVideo: true };
      sourceJob = ++jobId;
      worker.postMessage({ type: "load", id: sourceJob, name: "video-audio.wav", bytes: wav }, [wav]);
    } catch (e) {
      els.preview.hidden = true; els.previewTitle.hidden = true; els.timeline.hidden = true;
      URL.revokeObjectURL(videoUrl);
      setStatus(`Cannot use this video's audio in this browser: ${e && e.message ? e.message : e}. Try a WAV, or a video with a browser-decodable track.`);
    }
    return;
  }
  els.preview.hidden = true; els.previewTitle.hidden = true; els.timeline.hidden = true;
  if (!isWav) {
    try {
      const buf = await file.arrayBuffer();
      const wav = await videoAudioWav(buf);
      source = { name: file.name, videoUrl: null, isVideo: false };
      sourceJob = ++jobId;
      worker.postMessage({ type: "load", id: sourceJob, name: "decoded.wav", bytes: wav }, [wav]);
    } catch (e) {
      els.sourceInfo.textContent = `${file.name}: cannot decode this file in this browser (${e && e.message ? e.message : e}). Try a WAV, or an mp3/ogg/flac/m4a this browser supports.`;
      setStatus(`Cannot use ${file.name} in this browser: ${e && e.message ? e.message : e}.`);
    }
    return;
  }
  const buf = await file.arrayBuffer();
  source = { name: file.name, videoUrl: null, isVideo: false };
  sourceJob = ++jobId;
  worker.postMessage({ type: "load", id: sourceJob, name: file.name, bytes: buf }, [buf]);
}

// Decode a video file's audio track in the page and re-encode it as 16-bit PCM WAV,
// so the worker's existing WAV path analyses it unchanged.
async function videoAudioWav(arrayBuffer) {
  const ctx = new AudioContext();
  try {
    const audio = await ctx.decodeAudioData(arrayBuffer.slice(0));
    return audioBufferToWav16(audio);
  } finally { ctx.close().catch(() => {}); }
}

function audioBufferToWav16(audio) {
  const channels = Math.min(2, audio.numberOfChannels);
  const length = audio.length;
  const rate = audio.sampleRate;
  const block = channels * 2;
  const bytes = new Uint8Array(44 + length * block);
  const view = new DataView(bytes.buffer);
  const header = (off, s) => { for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i)); };
  header(0, "RIFF"); view.setUint32(4, 36 + length * block, true); header(8, "WAVEfmt ");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, channels, true);
  view.setUint32(24, rate, true); view.setUint32(28, rate * block, true);
  view.setUint16(32, block, true); view.setUint16(34, 16, true);
  header(36, "data"); view.setUint32(40, length * block, true);
  const chans = [];
  for (let c = 0; c < channels; c++) chans.push(audio.getChannelData(c));
  let p = 44;
  for (let i = 0; i < length; i++) {
    for (let c = 0; c < channels; c++) {
      const s = Math.max(-1, Math.min(1, chans[c][i]));
      view.setInt16(p, Math.round(s < 0 ? s * 0x8000 : s * 0x7fff), true);
      p += 2;
    }
  }
  return bytes.buffer;
}

// `preview` renders only the take's start (auto-preview, source load, "An example");
// Run (button/Ctrl+Enter) always renders the full take. A preview is labelled and is
// never downloadable or saved as a take — it is a snippet, not the take.
function run(previewArg) {
  const preview = previewArg === true; // the Run button's click passes an event here; only literal true previews
  clearTimeout(previewTimer);
  previewTimer = null;
  if (!source) { setStatus("Drop a WAV first."); return; }
  els.notes.replaceChildren();
  setStatus(preview ? "Rendering preview..." : "Rendering...");
  jobId++;
  worker.postMessage({ type: "eval", id: jobId, script: els.script.value, preview: !!preview });
}

async function show(msg) {
  const wav = base64ToBytes(msg.wav);
  if (last && last.wavUrl) URL.revokeObjectURL(last.wavUrl);
  const wavUrl = URL.createObjectURL(new Blob([wav], { type: "audio/wav" }));
  const script = els.script.value;
  const preview = !!msg.preview;
  const previewSecs = msg.preview_ms != null ? Math.round(msg.preview_ms / 1000) : null;
  const grainsText = msg.edits
    .map((e) => `${e.place_ms} ${e.source_ms} ${e.reversed ? "reversed" : "forward"}`)
    .join("\n") + "\n";
  last = { wavUrl, grainsText, script, grains: msg.grains, seconds: msg.seconds, edits: msg.edits || [], takeId: await takeId(wav), preview };
  els.player.src = wavUrl;
  els.player.play().catch(() => {});
  if (source && source.isVideo) { drawTimeline(last.edits, msg.seconds); startPictureSync(); } else { stopPictureSync(); }
  els.outputInfo.textContent =
    `${msg.grains} grains, ${(wav.length / 1048576).toFixed(2)} MB WAV, rendered in ${msg.render_ms} ms` +
    (preview ? ` — Preview · first ${previewSecs} s of the take (Run renders the whole track)` : "");
  if (preview) {
    // A snippet is not a take: no WAV/grain downloads, no history entry (Run does both).
    for (const el of [els.dlWav, els.dlGrains]) { el.removeAttribute("href"); el.classList.add("disabled"); }
    setDownload(els.dlGk, textUrl(script + "\n"), "take.gk");
  } else {
    setDownload(els.dlWav, wavUrl, "take.wav");
    setDownload(els.dlGrains, textUrl(grainsText), "take.grains.txt");
    setDownload(els.dlGk, textUrl(script + "\n"), "take.gk");
  }
  els.notes.replaceChildren(...(msg.notes || []).map((n) => Object.assign(document.createElement("li"), { textContent: n })));
  setStatus(preview ? `Preview: ${hashScript(script)}.` : `Done: ${hashScript(script)}.`);
  updateExplain(lastResult(last));
  if (!preview) {
    takes = addTake(takes, { script, takeId: last.takeId, grains: msg.grains, seconds: msg.seconds, at: Date.now() });
    saveTakes(storage, takes);
    renderTakes();
  }
}
// Picture preview: while the take audio plays, the video shows the grain being heard.
// Forward grains play from source_ms; reversed grains step backwards frame by frame
// (throttled) — a video element cannot play backwards, so the seek does the work.
function drawTimeline(edits, seconds) {
  els.timeline.replaceChildren();
  const totalMs = Math.max(1, Math.round((seconds || 0) * 1000));
  const sorted = edits.slice().sort((a, b) => a.place_ms - b.place_ms);
  sorted.forEach((e, i) => {
    const end = i + 1 < sorted.length ? sorted[i + 1].place_ms : totalMs;
    const b = document.createElement("button");
    b.className = "grain" + (e.reversed ? " rev" : "");
    b.style.left = `${(e.place_ms / totalMs) * 100}%`;
    b.style.width = `${Math.max(0.3, ((end - e.place_ms) / totalMs) * 100)}%`;
    b.title = `${e.place_ms} ms <- ${e.source_ms == null ? "silence" : e.source_ms + " ms"}${e.reversed ? " reversed" : ""}`;
    b.dataset.place = String(e.place_ms);
    b.addEventListener("click", () => { els.player.currentTime = e.place_ms / 1000; });
    els.timeline.appendChild(b);
  });
}

function stopPictureSync() {
  if (syncRaf != null) cancelAnimationFrame(syncRaf);
  syncRaf = null;
  if (!els.preview.paused) els.preview.pause();
}

function startPictureSync() {
  stopPictureSync();
  const step = () => {
    if (!last || !source || !source.isVideo) return;
    syncRaf = requestAnimationFrame(step);
    if (els.player.paused || els.player.ended) { if (!els.preview.paused) els.preview.pause(); return; }
    const tMs = els.player.currentTime * 1000;
    const live = liveGrain(tMs);
    markLive(live ? live.place_ms : null);
    if (!live || live.source_ms == null) { if (!els.preview.paused) els.preview.pause(); return; }
    const offsetMs = tMs - live.place_ms;
    const targetMs = live.reversed ? live.source_ms + (live.len_ms || 0) - offsetMs : live.source_ms + offsetMs;
    const dur = els.preview.duration;
    if (Number.isFinite(dur) && dur > 0 && targetMs / 1000 >= dur - 0.05) {
      // The take outruns the clip: loop the picture so it does not freeze on its last frame.
      els.preview.currentTime = 0;
      if (!els.preview.paused) { /* keep playing from the loop point */ }
    }
    const target = Math.max(0, Math.min(Number.isFinite(dur) && dur > 0 ? dur - 0.05 : targetMs / 1000, targetMs / 1000));
    if (live.reversed) {
      if (!els.preview.paused) els.preview.pause();
      if (Math.abs(els.preview.currentTime - target) > 0.04) els.preview.currentTime = target;
    } else {
      if (Math.abs(els.preview.currentTime - target) > 0.4) els.preview.currentTime = target;
      if (els.preview.paused && els.preview.currentTime < (dur || Infinity) - 0.1) els.preview.play().catch(() => {});
    }
  };
  syncRaf = requestAnimationFrame(step);
}

function liveGrain(tMs) {
  if (!last) return null;
  let best = null;
  for (const e of last.edits) { if (e.place_ms <= tMs && (!best || e.place_ms > best.place_ms)) best = e; }
  return best;
}

function markLive(placeMs) {
  els.timeline.querySelectorAll(".grain").forEach((b) => { b.classList.toggle("live", placeMs != null && Number(b.dataset.place) === placeMs); });
}

function setDownload(el, href, name) {
  el.href = href;
  el.download = name;
  el.classList.remove("disabled");
}

function textUrl(text) {
  return URL.createObjectURL(new Blob([text], { type: "text/plain" }));
}

function renderTakes() {
  els.takes.replaceChildren(...takes.map((t) => {
    const li = document.createElement("li");
    const code = document.createElement("code");
    const when = new Date(t.at || 0).toLocaleTimeString();
    code.textContent = `${t.script.length > 60 ? t.script.slice(0, 60) + "…" : t.script} — ${when}, ${t.grains} grains`;
    const again = document.createElement("button");
    again.textContent = "reload";
    again.addEventListener("click", () => { els.script.value = t.script; saveScript(storage, t.script); run(); });
    li.append(again, code);
    return li;
  }));
}

function setStatus(text) { els.status.textContent = text; }

function base64ToBytes(text) {
  const bin = atob(text);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

// A short identity for a take: the first 8 bytes of SHA-256 of the whole WAV, 16 hex digits.
async function takeId(bytes) {
  const h = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return [...h.slice(0, 8)].map((b) => b.toString(16).padStart(2, "0")).join("");
}
