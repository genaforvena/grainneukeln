// The page: one source, one script, one worker. The worker owns the wasm module; this file
// owns the DOM, the saved script and the take history.
import { hashScript, addTake, loadScript, saveScript, loadTakes, saveTakes, shareLink, scriptFromHash, isYouTubeUrl, isDirectMediaType, mediaFilename } from "./state.js";
import { generateExample } from "./examples.js";
import { explainScript } from "./explain.js";
import { OP_TEXT, DEFAULT_SCRIPT } from "./operators.js";

const $ = (id) => document.getElementById(id);
const els = {
  drop: $("drop"), file: $("file"), sourceInfo: $("source-info"), url: $("url"), loadUrl: $("load-url"), script: $("script"),
  run: $("run"), auto: $("auto"), example: $("example"), share: $("share"), clear: $("clear"),
  status: $("status"), notes: $("notes"), player: $("player"), preview: $("preview"),
  previewTitle: $("preview-title"), timeline: $("timeline"), explain: $("explain"),
  dlWav: $("dl-wav"), dlGrains: $("dl-grains"), dlGk: $("dl-gk"), useSource: $("use-source"), outputInfo: $("output-info"),
  takes: $("takes"), operators: $("operators"),
};

const storage = (() => { try { return window.localStorage; } catch (e) { return null; } })();
const worker = new Worker("worker.js", { type: "module" });
let source = null;       // {name, videoUrl|null, isVideo}
let takes = loadTakes(storage);
let last = null;        // {wavUrl, wavBlob, grainsText, script, takeId, grains, seconds, edits, preview}
let sourceBeatMs = null;
let jobId = 0;
let sourceJob = 0;
let previewTimer = null;
let syncRaf = null;
const PREVIEW_DELAY_MS = 600;

init();

// Optional media grabber endpoint: `?grabber=https://host/grab` (saved in storage). A static
// GitHub Pages page cannot fetch YouTube/non-CORS hosts itself; the grabber POSTs {url} and
// answers with the media bytes (or JSON {error}). Direct CORS-permitting media URLs skip it.
const urlParam = new URLSearchParams(location.search).get("grabber");
const GRABBER = (urlParam && urlParam.trim()) || (storage && storage.getItem("gk.grabber")) || "";
if (urlParam && urlParam.trim() && storage) { try { storage.setItem("gk.grabber", urlParam.trim()); } catch (e) {} }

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
  els.useSource.addEventListener("click", useMixAsSource);
  els.drop.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); els.file.click(); } });
  els.file.addEventListener("change", () => els.file.files[0] && loadSource(els.file.files[0]));
  els.loadUrl.addEventListener("click", () => loadUrl(els.url.value));
  els.url.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); loadUrl(els.url.value); } });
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
  els.useSource.disabled = true;
}

// Load a pasted http(s) link. A direct media URL that permits CORS (e.g. archive.org) is fetched
// in-page. YouTube and non-CORS hosts go to the configured grabber endpoint, which returns the
// media bytes (audio-only links load as audio; a video container keeps the picture preview).
// A link neither path can fetch shows a plain note, never a silent fallback.
async function loadUrl(raw) {
  const text = (raw || "").trim();
  if (!/^https?:\/\//i.test(text)) {
    setStatus("Enter an http:// or https:// link.");
    return;
  }
  clearTimeout(previewTimer); previewTimer = null;
  setStatus(`Fetching ${text} ...`);
  let directNonMedia = false;
  if (!isYouTubeUrl(text)) {
    try {
      const res = await fetch(text);
      if (res.ok) {
        const type = (res.headers.get("content-type") || "").split(";")[0].trim();
        if (isDirectMediaType(type)) {
          const blob = await res.blob();
          const name = mediaFilename(text, res.headers.get("x-gk-filename"));
          await loadSource(new File([blob], name, { type: type || blob.type }));
          return;
        }
        directNonMedia = true;
      }
    } catch (e) { /* CORS or network: try the grabber below */ }
  }
  if (!GRABBER) {
    setStatus(isYouTubeUrl(text)
      ? "YouTube links need a media grabber: a static browser page cannot download them. Download with gk (or another tool) and drop the file here, or open this page with ?grabber=<grabber URL>."
      : directNonMedia
        ? "This link answered with a web page or text, not media. Paste a direct audio/video link, download the media and drop the file here, or open this page with ?grabber=<grabber URL>."
        : "Could not fetch this link directly in the browser (CORS or network) and no grabber is configured. Download the media and drop the file here, or open this page with ?grabber=<grabber URL>.");
    return;
  }
  try {
    const res = await fetch(GRABBER, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ url: text }),
    });
    const type = (res.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
    if (!res.ok || type === "application/json" || !isDirectMediaType(type)) {
      let detail = "";
      try {
        const body = await res.text();
        try { const j = JSON.parse(body); detail = j.error || j.message || body; } catch (e) { detail = body; }
      } catch (e) { detail = ""; }
      setStatus(`Could not grab ${text}: ${detail || `grabber answered ${res.status}`}.`);
      return;
    }
    const blob = await res.blob();
    const name = mediaFilename(text, res.headers.get("x-gk-filename"));
    await loadSource(new File([blob], name, { type: type || blob.type }));
  } catch (e) {
    setStatus(`Could not grab ${text}: ${e && e.message ? e.message : e}.`);
  }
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
  const wavBlob = new Blob([wav], { type: "audio/wav" });
  const wavUrl = URL.createObjectURL(wavBlob);
  const script = els.script.value;
  const preview = !!msg.preview;
  const previewSecs = msg.preview_ms != null ? Math.round(msg.preview_ms / 1000) : null;
  const grainsText = msg.edits
    .map((e) => `${e.place_ms} ${e.source_ms} ${e.reversed ? "reversed" : "forward"}`)
    .join("\n") + "\n";
  last = { wavUrl, wavBlob, grainsText, script, grains: msg.grains, seconds: msg.seconds, edits: msg.edits || [], takeId: await takeId(wav), preview };
  els.player.src = wavUrl;
  els.player.play().catch(() => {});
  if (source && source.isVideo) { drawTimeline(last.edits, msg.seconds); startPictureSync(); } else { stopPictureSync(); }
  els.outputInfo.textContent =
    `${msg.grains} grains, ${(wav.length / 1048576).toFixed(2)} MB WAV, rendered in ${msg.render_ms} ms` +
    (preview ? ` — Preview · first ${previewSecs} s of the take (Run renders the whole track)` : "");
  els.useSource.disabled = preview;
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

// Take the current full take's WAV and decode + analyse it again as a fresh source.
// loadSource sends the bytes to the worker's `load`, so beat detection runs on the mix
// itself, not on the original source's analysis. A preview is only a snippet and cannot
// become the source.
function useMixAsSource() {
  if (!last || last.preview) return;
  const name = `mix-${last.takeId.slice(0, 8)}.wav`;
  const file = new File([last.wavBlob], name, { type: "audio/wav" });
  clearTimeout(previewTimer);
  previewTimer = null;
  clearOutput();
  setStatus("Analysing mix as a new source...");
  loadSource(file);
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
    const rawMs = live.reversed ? live.source_ms + (live.len_ms || 0) - offsetMs : live.source_ms + offsetMs;
    const dur = els.preview.duration;
    // The take can outrun the clip (repeat/stretch): wrap the source time so the picture
    // keeps moving through the clip instead of freezing on its last frame. Before metadata
    // loads (`dur` NaN) the unwrapped target is the best estimate.
    let target = rawMs / 1000;
    if (Number.isFinite(dur) && dur > 0) {
      target = ((target % dur) + dur) % dur;
      target = Math.min(target, Math.max(0, dur - 0.05));
    } else {
      target = Math.max(0, target);
    }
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
