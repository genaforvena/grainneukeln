// The page: one source, one script, one worker. The worker owns the wasm module; this file
// owns the DOM, the saved script and the take history.
import { hashScript, addTake, loadScript, saveScript, loadTakes, saveTakes, shareLink, scriptFromHash } from "./state.js";

const EXAMPLES = [
  "seed 7 | grid 1 | pat tresillo",
  "seed 1 | slice *1 | grid 2 | pick random",
  "seed 3 | grid 1 | euclid 5 8 | backwards 2",
  "seed 2 | grid 1 | poly 4 against 3 | snap",
];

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
  status: $("status"), notes: $("notes"), player: $("player"),
  dlWav: $("dl-wav"), dlGrains: $("dl-grains"), dlGk: $("dl-gk"), outputInfo: $("output-info"),
  takes: $("takes"), operators: $("operators"),
};

const storage = (() => { try { return window.localStorage; } catch (e) { return null; } })();
const worker = new Worker("worker.js", { type: "module" });
let source = null;       // {name}
let takes = loadTakes(storage);
let last = null;        // {wavUrl, grainsText, script, takeId, grains, seconds}
let jobId = 0;
let sourceJob = 0;
let previewTimer = null;
const PREVIEW_DELAY_MS = 600;

init();

function init() {
  const fromLink = scriptFromHash(location.hash);
  els.script.value = fromLink != null ? fromLink : loadScript(storage, EXAMPLES[0]);
  if (fromLink != null) saveScript(storage, fromLink);
  renderTakes();
  els.script.addEventListener("input", () => {
    saveScript(storage, els.script.value);
    armPreview();
  });
  els.auto.addEventListener("change", () => { if (!els.auto.checked) { clearTimeout(previewTimer); previewTimer = null; } });
function armPreview() {
    clearTimeout(previewTimer);
    if (els.auto.checked && source) previewTimer = setTimeout(() => { if (els.auto.checked) run(); }, PREVIEW_DELAY_MS);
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
    els.script.value = EXAMPLES[Math.floor(Math.random() * EXAMPLES.length)];
    saveScript(storage, els.script.value);
    run();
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
    els.sourceInfo.textContent = `${source.name} (${msg.seconds.toFixed(1)} s, beat ${Math.round(msg.beat_ms)} ms).`;
    setStatus("Source ready. Run the script.");
    if (msg.seconds > 300) noteOnce(`Long source (${Math.round(msg.seconds)} s): the browser holds the decoded audio in memory; a very long source may run out.`);
    if (els.auto.checked) run();
  } else if (msg.type === "rendered") {
    if (msg.id !== jobId) return;
    show(msg);
  } else if (msg.type === "failed") {
    setStatus("");
    els.notes.replaceChildren(...(msg.notes || []).map((n) => Object.assign(document.createElement("li"), { textContent: n })));
    if (msg.error) els.notes.appendChild(Object.assign(document.createElement("li"), { textContent: msg.error }));
    if (!msg.notes || !msg.notes.length) setStatus(msg.error || "failed");
  }
}

let noted = false;
function noteOnce(text) {
  if (noted) return;
  noted = true;
  els.notes.appendChild(Object.assign(document.createElement("li"), { textContent: text }));
}

function loadSource(file) {
  const bytes = file.arrayBuffer();
  bytes.then((buf) => {
    source = { name: file.name };
    els.sourceInfo.textContent = `${file.name} (${(file.size / 1048576).toFixed(1)} MB) loading...`;
    sourceJob = ++jobId;
    worker.postMessage({ type: "load", id: sourceJob, name: file.name, bytes: buf }, [buf]);
  });
}

function run() {
  clearTimeout(previewTimer);
  previewTimer = null;
  if (!source) { setStatus("Drop a WAV first."); return; }
  els.notes.replaceChildren();
  setStatus("Rendering...");
  jobId++;
  worker.postMessage({ type: "eval", id: jobId, script: els.script.value });
}

async function show(msg) {
  const wav = base64ToBytes(msg.wav);
  if (last && last.wavUrl) URL.revokeObjectURL(last.wavUrl);
  const wavUrl = URL.createObjectURL(new Blob([wav], { type: "audio/wav" }));
  const script = els.script.value;
  const grainsText = msg.edits
    .map((e) => `${e.place_ms} ${e.source_ms} ${e.reversed ? "reversed" : "forward"}`)
    .join("\n") + "\n";
  last = { wavUrl, grainsText, script, grains: msg.grains, seconds: msg.seconds, takeId: await takeId(wav) };
  els.player.src = wavUrl;
  els.player.play().catch(() => {});
  els.outputInfo.textContent = `${msg.grains} grains, ${(wav.length / 1048576).toFixed(2)} MB WAV, rendered in ${msg.render_ms} ms`;
  setDownload(els.dlWav, wavUrl, "take.wav");
  setDownload(els.dlGrains, textUrl(grainsText), "take.grains.txt");
  setDownload(els.dlGk, textUrl(script + "\n"), "take.gk");
  els.notes.replaceChildren(...(msg.notes || []).map((n) => Object.assign(document.createElement("li"), { textContent: n })));
  setStatus(`Done: ${hashScript(script)}.`);
  takes = addTake(takes, { script, takeId: last.takeId, grains: msg.grains, seconds: msg.seconds, at: Date.now() });
  saveTakes(storage, takes);
  renderTakes();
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
