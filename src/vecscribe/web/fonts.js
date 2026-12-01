"use strict";

// Choosing a font by its look, settings put back, and small things around writing.

// ---- fonts ---------------------------------------------------------------------------
const sampled = { run: 0, timer: null };

async function openFonts() {
  if (!$("fontText").value) $("fontText").value = t("fontSample");
  $("fontDialog").showModal();
  await showFonts();
}

async function showFonts() {
  const run = ++sampled.run;
  const list = await api("GET", "fonts/samples?text=" + encodeURIComponent($("fontText").value || t("fontSample")));
  if (run !== sampled.run) return;
  $("fontCards").replaceChildren(...list.map(fontCard));
}

function fontCard(font) {
  const canvas = el("canvas", { width: font.width * 5, height: font.height * 5 });
  const card = el("button", { type: "button", class: "fontCard", onclick: () => takeFont(font.id) },
    canvas, el("span", {}, font.bundled ? font.name : `${font.name} (${t("mine")})`));
  if (font.id === $("font").value) card.setAttribute("aria-current", "true");
  const c = canvas.getContext("2d");
  c.scale(5, 5);
  c.lineWidth = 0.4;
  c.lineCap = c.lineJoin = "round";
  strokeAll(c, font.strokes, INK);
  return card;
}

function takeFont(id) {
  $("font").value = id;
  $("fontDialog").close();
  $("font").dispatchEvent(new Event("change"));
}

// ---- settings as they were ----------------------------------------------------------------
function resetSheet() {
  applyPreset();
  $("fromZero").checked = true;
  savePreferences();
  layoutSoon(0);
  toast(t("resetDone"));
}

function resetStyle() {
  writeGroup("style", state.presets.style);
  savePreferences();
  layoutSoon(0);
  toast(t("resetDone"));
}

async function resetPart(part) {
  if (!window.confirm(t("resetConfirm." + part))) return;
  state.profile = await api("POST", "profile/reset", { part });
  renderProfile();
  await refresh();
  toast(t("resetDone"));
}

// ---- around writing --------------------------------------------------------------------------
// A snake beside the zero that brings the ink into the tip.
function scribbleStroke(reach, step = 1.2, width = 18, height = 4) {
  const [x0, y0, x1, y1] = reach, stroke = [];
  for (let k = 0; k * step <= Math.min(width, x1 - x0 - 2); k++) stroke.push(x0 + 1 + k * step, Math.min(y1, y0 + 1 + (k % 2 ? height : 0)));
  return stroke;
}

async function scribble() {
  if (!window.confirm(t("scribbleConfirm"))) return;
  const { width, height, reach } = state.note;
  const { gcode } = await api("POST", "program", { strokes: [scribbleStroke(reach)], width, height });
  await api("POST", "draw", { gcode, label: "scribble" });
  await refresh();
}

// What all sheets take; the other ones are worked out one after another while nothing else happens.
const totals = { note: null, seconds: [] };

async function countTotal() {
  const note = state.note;
  if (totals.note !== note) Object.assign(totals, { note, seconds: [] });
  if (state.program && state.program.report && !partBox()) totals.seconds[state.page] = state.program.report.seconds;
  if (note.sheets.length < 2 || note.sheets.length > 12 || totals.running) return;
  totals.running = true;
  try {
    for (let i = 0; i < note.sheets.length && state.note === note; i++) {
      if (totals.seconds[i] !== undefined || !note.sheets[i].length) continue;
      const { report } = await api("POST", "program", { strokes: note.sheets[i], width: note.width, height: note.height });
      if (totals.note === note) totals.seconds[i] = report.seconds;
    }
  } catch (_) { /* the time of one sheet is shown anyway */ } finally {
    totals.running = false;
  }
  if (state.note !== note) return countTotal();
  renderFacts();
}

function totalText() {
  const note = state.note;
  if (!note || totals.note !== note || note.sheets.length < 2) return "";
  const known = note.sheets.map((s, i) => (s.length ? totals.seconds[i] : 0));
  return known.some((s) => s === undefined) ? "" : " · " + t("factsTotal", { n: note.sheets.length, time: clock(known.reduce((a, b) => a + b, 0)) });
}

// The next sheet, asked for in the middle of the page: somebody comes back to the plotter for it.
function askForNext(i, n) {
  $("nextTitle").textContent = t("nextTitle", { i: i - 1 });
  $("nextText").textContent = t("nextSheetReady", { i, n });
  if (!document.querySelector("dialog[open]")) $("nextDialog").showModal();
}

function wireFonts() {
  on("fontSamples", "click", openFonts);
  on("fontClose", "click", () => $("fontDialog").close());
  $("fontText").addEventListener("input", () => { clearTimeout(sampled.timer); sampled.timer = setTimeout(() => act(null, showFonts), 300); });
  on("resetSheet", "click", resetSheet);
  on("resetStyle", "click", resetStyle);
  for (const b of all("[data-reset]")) b.addEventListener("click", () => act(b, () => resetPart(b.dataset.reset)));
  on("scribble", "click", scribble);
  on("nextLater", "click", () => $("nextDialog").close());
  on("nextWrite", "click", () => { $("nextDialog").close(); $("write").click(); });
}
