"use strict";
// The formatting bar and the formula palette above the note field.
//
// The editing is done by pure functions: (text, start, end, ...) -> { text, start, end },
// where start and end are the selection after the change. The page part is at the end.

const PLACE = "□";                 // a place in a template to fill in; Tab goes to the next one
const ITEM = /^(\s*)([-*+]|(\d{1,3})([.)]))(\s+)(\[[ xXхХ]\]\s+)?/;

const lineStart = (text, pos) => (pos > 0 ? text.lastIndexOf("\n", pos - 1) + 1 : 0);
const lineEnd = (text, pos) => { const i = text.indexOf("\n", pos); return i < 0 ? text.length : i; };
const runOf = (text, i, step, ch, limit = Infinity) => { let n = 0; while (n < limit && text[i + step * n] === ch) n++; return n; };

// ---- marks around words: ** * ~~ $ ----------------------------------------------
const goodRun = (mark, n) => (mark === "*" ? n % 2 === 1 : mark === "$" ? n === 1 : n >= 2);

// How a mark stands at the left edge of text[a, b): "in" (the selection holds it), "out" (it is just before) or "".
function markSide(text, a, b, mark, right) {
  const m = mark.length, ch = mark[0], size = b - a;
  const inside = right ? text.slice(b - m, b) === mark && goodRun(mark, runOf(text, b - 1, -1, ch, size))
    : text.slice(a, a + m) === mark && goodRun(mark, runOf(text, a, 1, ch, size));
  if (inside) return "in";
  const outside = right ? text.slice(b, b + m) === mark && goodRun(mark, runOf(text, b, 1, ch))
    : text.slice(a - m, a) === mark && goodRun(mark, runOf(text, a - 1, -1, ch));
  return outside ? "out" : "";
}

function toggleMarks(text, start, end, mark) {
  const m = mark.length;
  if (start === end) {
    if (markSide(text, start, start, mark, false) === "out" && markSide(text, start, start, mark, true) === "out") {
      return { text: text.slice(0, start - m) + text.slice(start + m), start: start - m, end: start - m };
    }
    return { text: text.slice(0, start) + mark + mark + text.slice(start), start: start + m, end: start + m };
  }
  const parts = [];                                  // the pieces to mark: each line, without its blanks ($ takes all at once)
  let pos = start;
  for (const line of mark === "$" ? [text.slice(start, end)] : text.slice(start, end).split("\n")) {
    const lead = line.length - line.trimStart().length, body = line.trim();
    if (body) parts.push([pos + lead, pos + lead + body.length]);
    pos += line.length + 1;
  }
  if (!parts.length) return { text, start, end };
  const sides = parts.map(([a, b]) => [markSide(text, a, b, mark, false), markSide(text, a, b, mark, true)]);
  const wrapped = sides.map(([l, r]) => !!(l && r));
  const remove = wrapped.every(Boolean);
  let out = "", at = 0, first = 0, last = 0;
  parts.forEach(([a, b], i) => {
    const [l, r] = sides[i];
    let from = a, to = b, body = text.slice(a, b);
    if (remove) {
      if (l === "out") from = a - m;
      if (r === "out") to = b + m;
      body = text.slice(a + (l === "in" ? m : 0), b - (r === "in" ? m : 0));
    }
    out += text.slice(at, from);
    if (!remove && !wrapped[i]) out += mark;
    if (i === 0) first = out.length;
    out += body;
    if (i === parts.length - 1) last = out.length;
    if (!remove && !wrapped[i]) out += mark;
    at = to;
  });
  return { text: out + text.slice(at), start: first, end: last };
}

// ---- marks at the start of lines: headings, lists, quote, centre --------------------
const HEADING = /^(#{1,6})\s+/;
const TASK = /^(\s*)[-*+]\s+\[[ xXхХ]\]\s+/;
const BULLET = /^(\s*)[-*+]\s+/;
const NUMBER = /^(\s*)\d{1,3}[.)]\s+/;
const CENTRED = /^->\s?(.*?)\s?<-$/;

function lineKind(line) {
  let m = HEADING.exec(line);
  if (m) return { kind: `h${m[1].length}`, indent: "", length: m[0].length };
  for (const [kind, re] of [["task", TASK], ["ul", BULLET], ["ol", NUMBER]]) {
    if ((m = re.exec(line))) return { kind, indent: m[1], length: m[0].length };
  }
  return { kind: "", indent: /^\s*/.exec(line)[0], length: 0 };
}

// Where the old position goes when the lines before it grew or shrank.
function shifted(pos, edits) {
  let delta = 0;
  for (const e of edits) {
    if (pos < e.at) break;
    if (pos <= e.at + e.n) return pos === e.at ? pos + delta : Math.max(e.at + delta, pos + delta + e.k);      // in this line: only what comes before it counts
    delta += e.d;
  }
  return pos + delta;
}

// change(lines) -> [[new line, how far its text moved at the start]...], for the whole lines the selection touches.
function editLines(text, start, end, change) {
  const first = lineStart(text, start);
  const stop = end > start && text[end - 1] === "\n" ? end - 1 : end;
  const last = lineEnd(text, stop);
  const old = text.slice(first, last).split("\n"), next = change(old);
  const edits = [];
  let at = first;
  old.forEach((line, i) => { edits.push({ at, n: line.length, d: next[i][0].length - line.length, k: next[i][1] }); at += line.length + 1; });
  return { text: text.slice(0, first) + next.map((x) => x[0]).join("\n") + text.slice(last), start: shifted(start, edits), end: shifted(end, edits) };
}

const PREFIX = { h1: "# ", h2: "## ", ul: "- ", task: "- [ ] " };

// kind: h1 h2 hcycle (none, #, ##) ul ol task quote centre
function toggleLines(text, start, end, kind) {
  return editLines(text, start, end, (lines) => {
    const used = lines.filter((l) => l.trim());
    if (kind === "quote") {
      const on = used.every((l) => /^>/.test(l));
      return lines.map((l) => (!l.trim() ? [l, 0] : on ? [l.replace(/^>\s?/, ""), -/^>\s?/.exec(l)[0].length] : [`> ${l}`, 2]));
    }
    if (kind === "centre") {
      const on = used.every((l) => CENTRED.test(l.trim()));
      return lines.map((l) => (!l.trim() ? [l, 0] : on ? [CENTRED.exec(l.trim())[1], -/^\s*->\s?/.exec(l)[0].length] : [`-> ${l.trim()} <-`, 3 - (l.length - l.trimStart().length)]));
    }
    const kinds = used.map((l) => lineKind(l).kind);
    let target = kind;
    if (kind === "hcycle") target = kinds.length && kinds.every((k) => k === "h1") ? "h2" : kinds.length && kinds.every((k) => k === "h2") ? "" : "h1";
    else if (kinds.every((k) => k === kind)) target = "";
    let n = 0;
    return lines.map((l) => {
      if (!l.trim()) return [l, 0];
      const { kind: was, indent, length } = lineKind(l), rest = l.slice(length || indent.length);
      const list = target === "ul" || target === "ol" || target === "task" || (!target && was && !was.startsWith("h"));
      const lead = list ? indent : "";
      n++;
      const line = lead + (target ? (target === "ol" ? `${n}. ` : PREFIX[target]) : "") + rest;
      return [line, line.length - l.length];
    });
  });
}

// ---- lists: Enter goes on, Tab moves in --------------------------------------------
function continueList(text, pos) {
  const a = lineStart(text, pos), b = lineEnd(text, pos), line = text.slice(a, b), m = ITEM.exec(line);
  if (!m || pos - a < m[0].length || (pos - a === m[0].length && b > pos)) return null;
  if (!line.slice(m[0].length).trim() && pos === b) return { text: text.slice(0, a) + text.slice(b), start: a, end: a };   // empty: the list ends
  const marker = m[3] ? `${Number(m[3]) + 1}${m[4]}` : m[2];
  const prefix = m[1] + marker + m[5] + (m[6] ? "[ ] " : "");
  const caret = pos + 1 + prefix.length;
  return { text: text.slice(0, pos) + "\n" + prefix + text.slice(pos), start: caret, end: caret };
}

// Moves the list items of the selection by 3 spaces; null when no line is a list item.
function indentList(text, start, end, outdent) {
  const item = /^\s*([-*+]|\d{1,3}[.)])\s+/;
  if (!text.slice(lineStart(text, start), Math.max(start, end)).split("\n").some((l) => item.test(l))) return null;
  return editLines(text, start, end, (lines) => lines.map((l) => { const line = !item.test(l) ? l : outdent ? l.replace(/^( {1,3}|\t)/, "") : `   ${l}`; return [line, line.length - l.length]; }));
}

// ---- formulas ----------------------------------------------------------------------
// The formula that holds pos: { from, to, display } with the text between the dollars, or null.
function insideFormula(text, pos) {
  let i = 0;
  while (i < text.length) {
    if (text[i] === "\\") { i += 2; continue; }
    if (text[i] !== "$") { i++; continue; }
    const display = text[i + 1] === "$", open = i + (display ? 2 : 1);
    if (open > pos) return null;
    let close = open, found = false;
    for (; close < text.length; close++) {
      if (text[close] === "\\") { close++; continue; }
      if (text[close] === "$" && (!display || text[close + 1] === "$")) { found = true; break; }
      if (!display && text[close] === "\n" && /^\n\s*\n/.test(text.slice(close))) break;
    }
    if (found) {
      if (pos <= close) return { from: open, to: close, display };
      i = close + (display ? 2 : 1);
    } else if (display) {
      return { from: open, to: text.length, display };
    } else {
      i = open;
    }
  }
  return null;
}

// Blank lines to put before and after a block that stands on its own lines.
function around(before, after) {
  const pre = !before || before.endsWith("\n\n") ? "" : before.endsWith("\n") ? "\n" : "\n\n";
  const post = !after ? "" : after.startsWith("\n\n") ? "" : after.startsWith("\n") ? "\n" : "\n\n";
  return [pre, post];
}

// Puts a template (with □ for the places to fill in) at the cursor; outside a formula it gets its dollars.
// The selected text goes into the first place; the next place (or the end) is selected.
function insertTemplate(text, start, end, template, display = false) {
  const inside = insideFormula(text, start), selected = text.slice(start, end).replaceAll(PLACE, "");      // a place to fill in is nothing yet
  const p = template.indexOf(PLACE);
  const filled = selected && p >= 0 ? template.slice(0, p) + selected + template.slice(p + 1) : template;
  const next = filled.indexOf(PLACE, selected && p >= 0 ? p + selected.length : 0);
  const [at, to] = next < 0 ? [filled.length, filled.length] : [next, next + 1];
  const before = text.slice(0, start), after = text.slice(end);
  let body = filled, lead = "", tail = "";
  if (!(inside && end <= inside.to)) {
    if (display) {
      const [pre, post] = around(before, after);
      lead = `${pre}$$\n`;
      tail = `\n$$${post}`;
    } else {
      lead = "$";
      tail = "$";
    }
  }
  return { text: before + lead + body + tail + after, start: start + lead.length + at, end: start + lead.length + to };
}

// The $ button: wraps the selection in dollars (or takes them off); nothing happens inside a formula.
function insertFormula(text, start, end) {
  if (start === end) return insideFormula(text, start) ? { text, start, end } : insertTemplate(text, start, end, PLACE);
  return toggleMarks(text, start, end, "$");
}

// Tab: the next place to fill in, when the cursor is in a formula.
function nextPlace(text, start, end) {
  const f = insideFormula(text, end);
  if (!f) return null;
  const i = text.indexOf(PLACE, end);
  return i < 0 || i >= f.to ? null : { text, start: i, end: i + 1 };
}

function insertBreak(text, start, end) {
  const [pre] = around(text.slice(0, end), ""), post = text.slice(end).startsWith("\n\n") ? "" : text.slice(end).startsWith("\n") ? "\n" : "\n\n";
  const after = text.slice(end), caret = end + pre.length + "\\newpage".length + post.length + (after.startsWith("\n\n") ? 2 : after.startsWith("\n") ? 1 : 0);
  return { text: text.slice(0, end) + pre + "\\newpage" + post + text.slice(end), start: caret, end: caret };
}

// A fenced block of its own, its first line selected: a QR code or a graph; what was selected becomes its content.
function insertFence(text, start, end, word, sample) {
  const before = text.slice(0, start), after = text.slice(end), [pre, post] = around(before, after);
  const body = text.slice(start, end).trim() || sample, at = start + pre.length + 3 + word.length + 1;
  return { text: before + pre + "```" + word + "\n" + body + "\n```" + post + after, start: at, end: at + body.split("\n")[0].length };
}

// ---- what the buttons hold ---------------------------------------------------------
const pairs = (list) => list.split(" ").reduce((all, word, i, words) => (i % 2 ? all : [...all, { face: word, tex: `\\${words[i + 1]} ` }]), []);

const FORMULA_GROUPS = [
  { key: "fmStructures", items: [
    { face: "a/b", key: "fmFrac", tex: "\\frac{□}{□}" },
    { face: "xⁿ", key: "fmPower", tex: "□^{□}" },
    { face: "xₙ", key: "fmIndex", tex: "□_{□}" },
    { face: "√x", key: "fmRoot", tex: "\\sqrt{□}" },
    { face: "ⁿ√x", key: "fmNRoot", tex: "\\sqrt[□]{□}" },
    { face: "( )", key: "fmRound", tex: "\\left(□\\right)" },
    { face: "[ ]", key: "fmSquare", tex: "\\left[□\\right]" },
    { face: "{ }", key: "fmCurly", tex: "\\left\\{□\\right\\}" },
    { face: "|x|", key: "fmAbs", tex: "\\left|□\\right|" },
    { face: "∑", key: "fmSum", tex: "\\sum_{□=□}^{□} □" },
    { face: "∫", key: "fmInt", tex: "\\int_{□}^{□} □ \\, dx" },
    { face: "∬", key: "fmIint", tex: "\\iint_{□} □ \\, dx \\, dy" },
    { face: "lim", key: "fmLim", tex: "\\lim_{□ \\to □} □" },
    { face: "d/dx", key: "fmDeriv", tex: "\\frac{d□}{d□}" },
    { face: "∂/∂x", key: "fmPartial", tex: "\\frac{\\partial □}{\\partial □}" },
    { face: "v→", key: "fmVec", tex: "\\vec{□}" },
    { face: "x̄", key: "fmOverline", tex: "\\overline{□}" },
    { face: "[2×2]", key: "fmMat2", display: true, tex: "\\begin{pmatrix} □ & □ \\\\ □ & □ \\end{pmatrix}" },
    { face: "[3×3]", key: "fmMat3", display: true, tex: "\\begin{pmatrix} □ & □ & □ \\\\ □ & □ & □ \\\\ □ & □ & □ \\end{pmatrix}" },
    { face: "|2×2|", key: "fmDet", display: true, tex: "\\begin{vmatrix} □ & □ \\\\ □ & □ \\end{vmatrix}" },
    { face: "{2", key: "fmSys2", display: true, tex: "\\begin{cases} □ \\\\ □ \\end{cases}" },
    { face: "{3", key: "fmSys3", display: true, tex: "\\begin{cases} □ \\\\ □ \\\\ □ \\end{cases}" },
    { face: "&=", key: "fmAligned", display: true, tex: "\\begin{aligned} □ &= □ \\\\ □ &= □ \\end{aligned}" },
  ] },
  { key: "fmGreek", items: pairs("α alpha β beta γ gamma δ delta ε varepsilon ζ zeta η eta θ theta ι iota κ kappa λ lambda μ mu ν nu ξ xi π pi ρ rho σ sigma τ tau υ upsilon φ varphi χ chi ψ psi ω omega Γ Gamma Δ Delta Θ Theta Λ Lambda Ξ Xi Π Pi Σ Sigma Φ Phi Ψ Psi Ω Omega") },
  { key: "fmRelations", items: pairs("≤ leq ≥ geq ≠ neq ≈ approx ≡ equiv ∼ sim ∝ propto ∈ in ∉ notin ⊂ subset ⊆ subseteq ⊃ supset ⊇ supseteq ∪ cup ∩ cap ∀ forall ∃ exists ∅ emptyset") },
  { key: "fmSigns", items: pairs("→ to ← leftarrow ↔ leftrightarrow ⇒ Rightarrow ⇐ Leftarrow ⇔ iff ↦ mapsto ↑ uparrow ↓ downarrow ± pm ∓ mp × times ÷ div · cdot ∞ infty ∂ partial ∇ nabla ° degree ∠ angle ⊥ perp ∥ parallel ∧ wedge ∨ vee ¬ neg ∴ therefore ∵ because … ldots ⋯ cdots") },
];

// Keys are those of the browser (code); Mod is Ctrl or Cmd.
const TOOLS = [
  { face: "B", key: "fmBold", hint: "B", code: "KeyB", run: (x, s, e) => toggleMarks(x, s, e, "**") },
  { face: "I", key: "fmItalic", hint: "I", code: "KeyI", run: (x, s, e) => toggleMarks(x, s, e, "*") },
  { face: "S", key: "fmStrike", hint: "Shift+X", code: "KeyX", shift: true, run: (x, s, e) => toggleMarks(x, s, e, "~~") },
  { face: "H", key: "fmHeading", hint: "Alt+1, Alt+2", run: (x, s, e) => toggleLines(x, s, e, "hcycle") },
  { face: "•", key: "fmBullets", hint: "Shift+8", code: "Digit8", shift: true, run: (x, s, e) => toggleLines(x, s, e, "ul") },
  { face: "1.", key: "fmNumbers", hint: "Shift+7", code: "Digit7", shift: true, run: (x, s, e) => toggleLines(x, s, e, "ol") },
  { face: "☐", key: "fmTasks", run: (x, s, e) => toggleLines(x, s, e, "task") },
  { face: "❝", key: "fmQuote", run: (x, s, e) => toggleLines(x, s, e, "quote") },
  { face: "⇔", key: "fmCentre", hint: "E", code: "KeyE", run: (x, s, e) => toggleLines(x, s, e, "centre") },
  { face: "⤓", key: "fmBreak", run: insertBreak },
  { face: "y(x)", key: "fmGraph", run: (x, s, e) => insertFence(x, s, e, "graph", "y = sin(x)\nx: -6..6") },
  { face: "QR", key: "fmQr", run: (x, s, e) => insertFence(x, s, e, "qr", "https://") },
  { face: "√x", key: "fmFormula", hint: "M", code: "KeyM", formula: true, run: insertFormula },
];
const HEADING_KEYS = { Digit1: "h1", Digit2: "h2" };      // with Alt

// ---- the page ----------------------------------------------------------------------
const PALETTE_KEY = "vecscribe.formulas";
const modName = () => (/Mac|iPhone|iPad/.test(navigator.platform || "") ? "Cmd" : "Ctrl");
const toolsOn = () => $("format").value === "markdown" && !state.file;

function paletteOpen() {
  try { return localStorage.getItem(PALETTE_KEY) === "1"; } catch { return false; }
}

function setPalette(open) {
  try { localStorage.setItem(PALETTE_KEY, open ? "1" : "0"); } catch { /* it just is not remembered */ }
  renderTools();
}

// Puts a change into the field the way typing does: Ctrl+Z takes it back.
function applyEdit(r) {
  const field = $("text"), old = field.value;
  field.focus();
  if (r.text !== old) {
    let p = 0, q = 0;
    const most = Math.min(old.length, r.text.length);
    while (p < most && old[p] === r.text[p]) p++;
    while (q < most - p && old[old.length - 1 - q] === r.text[r.text.length - 1 - q]) q++;
    const put = r.text.slice(p, r.text.length - q);
    field.setSelectionRange(p, old.length - q);
    const done = put ? document.execCommand("insertText", false, put) : document.execCommand("delete");
    if (!done || field.value !== r.text) {
      field.value = r.text;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }
  }
  field.setSelectionRange(r.start, r.end);
}

const change = (run) => { const f = $("text"); applyEdit(run(f.value, f.selectionStart, f.selectionEnd)); };

function useTool(tool) {
  const field = $("text");
  if (tool.formula && insideFormula(field.value, field.selectionStart)) { setPalette(!paletteOpen()); return; }
  change(tool.run);
  if (tool.formula) setPalette(true);
}

function buildTools() {
  const bar = $("tools"), palette = $("formulas");
  const button = (face, key, onclick) => {
    const b = document.createElement("button");
    b.type = "button"; b.textContent = face;
    if (key) b.dataset.ta = key;
    b.addEventListener("click", onclick);
    return b;
  };
  for (const tool of TOOLS) {
    const b = button(tool.face, tool.key, () => useTool(tool));
    b.dataset.face = tool.face;
    tool.button = b;
    bar.append(b);
  }
  FORMULA_GROUPS.forEach((group, i) => {
    const box = document.createElement("div"), name = document.createElement("span");
    box.className = "fgroup"; box.setAttribute("role", "group"); box.setAttribute("aria-labelledby", `fgroup${i}`);
    name.id = `fgroup${i}`; name.dataset.t = group.key;
    box.append(name);
    for (const item of group.items) {
      const b = button(item.face, item.key, () => change((x, s, e) => insertTemplate(x, s, e, item.tex, !!item.display)));
      if (!item.key) b.title = item.tex.trim();
      box.append(b);
    }
    palette.append(box);
  });
  const close = button("×", "fmClose", () => { setPalette(false); $("text").focus(); });
  close.className = "fclose";
  palette.prepend(close);
  for (const part of [bar, palette]) part.addEventListener("mousedown", (e) => { if (e.target.closest("button")) e.preventDefault(); });   // the text keeps its selection
}

// Texts, and what is shown: the bar only for Markdown typed here, the palette when it is open.
function renderTools() {
  const bar = $("tools"), palette = $("formulas");
  if (!bar) return;
  const on = toolsOn(), mod = modName();
  bar.hidden = !on;
  palette.hidden = !on || !paletteOpen();
  translate(bar);
  translate(palette);
  for (const tool of TOOLS) tool.button.title = tool.hint ? `${t(tool.key)} (${tool.code === "KeyM" ? "Ctrl" : mod}+${tool.hint})` : t(tool.key);      // Cmd+M hides a window of macOS
}

function toolKey(e) {
  if (e.isComposing || e.keyCode === 229 || !toolsOn()) return;
  const field = e.target, { selectionStart: s, selectionEnd: f, value } = field, mod = e.ctrlKey || e.metaKey;
  const list = ITEM.test(value.slice(lineStart(value, s), lineEnd(value, s)));
  let result = null;
  if (e.key === "Enter" && !mod && !e.shiftKey && !e.altKey && s === f) result = continueList(value, s);
  else if (e.key === "Tab" && !mod && !e.altKey) result = (!e.shiftKey && nextPlace(value, s, f)) || (list || s !== f ? indentList(value, s, f, e.shiftKey) : null);
  else if (mod && !e.getModifierState("AltGraph")) {
    if (e.altKey && !e.shiftKey && HEADING_KEYS[e.code]) result = toggleLines(value, s, f, HEADING_KEYS[e.code]);
    else if (!e.altKey) {
      const tool = TOOLS.find((x) => x.code === e.code && !!x.shift === e.shiftKey);
      if (tool) { e.preventDefault(); useTool(tool); return; }
    }
  }
  if (!result) return;
  e.preventDefault();
  applyEdit(result);
}

function wireTools() {
  buildTools();
  renderTools();
  $("format").addEventListener("change", renderTools);
  $("text").addEventListener("keydown", toolKey);
}
