"use strict";

// A part of a sheet, and the rest of a sheet that was not finished.

// ---- what lies inside ------------------------------------------------------------------
function strokeMiddle(s) {
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
  for (let i = 0; i < s.length; i += 2) {
    x0 = Math.min(x0, s[i]); x1 = Math.max(x1, s[i]);
    y0 = Math.min(y0, s[i + 1]); y1 = Math.max(y1, s[i + 1]);
  }
  return [(x0 + x1) / 2, (y0 + y1) / 2];
}

const boxOf = ([ax, ay], [bx, by]) => [Math.min(ax, bx), Math.min(ay, by), Math.max(ax, bx), Math.max(ay, by)];

function isInside(s, [x0, y0, x1, y1]) {
  const [x, y] = strokeMiddle(s);
  return x >= x0 && x <= x1 && y >= y0 && y <= y1;
}

// "sheet 3 part" -> { page: 3, part: true }
function labelParts(label) {
  const m = /^sheet (\d+)( part)?$/.exec(label);
  return m ? { page: Number(m[1]), part: !!m[2] } : null;
}

// ---- a part of the sheet -----------------------------------------------------------------
const part = { choosing: false, from: null, box: null, page: -1 };

const partBox = () => (part.box && part.page === state.page ? part.box : null);
const chosenStrokes = (strokes) => (partBox() ? strokes.filter((s) => isInside(s, part.box)) : strokes);

function dropPart() {
  Object.assign(part, { choosing: false, from: null, box: null, page: -1 });
  renderPart();
}

function renderPart() {
  const active = part.choosing || !!partBox(), strokes = state.note && state.note.sheets[state.page];
  $("part").textContent = t(active ? "partWhole" : "partChoose");
  $("part").hidden = !(strokes && strokes.length) || !!state.rest || state.status.job.running;
  $("canvas").classList.toggle("choosing", part.choosing);
  $("partHint").hidden = !part.choosing;
  renderStretch();
}

function drawPart(c, strokes) {
  const box = partBox();
  if (!box) return false;
  strokeAll(c, strokes.filter((s) => !isInside(s, box)), PENCIL);
  strokeAll(c, strokes.filter((s) => isInside(s, box)), INK);
  c.save();
  c.strokeStyle = "#c2532f";
  c.lineWidth = 0.35;
  c.setLineDash([1.6, 1.2]);
  c.strokeRect(box[0], box[1], box[2] - box[0], box[3] - box[1]);
  c.restore();
  return true;
}

function placeOn(e) {
  const r = $("canvas").getBoundingClientRect();
  return [((e.clientX - r.left) / r.width) * state.note.width, ((e.clientY - r.top) / r.height) * state.note.height];
}

function wirePart() {
  const canvas = $("canvas");
  on("part", "click", async () => {
    const was = part.choosing || partBox();
    dropPart();
    if (!was) part.choosing = true;
    renderPart();
    if (was) await showPage(state.page);
  });
  canvas.addEventListener("pointerdown", (e) => {
    if (!part.choosing) return;
    e.preventDefault();
    canvas.setPointerCapture(e.pointerId);
    part.from = placeOn(e);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!part.choosing || !part.from) return;
    Object.assign(part, { box: boxOf(part.from, placeOn(e)), page: state.page });
    drawSheet();
  });
  canvas.addEventListener("pointerup", () => {
    if (!part.choosing || !part.from) return;
    part.from = null;
    const chosen = partBox() ? state.note.sheets[state.page].filter((s) => isInside(s, part.box)) : [];
    if (!chosen.length) return dropPart(), drawSheet();
    part.choosing = false;
    act(null, () => showPage(state.page));
  });
  canvas.addEventListener("pointercancel", () => { part.from = null; });
}

// ---- the rest of an unfinished sheet -------------------------------------------------------
function renderRest() {
  const left = state.status.unfinished, open = !!state.rest;
  $("rest").hidden = !left;
  if (!left) {
    if (open) closeRest();
    return;
  }
  const label = labelParts(left.label);
  const name = label ? t("restSheet", { n: label.page }) : left.label;
  $("restText").textContent = open ? t("restHint") : t("restLeft", { name, n: left.drawn, all: left.strokes });
  $("restTools").hidden = !open;
  $("restOpen").hidden = open;
  $("restGo").hidden = $("restClose").hidden = !open;
  $("restDrop").hidden = open;
  $("write").hidden = open;
}

async function openRest() {
  const ink = await api("GET", "unfinished");
  dropPart();
  state.rest = { ...ink, first: ink.drawn, grid: { cell: 0, x: 0, y: 0 }, reach: [0, 0, ink.width, ink.height] };
  if (state.note && state.note.width === ink.width && state.note.height === ink.height) state.rest.grid = state.note.grid;
  $("restAt").max = ink.strokes.length - 1;
  moveRest(ink.drawn);
  renderRest();
}

function closeRest() {
  state.rest = null;
  renderRest();
  if (state.note) drawSheet();
  renderPart();
}

function moveRest(first) {
  state.rest.first = Math.max(0, Math.min(state.rest.strokes.length - 1, Math.round(first)));
  $("restAt").value = state.rest.first;
  $("restCount").textContent = t("restCount", { n: state.rest.first, all: state.rest.strokes.length });
  drawSheet();
}

function drawRest(c) {
  strokeAll(c, state.rest.strokes.slice(state.rest.first), PENCIL);
  strokeAll(c, state.rest.strokes.slice(0, state.rest.first), INK);
  const [x, y] = state.rest.strokes[state.rest.first];        // where the pen goes on
  c.fillStyle = "#c2532f";
  c.beginPath();
  c.arc(x, y, 1.1, 0, 2 * Math.PI);
  c.fill();
}

function wireRest() {
  on("restOpen", "click", openRest);
  on("restClose", "click", closeRest);
  on("restDrop", "click", async () => { await api("DELETE", "unfinished"); await refresh(); });
  on("restGo", "click", async () => {
    await api("POST", "unfinished", { first: state.rest.first });
    closeRest();
    await refresh();
  });
  $("restAt").addEventListener("input", () => moveRest(Number($("restAt").value)));
  for (const b of all("[data-rest]")) b.addEventListener("click", () => moveRest(state.rest.first + Number(b.dataset.rest)));
}
