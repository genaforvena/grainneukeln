// The render worker: owns the wasm module (WebGk) and runs one job at a time, so a long
// render never freezes the editor. Messages in: {type: "load", name, bytes} / {type: "eval", script}.
// Messages out: {type: "loaded" | "rendered" | "failed", ...} echoing `id`.
import init, { WebGk } from "./pkg/gk_web.js";

let gk = null;
let ready = init();

self.onmessage = async (e) => {
  const msg = e.data;
  await ready;
  if (!gk) gk = new WebGk();
  const reply = (type, payload) => self.postMessage(Object.assign({ type, id: msg.id }, payload));
  try {
    if (msg.type === "load") {
      const result = JSON.parse(gk.load(msg.name, new Uint8Array(msg.bytes)));
      reply(result.ok ? "loaded" : "failed", result);
    } else if (msg.type === "eval") {
      const t0 = performance.now();
      // A preview renders only the take's start (the page's auto-preview on a long source);
      // Run sends a full eval and gets the CLI's bytes. Both carry the flag back for labelling.
      const result = JSON.parse(msg.preview ? gk.eval_preview(msg.script) : gk.eval(msg.script));
      result.render_ms = Math.round(performance.now() - t0);
      reply(result.ok ? "rendered" : "failed", result);
    } else if (msg.type === "operators") {
      reply("operators", { operators: JSON.parse(WebGk.operators()) });
    }
  } catch (err) {
    reply("failed", { ok: false, error: String(err && err.message ? err.message : err) });
  }
};
