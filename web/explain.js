// Plain-language walkthrough of a script, derived from the script text itself
// (and, when a run has happened, the result: detected beat, grain count, edits).
// Pure and testable in node. Unknown or malformed statements are called out
// plainly instead of being explained as if they worked.
//
// `explainScript(script, result)` where result is null or
// {beatMs, grains, seconds, edits:[{place_ms, source_ms, reversed, len_ms}]}.
// Returns an array of strings, one per pipe segment (plus a closing summary
// line when a result is given).

export const KNOWN = new Set([
  "seed", "grid", "slice", "pick", "euclid", "pat", "poly", "mute",
  "backwards", "mirror", "mix", "band", "gain", "speed", "ss", "snap",
  "stretch",
]);

// Statement splitting mirrors the language: `|` and newlines separate, a `#`
// starts a comment (outside quotes), `|` inside double quotes does not split.
// (Mix's quoted script keeps its `|`s; we explain the outer statement only.)
export function splitScript(script) {
  const out = [];
  let cur = "", inQuote = false;
  for (let i = 0; i < (script || "").length; i++) {
    const ch = script[i];
    if (ch === '"') inQuote = !inQuote;
    if (!inQuote && ch === "#") { while (i < script.length && script[i] !== "\n") i++; if (i < script.length) { out.push(cur); cur = ""; } continue; }
    if (!inQuote && (ch === "|" || ch === "\n")) { out.push(cur); cur = ""; continue; }
    cur += ch;
  }
  out.push(cur);
  return out.map((s) => s.trim()).filter((s) => s.length > 0);
}

function words(seg) {
  // Quote-aware-ish tokenising enough for explanation: keep "..." together.
  const toks = [];
  const re = /"[^"]*"|\S+/g;
  let m;
  while ((m = re.exec(seg)) !== null) toks.push(m[0]);
  return toks;
}

function num(s) { const n = Number(s); return Number.isFinite(n) ? n : null; }

// Split the optional `@ A..B` / `from C..D` range suffix off an operator's arguments.
// Returns { args, range } where `range` is the raw suffix tokens joined, or null.
function splitRange(toks) {
  for (let i = 1; i < toks.length; i++) {
    const t = toks[i];
    if (t === "@" || t.startsWith("@") || t.toLowerCase() === "from") {
      return { args: toks.slice(1, i), range: toks.slice(i).join(" ") };
    }
  }
  return { args: toks.slice(1), range: null };
}

const EDGE = "(\\d+(?:\\.\\d+)?)(%|s|b)?";
const RANGE_SPEC = new RegExp(`^${EDGE}\\.\\.${EDGE}$`);

function edgeText(value, unit) {
  if (unit === "s") return `${value} s`;
  if (unit === "b") return `beat ${value}`;
  return `${value}%`;
}

// Plain-language range: returns { at, from } descriptions or { bad: reason }.
function describeRange(raw) {
  let at = null, from = null;
  const m = /^@\s*(\S+)(?:\s+from\s+(\S+))?$/i.exec(raw.trim());
  if (m) { at = m[1]; from = m[2] ?? null; }
  else {
    const f = /^from\s+(\S+)$/i.exec(raw.trim());
    if (!f) return { bad: "it is not written @ A..B or from C..D" };
    return { bad: "`from` needs an `@ A..B` range on the same statement" };
  }
  const parse = (spec, label) => {
    const mm = RANGE_SPEC.exec(spec);
    if (!mm) return `${label} ${spec} is not two numbers A..B (percent, s or b)`;
    const [, a, ua, b, ub] = mm;
    if ((ua || "%") !== (ub || "%")) return `${label} ${spec} mixes units`;
    if (Number(a) >= Number(b)) return `${label} ${spec} is reversed or empty (A must be below B)`;
    return null;
  };
  const badAt = at && parse(at, "@");
  const badFrom = from && parse(from, "from");
  if (badAt) return { bad: badAt };
  if (badFrom) return { bad: badFrom };
  const span = (spec) => {
    const [, a, ua, b] = RANGE_SPEC.exec(spec);
    return ua === "b" ? `beats ${a} to ${b}` : `the part from ${edgeText(a, ua)} to ${edgeText(b, ua)} of the track`;
  };
  const read = (spec) => {
    const [, a, ua, b] = RANGE_SPEC.exec(spec);
    return ua === "b" ? `beats ${a} to ${b}` : `${edgeText(a, ua)} to ${edgeText(b, ua)}`;
  };
  return {
    at: at ? span(at) : null,
    from: from ? read(from) : null,
  };
}

// Beat fraction like *2, /2, *0.5 (slice) or a bare ms/factor number.
function sliceLenMs(arg, beatMs) {
  if (arg == null) return null;
  const m = /^([*/])(\d+(?:\.\d+)?)$/.exec(String(arg).replace(/ms$/, ""));
  if (m) {
    if (!beatMs) return null;
    const f = Number(m[2]);
    return m[1] === "*" ? beatMs * f : beatMs / f;
  }
  const n = num(String(arg).replace(/ms$/, ""));
  return n != null && n > 0 ? n : null;
}

export function explainScript(script, result) {
  const beatMs = result && result.beatMs ? Math.round(result.beatMs) : null;
  const segs = splitScript(script || "");
  if (!segs.length) return ["The script is empty: nothing is placed, so a run writes nothing."];
  const lines = [];
  let havePlacement = false;
  for (const seg of segs) {
    const allToks = words(seg);
    const op = (allToks[0] || "").toLowerCase();
    if (!KNOWN.has(op)) {
      lines.push(`\u201C${seg}\u201D: I don't know an operator called \u201C${allToks[0]}\u201D, so this statement is dropped and the rest still runs.`);
      continue;
    }
    const { args, range } = splitRange(allToks);
    let rangeNote = null;
    if (range != null) {
      const d = describeRange(range);
      if (d.bad) {
        lines.push(`\u201C${seg}\u201D: its range ${d.bad}, so gk drops this statement whole (it never falls back to the whole track).`);
        continue;
      }
      if (op === "seed" || op === "stretch") {
        lines.push(`\u201C${seg}\u201D: ${op} takes no range, so gk drops this statement.`);
        continue;
      }
      if (d.from && !["grid", "euclid", "pat", "poly", "pick"].includes(op)) {
        lines.push(`\u201C${seg}\u201D: only grid, euclid, pat, poly and pick take \u201Cfrom C..D\u201D, so gk drops this statement.`);
        continue;
      }
      if (d.at && d.from) rangeNote = ` It applies only to ${d.at}, and reads its material from ${d.from}.`;
      else if (d.at) rangeNote = ` It applies only to ${d.at}.`;
      else rangeNote = ` It reads its material from ${d.from}.`;
    }
    const before = lines.length;
    switch (op) {
      case "seed": {
        const n = num(args[0]);
        lines.push(n != null
          ? `seed ${args[0]}: every random choice in this run uses this seed, so the same script over the same source gives the same take every time.`
          : `\u201C${seg}\u201D: seed needs a number; this is dropped.`);
        break;
      }
      case "grid": {
        havePlacement = true;
        const n = args.length ? num(args[0]) : 2;
        const fill = args.includes("fill");
        if (n == null || n <= 0) { lines.push(`\u201C${seg}\u201D: grid needs a positive number of beats per window; this is dropped.`); break; }
        const win = beatMs ? ` One window is ${Math.round(n * beatMs)} ms here (the detected beat is ${beatMs} ms).` : "";
        lines.push(fill
          ? `grid ${args[0] || 2} fill: grains are fitted across each ${n}-beat window so the window is fully covered.${win}`
          : `grid ${args[0] ?? 2}: one grain at the start of each ${n}-beat window, read from that same moment in the source.${win}`);
        break;
      }
      case "slice": {
        const len = sliceLenMs(args[0], beatMs);
        const env = args[1] === "env" ? num(args[2]) : null;
        let s = len != null
          ? `slice ${args[0]}: each following grain is ${Math.round(len)} ms long${beatMs && /[*/]/.test(args[0] || "") ? ` (${args[0]} of the ${beatMs} ms beat)` : ""}.`
          : `slice ${args[0] ?? ""}: sets how long each following grain is.`;
        if (env != null) s += ` The edges are tapered by ${env}% so grains don't click.`;
        if (!havePlacement) s += " (Placed before the placement, so it shapes those grains.)";
        lines.push(s);
        break;
      }
      case "pick":
        lines.push(args[0] === "onset"
          ? "pick onset: each grain starts at the first sharp attack at or after its own moment in the source."
          : args[0] === "random"
            ? "pick random: each grain is read from a random moment in the source (seeded, so it repeats)."
            : `\u201C${seg}\u201D: pick takes random or onset; this is dropped.`);
        break;
      case "euclid": {
        havePlacement = true;
        const h = num(args[0]), s2 = num(args[1]);
        lines.push(h != null && s2 != null
          ? `euclid ${args[0]} ${args[1]}: ${h} hits spread as evenly as possible over ${s2} steps, repeated over the whole source; the other steps are silence.`
          : `\u201C${seg}\u201D: euclid needs hits and steps (\u201Ceuclid 3 8\u201D); this is dropped.`);
        break;
      }
      case "pat": {
        havePlacement = true;
        const spec = (args[0] || "").replace(/^"|"$/g, "");
        const known = /^[xXoO1#.\-_0\s]+$/.test(spec) || /^[+\d,]+$/.test(spec);
        lines.push(args[0]
          ? `pat ${spec}: grains land only on the hits of the \u201C${spec}\u201D pattern${known ? "" : " (a named pattern from the library)"}, tiled over the whole source.`
          : `\u201C${seg}\u201D: pat needs a pattern name or slot string; this is dropped.`);
        break;
      }
      case "poly": {
        havePlacement = true;
        const a = num(args[0]), b = num(args[2] ?? args[1]);
        lines.push(a != null && b != null
          ? `poly ${args[0]} against ${args[args.indexOf("against") + 1] ?? args[1]}: two rhythms (${args[0]} against ${args[args.indexOf("against") + 1] ?? args[1]}) drift against each other, so the combined hits keep shifting.`
          : `\u201C${seg}\u201D: poly is written \u201Cpoly 4 against 3\u201D; this is dropped.`);
        break;
      }
      case "mute":
        lines.push(`mute ${args.join(" ")}: grains landing on those beats are dropped.`);
        break;
      case "backwards": {
        const p = args.length ? num(args[0]) : 1;
        lines.push(p == null || p < 0 || p > 1
          ? `\u201C${seg}\u201D: backwards takes a probability from 0 to 1 (backwards 0.5 reverses about half the grains); this is dropped.`
          : p === 1 ? "backwards: every grain plays backwards."
          : p === 0 ? "backwards 0: no grain is reversed."
          : `backwards ${args[0]}: about ${Math.round(p * 100)}% of the grains play backwards (chosen by the seed).`);
        break;
      }
      case "mirror":
        lines.push("mirror: the order of the hits is flipped within each cycle (the grains themselves still play forwards).");
        break;
      case "mix":
        lines.push("mix: a second script is layered over these grains at the same time.");
        break;
      case "band":
        lines.push(`band ${args.join(" ")}: the grains are filtered to that frequency band.`);
        break;
      case "gain": {
        const g = num(args[0]);
        lines.push(g != null && g > 0
          ? `gain ${args[0]}: each grain's level is scaled by ${g} before the layers are mixed (the whole export is still loudness-normalised, so this changes balance within a mix).`
          : `\u201C${seg}\u201D: gain takes one positive number (gain 0.5); this is dropped.`);
        break;
      }
      case "speed": case "ss": {
        const f = num(args[0]);
        lines.push(f != null ? `speed ${args[0]}: grains play at ${f}× speed (${f < 1 ? "slower and longer" : f > 1 ? "faster and shorter" : "their own length"}).` : `\u201C${seg}\u201D: speed needs a factor like speed 0.9; this is dropped.`);
        break;
      }
      case "snap":
        lines.push("snap: each grain is stretched or squeezed to exactly fill its slot.");
        break;
      case "stretch": {
        const f = num(args[0]);
        lines.push(f != null && f > 0 ? `stretch ${args[0]}: grain start times are divided by ${f} (below 1 spreads them out and makes the take longer; above 1 bunches them up); grain lengths are unchanged.` : `\u201C${seg}\u201D: stretch needs a factor like stretch 1.3; this is dropped.`);
        break;
      }
      default:
        lines.push(`${op}: ${seg.slice(op.length).trim()}`.trim());
    }
    if (rangeNote && lines.length > before) lines[lines.length - 1] += rangeNote;
  }
  if (result && result.edits) {
    const rev = result.edits.filter((e) => e.reversed).length;
    const lens = result.edits.map((e) => e.len_ms).filter((n) => n != null);
    let s = `Result: ${result.grains ?? result.edits.length} grains${result.seconds ? ` over ${Number(result.seconds).toFixed(1)} s` : ""}`;
    if (rev) s += `, ${rev} of them reversed`;
    if (lens.length) s += `; grain lengths ${Math.min(...lens)}\u2013${Math.max(...lens)} ms`;
    lines.push(s + ".");
  } else if (result && result.grains != null) {
    lines.push(`Result: ${result.grains} grains${result.seconds ? ` over ${Number(result.seconds).toFixed(1)} s` : ""}.`);
  }
  return lines;
}
