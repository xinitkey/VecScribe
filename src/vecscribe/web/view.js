"use strict";

// How the sheet is looked at: rulers along it, nearer and farther, a word of it in the text, a file dropped on the page.

// ---- rulers ----------------------------------------------------------------------------
// Marks of a ruler over so many millimetres: every millimetre or half a centimetre where there is room for it.
function rulerMarks(length, pixels) {
  const step = pixels >= 5 ? 1 : pixels >= 1.6 ? 5 : 10, named = [1, 2, 5, 10].find((cm) => cm * 10 * pixels >= 24) || 10;
  const marks = [];
  for (let mm = 0; mm <= length + 1e-6; mm += step) {
    const cm = mm / 10;
    marks.push({ mm, long: mm % 10 === 0 ? 2 : mm % 5 === 0 ? 1 : 0, name: mm % 10 === 0 && cm % named === 0 ? String(cm) : "" });
  }
  return marks;
}

const ZOOMS = [1, 1.5, 2, 3, 4];
const view = { zoom: 1, pan: null };

function drawRuler(canvas, length, along) {
  const box = canvas.getBoundingClientRect(), dpr = Math.max(1, window.devicePixelRatio || 1);
  if (!box.width || !box.height) return;
  canvas.width = Math.round(box.width * dpr);
  canvas.height = Math.round(box.height * dpr);
  const c = canvas.getContext("2d"), style = getComputedStyle(canvas), pixels = (along === "x" ? box.width : box.height) / length;
  const deep = along === "x" ? box.height : box.width;
  c.scale(dpr, dpr);
  c.strokeStyle = c.fillStyle = style.color;
  c.font = `10px ${style.fontFamily}`;
  c.lineWidth = 1;
  c.beginPath();
  for (const { mm, long, name } of rulerMarks(length, pixels)) {
    const most = (along === "x" ? box.width : box.height) - 0.5, at = Math.min(most, Math.max(0.5, Math.round(mm * pixels) + 0.5));
    const high = [3, 5, 8][long];
    if (along === "x") { c.moveTo(at, deep); c.lineTo(at, deep - high); } else { c.moveTo(deep, at); c.lineTo(deep - high, at); }
    if (!name) continue;
    if (along === "x") {
      c.textAlign = mm === 0 ? "left" : mm * pixels > most - 8 ? "right" : "center";
      c.textBaseline = "alphabetic";
      c.fillText(name, at, deep - 10);
    } else {
      c.textAlign = "right";
      c.textBaseline = mm === 0 ? "top" : mm * pixels > most - 6 ? "bottom" : "middle";
      c.fillText(name, deep - 10, at);
    }
  }
  c.stroke();
}

function drawRulers() {
  const note = state.rest || state.note;
  if (!note) return;
  drawRuler($("rulerTop"), note.width, "x");
  drawRuler($("rulerLeft"), note.height, "y");
}

// ---- nearer and farther ------------------------------------------------------------------
function renderZoom() {
  const near = view.zoom > 1;
  $("stage").classList.toggle("near", near);
  $("ruled").style.setProperty("--zoom", view.zoom);
  $("zoomName").textContent = `${Math.round(100 * view.zoom)} %`;
  $("zoomOut").disabled = !near;
  $("zoomIn").disabled = view.zoom >= ZOOMS[ZOOMS.length - 1];
}

// What is under the pointer stays there.
function zoomTo(zoom, at) {
  const next = Math.min(ZOOMS[ZOOMS.length - 1], Math.max(1, zoom));
  if (next === view.zoom) return;
  const stage = $("stage"), before = $("canvas").getBoundingClientRect();
  const point = at || { clientX: before.left + before.width / 2, clientY: before.top + Math.min(before.height / 2, innerHeight / 3) };
  const x = (point.clientX - before.left) / before.width, y = (point.clientY - before.top) / before.height;
  if (view.zoom === 1) $("ruled").style.setProperty("--base", `${before.width}px`);
  view.zoom = next;
  renderZoom();
  const after = $("canvas").getBoundingClientRect();
  stage.scrollLeft += after.left + x * after.width - point.clientX;
  stage.scrollTop += after.top + y * after.height - point.clientY;
  if (state.note) drawSheet();
  placeNib();
}

const zoomStep = (by) => {
  const now = ZOOMS.findIndex((z) => z >= view.zoom - 1e-6);
  zoomTo(ZOOMS[Math.max(0, Math.min(ZOOMS.length - 1, now + by))]);
};

// ---- a word of the sheet, in the text ------------------------------------------------------
function showInText(start, end) {
  const field = $("text");
  field.focus();
  field.setSelectionRange(start, end);
  field.scrollTop = (start / Math.max(1, field.value.length)) * field.scrollHeight - field.clientHeight / 2;
}

function wireView() {
  const stage = $("stage"), box = $("sheetBox"), canvas = $("canvas");
  on("zoomIn", "click", () => zoomStep(1));
  on("zoomOut", "click", () => zoomStep(-1));
  on("zoomName", "click", () => zoomTo(1));
  stage.addEventListener("wheel", (event) => {
    if (!event.ctrlKey && !event.metaKey) return;        // a pinch on a touch pad is a wheel with Ctrl
    event.preventDefault();
    zoomTo(view.zoom * Math.exp(-event.deltaY * (event.deltaMode ? 0.05 : 0.004)), event);
  }, { passive: false });
  box.addEventListener("dblclick", (event) => {
    if (event.target.closest(".frame") || state.file || state.rest || part.choosing || state.noteText !== $("text").value) return;
    const found = wordInText($("text").value, state.note, state.page, ...placeOn(event));
    if (found) showInText(found.start, found.end);
  });
  canvas.addEventListener("pointerdown", (event) => {
    if (view.zoom === 1 || part.choosing || event.pointerType !== "mouse" || event.button) return;
    view.pan = { x: event.clientX, y: event.clientY, left: stage.scrollLeft, top: stage.scrollTop };
  });
  window.addEventListener("pointermove", (event) => {
    const over = box.getBoundingClientRect(), inside = event.clientX >= over.left && event.clientX <= over.right && event.clientY >= over.top && event.clientY <= over.bottom;
    $("markTop").hidden = $("markLeft").hidden = !inside || !state.note;
    if (inside) {
      $("markTop").style.left = `${event.clientX - over.left}px`;
      $("markLeft").style.top = `${event.clientY - over.top}px`;
    }
    if (!view.pan) return;
    stage.scrollLeft = view.pan.left - (event.clientX - view.pan.x);
    stage.scrollTop = view.pan.top - (event.clientY - view.pan.y);
  });
  window.addEventListener("pointerup", () => { view.pan = null; });
  window.addEventListener("pointercancel", () => { view.pan = null; });
  let width = innerWidth;
  window.addEventListener("resize", () => { if (innerWidth !== width) { width = innerWidth; zoomTo(1); } });      // the room is another one
  new ResizeObserver(() => { drawRulers(); placeNib(); }).observe(box);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", drawRulers);
  wireDrop();
  renderZoom();
}

// ---- a file dropped anywhere on the page ----------------------------------------------------
function wireDrop() {
  const hasFile = (event) => [...(event.dataTransfer ? event.dataTransfer.types : [])].includes("Files");
  const free = (event) => hasFile(event) && !document.querySelector("dialog[open]") && !state.status.job.running;
  let depth = 0;
  const show = (on_) => { $("dropHere").hidden = !on_; };
  window.addEventListener("dragenter", (event) => { if (free(event)) { depth += 1; show(true); } });
  window.addEventListener("dragleave", () => { depth = Math.max(0, depth - 1); if (!depth) show(false); });
  window.addEventListener("dragover", (event) => { if (hasFile(event)) event.preventDefault(); });
  window.addEventListener("drop", (event) => {
    depth = 0;
    show(false);
    if (!hasFile(event) || event.defaultPrevented) return;       // the text field takes pictures
    event.preventDefault();                                     // or the browser leaves the page for the file
    const file = event.dataTransfer.files[0];
    if (file && free(event)) { setFile(file); layoutSoon(0); }
  });
}
