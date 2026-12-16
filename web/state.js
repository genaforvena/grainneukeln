// The page's small state helpers, kept out of app.js so they can be tested in node:
// a script hash for the share link, the take history, the saved script.

const STORE_SCRIPT = "gk.script";
const STORE_HASHES = "gk.takes";

// FNV-1a 32-bit over UTF-16 code units, as 8 hex digits: short enough for a URL fragment,
// stable across engines, and not a security hash (the link only carries the script text).
export function hashScript(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, "0");
}

// A take is {script, takeId, grains, seconds, at}: the newest first, capped. takeId is a SHA-256
// prefix of the WAV, so the same script over different sources is a different take.
export function addTake(takes, take, cap) {
  const key = (t) => t.script + "\n" + t.takeId;
  const rest = takes.filter((t) => key(t) !== key(take));
  return [take].concat(rest).slice(0, cap || 20);
}

export function loadScript(storage, fallback) {
  const saved = storage && storage.getItem(STORE_SCRIPT);
  return saved != null ? saved : fallback;
}

export function saveScript(storage, text) {
  if (storage) storage.setItem(STORE_SCRIPT, text);
}

export function loadTakes(storage) {
  if (!storage) return [];
  try {
    const raw = JSON.parse(storage.getItem(STORE_HASHES) || "[]");
    // Entries from before takeId carried a 4 KB FNV hash as wavSha: not comparable, so dropped.
    return Array.isArray(raw) ? raw.filter((t) => t && typeof t.takeId === "string") : [];
  } catch (e) {
    return [];
  }
}

export function saveTakes(storage, takes) {
  if (storage) storage.setItem(STORE_HASHES, JSON.stringify(takes));
}

// The share link: the script in the fragment (never sent to a server) next to its hash.
export function shareLink(base, script) {
  return base + "#" + hashScript(script) + "=" + encodeURIComponent(script);
}

export function scriptFromHash(hash) {
  const m = /^#([0-9a-f]{8})=(.*)$/.exec(hash || "");
  if (!m) return null;
  let script;
  try { script = decodeURIComponent(m[2]); } catch { return null; }
  return hashScript(script) === m[1] ? script : null;
}

// Whether a direct-fetched 2xx response body is media we can hand to the decoder, judged by its
// Content-Type. An absent header is accepted: some CORS media hosts omit it, and the fetched
// bytes still decode. HTML, JSON and other text bodies are pages or error documents, so the
// caller falls through to the grabber or a plain refusal note instead of decoding them.
export function isDirectMediaType(type) {
  const t = (type || "").split(";")[0].trim().toLowerCase();
  if (!t) return true; // absent header: some CORS media hosts omit it, bytes still decode
  return t.startsWith("audio/") || t.startsWith("video/") || t === "application/octet-stream";
}

// YouTube watch/short links cannot be fetched by a static page (CORS and bot checks): they
// go to the optional grabber endpoint instead of an in-page fetch.
export function isYouTubeUrl(url) {
  try {
    const u = new URL(url);
    const host = u.hostname.toLowerCase().replace(/^www\.|^m\./, "");
    if (host === "youtu.be") return true;
    if (host === "youtube.com" || host.endsWith(".youtube.com") || host === "youtube-nocookie.com" || host.endsWith(".youtube-nocookie.com")) {
      return u.pathname === "/watch" || u.pathname.startsWith("/shorts/") || u.pathname.startsWith("/live/") || u.pathname.startsWith("/embed/");
    }
    return false;
  } catch {
    return false;
  }
}

// A filename for media fetched from a URL: the grabber's header wins, otherwise the last path
// segment; never a path (separators become '_').
export function mediaFilename(url, headerName) {
  const clean = (name) => {
    let decoded = name;
    try { decoded = decodeURIComponent(name); } catch {}
    const base = decoded.split(/[\\/]/).pop().replace(/[\0-\x1f]/g, "").trim();
    return base && base !== "." && base !== ".." ? base : "";
  };
  if (headerName && clean(headerName)) return clean(headerName);
  try {
    const u = new URL(url);
    const base = clean(u.pathname);
    if (base) return base;
  } catch {}
  return "grabbed";
}
