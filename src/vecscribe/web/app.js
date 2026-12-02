"use strict";

const $ = (id) => document.getElementById(id);
const all = (selector) => [...document.querySelectorAll(selector)];

const state = {
  presets: null, fonts: [], profile: null, prefs: {},
  ports: [], portChosen: false,
  update: null, updated: false, waitingFor: "",      // the version being installed
  file: null,
  note: null,            // last /api/note answer
  noteText: null,        // the text it was made of
  page: 0,
  program: null,         // program of the sheet on screen
  ink: { id: 0, strokes: [] },       // what the running job draws
  look: "job",                       // while it runs: "job" or "note", a version made since
  jobNote: null,                     // the note that was on screen when it began
  status: { connected: false, job: { state: "idle", running: false } },
  probe: null,           // calibration: last raw pen position sent
};

// ---- talking to the server ------------------------------------------------
async function api(method, path, body) {
  const options = { method };
  if (body instanceof FormData) options.body = body;
  else if (body !== undefined) {
    options.body = JSON.stringify(body);
    options.headers = { "Content-Type": "application/json" };
  }
  let response;
  try {
    response = await fetch("/api/" + path, options);
  } catch (_) {
    throw new Error(t("networkError"));
  }
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    const known = data.code && STRINGS["e." + data.code];
    throw Object.assign(new Error(known ? t("e." + data.code, data.values) : data.error || `HTTP ${response.status}`), { code: data.code });
  }
  return data;
}

function toast(text, bad = false) {
  for (const old of $("toasts").children) if (old.textContent === text) old.remove();
  const box = document.createElement("div");
  box.className = bad ? "toast bad" : "toast";
  box.textContent = text;
  $("toasts").append(box);
  setTimeout(() => box.remove(), bad ? 9000 : 3500);
}

// Run an action from a button: no double clicks, errors as toasts.
async function act(button, work) {
  if (button) button.classList.add("busy");
  try {
    return await work();
  } catch (error) {
    toast(error.message, true);
  } finally {
    if (button) button.classList.remove("busy");
  }
}

const on = (id, event, work) => $(id).addEventListener(event, (e) => act(event === "click" ? e.currentTarget : null, () => work(e)));

function clock(seconds) {
  const s = Math.max(0, Math.round(seconds));
  const two = (n) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

// ---- composing -------------------------------------------------------------
function readGroup(name) {
  const out = {};
  for (const e of all(`[data-${name}]`)) {
    if (e.type === "checkbox") out[e.dataset[name]] = e.checked;
    else if (e.value !== "") out[e.dataset[name]] = Number(e.value);
  }
  return out;
}

function writeGroup(name, values) {
  for (const e of all(`[data-${name}]`)) {
    const v = values[e.dataset[name]];
    if (v === undefined) continue;
    if (e.type === "checkbox") e.checked = v;
    else e.value = v;
  }
}

function noteOptions() {
  return {
    font: $("font").value || null,
    sheet: $("sheet").value,
    overrides: { ...readGroup("sheet"), from_zero: $("fromZero").checked },
    style: readGroup("style"),
  };
}

const PHOTO = /\.(jpe?g|png|webp|bmp|gif|tiff?|heic|heif)$/i;
const isDrawing = (file) => /\.(dxf|svg)$/i.test(file.name) || (/\.pdf$/i.test(file.name) && $("pdfMode").value === "drawing");
const drawingOptions = () => Object.fromEntries(all("[data-drawing]").map((e) => [e.dataset.drawing, e.type === "checkbox" ? e.checked : e.value]));
const photoOptions = () => Object.fromEntries(all("[data-photo]").map((e) => [e.dataset.photo, e.value]));

let layoutTimer = null;
let layoutRun = 0;

function layoutSoon(delay = 350) {
  clearTimeout(layoutTimer);
  layoutTimer = setTimeout(() => act(null, layout), delay);
}

// settings: only the plotter's settings changed; a sheet being written goes on with them, so it stays in sight
async function layout({ settings = false } = {}) {
  const run = ++layoutRun;
  // the first drawing takes seconds: the fonts of the system are read for it
  const slow = setTimeout(() => { $("facts").textContent = t("layingOut"); $("download").hidden = true; $("sheetBox").classList.add("pending"); }, 300);
  try {
    await layOut(run, settings);
  } finally {
    clearTimeout(slow);
    if (run === layoutRun) $("sheetBox").classList.remove("pending");
    if (run === layoutRun) { state.note ? renderFacts() : ($("facts").textContent = ""); }
  }
}

async function layOut(run, settings) {
  saveDraft();
  const options = noteOptions();
  let note, text = null;
  if (state.file) {
    const form = new FormData();
    form.append("file", state.file);
    form.append("options", JSON.stringify({ ...options, pages: $("pdfPages").value, trace: $("pdfMode").value === "trace", pictures: $("filePictures").checked, photo: photoOptions(), ...(isDrawing(state.file) ? { drawing: drawingOptions() } : {}) }));
    note = await api("POST", "note/file", form);
  } else {
    text = $("text").value;
    note = await api("POST", "note", { ...options, text, format: $("format").value });
  }
  if (run !== layoutRun) return;      // something newer is on its way
  Object.assign(state, { note, noteText: text });
  dropPart();
  if (state.status.job.running && state.jobNote && !settings) state.look = "note";      // who changes the text wants to see it
  // the same strokes with another pen or speed: the rest of the sheet is written with them, it is no other version
  if (settings && state.jobNote && JSON.stringify(state.jobNote.sheets) === JSON.stringify(note.sheets)) state.jobNote = note;
  await showPage(Math.min(state.page, note.sheets.length - 1));
}

// The text is kept by the program, not by the browser: the page may be opened elsewhere next time.
const draft = { saved: null, busy: false, failed: false };      // saved: null until the old one is here
const draftNow = () => JSON.stringify({ text: $("text").value, format: $("format").value, note: notebook.id });

async function saveDraft() {
  if (draft.saved === null || draft.busy) return;
  draft.busy = true;
  try {
    for (let now = draftNow(); now !== draft.saved; now = draftNow()) {
      await api("PUT", "draft", JSON.parse(now));
      draft.saved = now;
      await saveOpenNote();       // the open note gets the text with the draft
    }
    draft.failed = false;
  } catch (error) {
    if (!draft.failed) toast(t("draftFailed", { reason: error.message }), true);
    draft.failed = true;
  } finally {
    draft.busy = false;
  }
}

async function loadDraft() {
  const kept = await api("GET", "draft");
  if (!state.updated && typeof kept.text === "string" && !$("text").value) {
    $("text").value = kept.text;
    if (["markdown", "plain"].includes(kept.format)) $("format").value = kept.format;
    renderTables();
    renderPictures();
  }
  await attachNote(kept.note);
  draft.saved = JSON.stringify({ text: kept.text || "", format: kept.format || "markdown", note: notebook.id });
}

// What was typed in the last moment before the page is closed.
function saveDraftAtTheEnd() {
  if (draft.saved === null || draftNow() === draft.saved) return;
  try {
    fetch("/api/draft", { method: "PUT", body: draftNow(), headers: { "Content-Type": "application/json" }, keepalive: true });
  } catch (_) { /* longer than a closing page may send; it was saved a moment ago */ }
}

async function showPage(index) {
  state.page = index;
  state.program = null;
  drawSheet();
  drawRulers();
  renderFacts();
  placeNib();
  renderPart();
  const strokes = chosenStrokes(state.note.sheets[index]);
  if (!strokes.length) return;
  const note = state.note;
  const program = await api("POST", "program", { strokes, width: note.width, height: note.height });
  if (state.note !== note || state.page !== index) return;
  state.program = program;
  renderFacts();
  countTotal();
}

function savePreferences() {
  const o = noteOptions();
  const { skip, ...overrides } = readGroup("sheet");      // how many lines are written already is different every time
  state.prefs = { ...state.prefs, font: o.font, sheet: o.sheet, overrides, style: o.style, fromZero: $("fromZero").checked, lang };
  api("PATCH", "preferences", state.prefs).catch(() => {});
}

function applyPreset() {
  const preset = state.presets.sheets.find((s) => s.name === $("sheet").value);
  if (preset) writeGroup("sheet", preset);
}

function renderSheets() {
  const chosen = $("sheet").value;
  $("sheet").replaceChildren(...state.presets.sheets.map((s) => new Option(t("s." + s.name), s.name)));
  if (chosen) $("sheet").value = chosen;
}

async function loadFonts(select) {
  state.fonts = await api("GET", "fonts");
  const chosen = select || $("font").value || state.prefs.font;
  $("font").replaceChildren(...state.fonts.map((f) => new Option(f.bundled ? f.name : `${f.name} (${t("mine")})`, f.id)));
  if (state.fonts.some((f) => f.id === chosen)) $("font").value = chosen;
  renderFontTools();
}

function renderFontTools() {
  const font = state.fonts.find((f) => f.id === $("font").value);
  $("removeFont").hidden = !font || font.bundled;
}

function setFile(file) {
  state.file = file;
  state.page = 0;
  renderTools();
  $("clearFile").hidden = !file;
  $("clearFile").textContent = file ? `${t("clearFile")}: ${file.name}` : "";
  const pdf = file && /\.pdf$/i.test(file.name), book = file && /\.(xlsx|xlsm|ods)$/i.test(file.name);
  $("pdfRow").hidden = !pdf && !book;
  $("pdfModeBox").hidden = !pdf;
  $("pdfPagesName").textContent = t(book ? "bookSheets" : "pdfPages");
  $("pdfPages").value = "";
  $("editFile").hidden = !file || PHOTO.test(file.name) || isDrawing(file);
  $("photoRow").hidden = !file || !PHOTO.test(file.name);
  $("drawingRow").hidden = !file || !isDrawing(file);
  renderFileRows();
  $("text").disabled = $("newTable").disabled = !!file;
  if (!file) $("file").value = "";
  $("picture").disabled = !!file;
  renderTables();
  renderPictures();
}

function renderFileRows() {
  const file = state.file, pdf = file && /\.pdf$/i.test(file.name);
  $("picturesRow").hidden = !(file && (/\.docx$/i.test(file.name) || pdf && $("pdfMode").value === "text"));
}

// The file goes to the text field: its words and tables can be edited there.
async function editFile() {
  const form = new FormData(), book = /\.(xlsx|xlsm|ods|csv|tsv)$/i.test(state.file.name);
  form.append("file", state.file);
  form.append("pages", $("pdfPages").value);
  form.append("pictures", $("filePictures").checked);
  const { text, format } = await api("POST", "file/text", form), lost = $("leftOut").textContent;
  await keepText();
  setFile(null);
  $("text").value = text;
  $("format").value = format;
  renderTables();
  renderPictures();
  await layout();
  if (lost) toast(lost, true);
  const [first] = tablesOf(text);
  if (book && first) openTable(first.model, first);
  else $("text").focus();
}

// The text of a photo goes to the text field, where it can be corrected.
async function readPhotoText() {
  const form = new FormData();
  form.append("file", state.file);
  form.append("rotate", photoOptions().rotate);
  $("readText").textContent = t("readingText");
  try {
    const { text } = await api("POST", "photo/text", form);
    await keepText();
    setFile(null);
    $("text").value = text;
    $("format").value = "plain";        // what was read is not Markdown
    renderTables();
    toast(t("readTextDone"));
    await layout();
    $("text").focus();
  } finally {
    $("readText").textContent = t("readText");
  }
}

async function addFont(file) {
  $("ttfInfo").textContent = t("converting");
  try {
    const form = new FormData();
    form.append("file", file);
    const info = await api("POST", "fonts", form);
    await loadFonts(info.id);
    $("ttfInfo").textContent = t("fontReady", { name: info.name, n: info.glyphs });
    savePreferences();
    await layout();
  } catch (error) {
    $("ttfInfo").textContent = "";
    throw error;
  } finally {
    $("ttf").value = "";
  }
}

// ---- the sheet ---------------------------------------------------------------
const PAPER = "#fefefe", INK = "#1b2f86", PENCIL = "#b9c3d6";

function drawSheet() {
  const note = state.rest || state.note;
  renderStretch();
  const canvas = $("canvas");
  const most = 8192 / Math.max(note.width, note.height);        // a canvas can be no larger
  const k = Math.min(most, Math.max(1, window.devicePixelRatio || 1) * 4.6 * view.zoom);     // pixels per millimetre
  canvas.width = Math.round(note.width * k);
  canvas.height = Math.round(note.height * k);
  $("ruled").style.setProperty("--wide", `${Math.round(note.width * 4.6)}px`);
  $("ruled").style.setProperty("--shape", note.width / note.height);
  const c = canvas.getContext("2d");
  c.setTransform(k, 0, 0, k, 0, 0);
  c.fillStyle = PAPER;
  c.fillRect(0, 0, note.width, note.height);
  drawGrid(c, note);
  drawReach(c, note);
  c.lineWidth = 0.4;
  c.lineCap = c.lineJoin = "round";
  const strokes = state.rest ? state.rest.strokes : note.sheets[state.page];
  $("empty").hidden = strokes.length > 0;
  if (state.rest) return drawRest(c);
  const job = state.status.job;
  if (!job.running || state.look === "note" || job.label !== sheetLabel() || state.ink.id !== job.id) return drawPart(c, strokes) || strokeAll(c, strokes, INK);
  // while writing: the plan in pencil, what is already on paper in ink
  strokeAll(c, state.ink.strokes.slice(job.drawn), PENCIL);
  strokeAll(c, state.ink.strokes.slice(0, job.drawn), INK);
}

function strokeAll(c, strokes, color) {
  c.strokeStyle = color;
  c.beginPath();
  for (const s of strokes) {
    c.moveTo(s[0], s[1]);
    if (s.length === 2) c.lineTo(s[0] + 0.01, s[1]);     // a dot
    for (let i = 2; i < s.length; i += 2) c.lineTo(s[i], s[i + 1]);
  }
  c.stroke();
}

// Program lines acknowledged so far, if the sheet on screen is being written.
// The job keeps its own strokes: the text on the page may be another one by now.
// While a sheet is written the page may already show the next version of it.
function renderLook() {
  const job = state.status.job, changed = job.running && state.jobNote && state.jobNote !== state.note && job.label === sheetLabel();
  $("look").hidden = !changed;
  if (!changed) return;
  const fresh = state.look === "note";
  $("lookText").textContent = t(fresh ? "lookNew" : "lookJob");
  $("lookOther").textContent = t(fresh ? "lookNewButton" : "lookJobButton");
}

async function loadInk(job) {
  Object.assign(state, { look: "job", jobNote: state.note });
  state.ink = { id: job.id, strokes: [] };
  state.ink = await api("GET", "job/ink");
  if (state.note) drawSheet();
}

const sheetLabel = () => `sheet ${state.page + 1}${partBox() ? " part" : ""}`;

// Where the pen is on the sheet, from the plotter's own position.
function placeNib() {
  const nib = $("nib");
  const m = state.status.machine || {};
  const known = state.status.connected && state.status.readiness && state.status.readiness.origin;
  nib.hidden = !(known && m.wpos && state.note && state.profile) || (state.status.job.running && state.look === "note");
  if (nib.hidden) return;
  const unit = { right: [1, 0], left: [-1, 0], up: [0, -1], down: [0, 1] };
  const { corner, x_dir: xd, y_dir: yd } = state.profile.axes;
  const { width, height } = state.note;
  const x = (corner.endsWith("right") ? width : 0) + m.wpos[0] * unit[xd][0] + m.wpos[1] * unit[yd][0];
  const y = (corner.startsWith("bottom") ? height : 0) + m.wpos[0] * unit[xd][1] + m.wpos[1] * unit[yd][1];
  const box = $("canvas").getBoundingClientRect();
  nib.style.transform = `translate(${(x / width) * box.width}px, ${(y / height) * box.height}px)`;
}

function drawGrid(c, note) {
  const { cell, x, y } = note.grid;
  if (!(cell > 0)) return;
  c.strokeStyle = "#cfe0ee";
  c.lineWidth = 0.15;
  c.beginPath();
  for (let gx = x % cell; gx <= note.width; gx += cell) { c.moveTo(gx, 0); c.lineTo(gx, note.height); }
  for (let gy = y % cell; gy <= note.height; gy += cell) { c.moveTo(0, gy); c.lineTo(note.width, gy); }
  c.stroke();
}

function drawReach(c, note) {          // shade what the carriage cannot get to
  const [x0, y0, x1, y1] = note.reach;
  if (x0 <= 0 && y0 <= 0 && x1 >= note.width && y1 >= note.height) return;
  c.fillStyle = "rgba(90, 85, 70, .16)";
  c.beginPath();
  c.rect(0, 0, note.width, note.height);
  c.rect(x0, y0, x1 - x0, y1 - y0);
  c.fill("evenodd");
}

function ratio(scale) {
  const n = (value) => String(Number(value.toFixed(2)));
  return scale >= 1 ? `${n(scale)}:1` : `1:${n(1 / scale)}`;
}

function renderFacts() {
  const note = state.note;
  if (!note) return;
  renderPager(note.sheets.length);
  const r = state.program && state.program.report;
  const scale = note.scale ? " · " + t("factsScale", { scale: ratio(note.scale) }) : "";
  const full = !note.sheets[state.page].length && state.page + 1 < note.sheets.length;
  $("facts").textContent = full ? t("sheetFull", { i: state.page + 2 }) : r ? t("facts", { strokes: r.strokes, time: clock(r.seconds) }) + scale + totalText() + (note.mode ? " · " + t("photoChose", { mode: t(note.mode === "pen" ? "photoPen" : "photoLines").split(":")[0].toLowerCase() }) : "") : "";
  $("download").hidden = !r;
  const [x0, y0, x1, y1] = note.reach;
  const out = state.profile && state.profile.axes.calibrated && (note.width - (x1 - x0) > 5 || note.height - (y1 - y0) > 5);
  $("beyond").hidden = !out;
  $("beyond").parentElement.classList.toggle("noted", !!out);
  if (out) $("beyondText").textContent = t("beyond", { w: Math.round(x1 - x0), h: Math.round(y1 - y0), sw: note.width, sh: note.height });
  renderLook();
  $("missing").hidden = !note.missing.length;
  $("missing").textContent = t("missing", { list: note.missing.slice(0, 30).join(" ") });
  const lost = Object.entries(note.left_out || {}).map(([what, n]) => t("leftOut." + what, { n }));
  $("leftOut").hidden = !lost.length;
  $("leftOut").textContent = lost.join(" ");
  $("problems").hidden = !(note.problems || []).length;
  $("problems").textContent = (note.problems || []).map(problemText).join(". ");
  $("write").textContent = t(partBox() ? "writePart" : "writeSheet", { i: state.page + 1 });
  $("write").disabled = !r || state.status.job.running;
}

function renderPager(n) {
  const pager = $("pager");
  pager.hidden = n < 2;
  if (pager.childElementCount !== n) {
    pager.replaceChildren(...Array.from({ length: n }, (_, i) => {
      const b = document.createElement("button");
      b.textContent = i + 1;
      b.addEventListener("click", () => act(null, () => showPage(i)));
      return b;
    }));
  }
  [...pager.children].forEach((b, i) => {
    b.title = t("sheetOf", { i: i + 1, n });
    b.disabled = state.status.job.running && i !== state.page;
    if (i === state.page) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
}

function download() {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([state.program.gcode], { type: "text/plain" }));
  link.download = `sheet-${state.page + 1}.gcode`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

// ---- the plotter ---------------------------------------------------------------
async function refresh() {
  try {
    applyStatus(await api("GET", "status"));
  } catch (_) {
    $("link").className = "link bad";
    $("linkText").textContent = t("networkError");
  }
}

function applyStatus(status) {
  const before = state.status;
  state.status = status;
  const m = status.machine || {};
  const alarm = status.stopped || m.state === "Alarm";
  $("link").className = "link " + (status.connected ? (alarm ? "bad" : "on") : "off");
  const where = m.wpos ? ` · X${m.wpos[0].toFixed(1)} Y${m.wpos[1].toFixed(1)}` : "";
  const name = STRINGS["m." + m.state] ? t("m." + m.state) : m.state || "";
  $("linkText").textContent = status.connected ? `${status.port} · ${name}${where}` : t("notConnected");
  $("live").hidden = !status.connected;
  $("offlineHint").hidden = status.connected;
  $("port").disabled = $("address").disabled = status.connected;
  if (status.connected && $("port").value !== OTHER) selectPort(status.port);
  $("connect").textContent = t(status.connected ? "disconnect" : "connect");
  $("connect").classList.toggle("primary", !status.connected);
  $("alarm").hidden = !alarm;
  $("alarmText").textContent = t(status.stopped ? "alarmStopped" : "alarmState");
  const onZ = $("mechanism").value === "z";
  $("motors").hidden = !(status.motors === "released" && onZ);
  $("motorsHeld").hidden = !(status.motors === "held" && onZ);
  $("motorsAlways").hidden = !(status.motors === "always" && onZ);
  $("motorsLeft").hidden = !status.motors_left_on;
  $("quit").disabled = !!status.job.running;
  $("stopTop").hidden = !status.connected;
  $("install").disabled = !!status.job.running;
  let next = null;
  for (const li of all(".steps li")) {
    const ok = !!(status.readiness && status.readiness[li.dataset.ready]);
    li.classList.toggle("ok", ok);
    if (!ok && !next) next = li;
  }
  for (const li of all(".steps li")) li.classList.toggle("next", li === next);
  $("parkHint").hidden = !next || next.dataset.ready !== "origin";
  renderJob(status.job, before.job);
  renderFacts();
  renderRest();
  renderPart();
  if (status.job.running && status.job.id !== state.ink.id) loadInk(status.job).catch(() => {});
  if (state.note && (status.job.running || before.job.running)) drawSheet();
  placeNib();
  wizardStatus(status);
  tourStatus(status, before);
}

function renderJob(job, before) {
  const ratio = job.running && job.total ? job.sent / job.total : 0;
  $("bar").style.transform = `scaleX(${ratio.toFixed(4)})`;
  $("progress").hidden = !job.running;
  const waiting = ["paused", "held"].includes(job.state);
  $("bar").classList.toggle("held", waiting);
  $("jobButtons").hidden = !job.running;
  $("pause").textContent = t(waiting ? "resume" : "pause");
  $("pause").classList.toggle("primary", waiting);
  $("pause").disabled = !waiting && job.state !== "running";
  $("cancel").disabled = !["running", "pausing", "paused", "held"].includes(job.state);
  $("pausedSettings").hidden = job.state !== "paused";
  $("outline").disabled = $("scribble").disabled = job.running;
  $("zero").disabled = job.running && job.state !== "paused";
  const values = { sent: job.sent, total: job.total, time: clock(job.elapsed), estimate: clock(job.estimate || 0), error: job.error };
  $("goHome").disabled = job.running && job.state !== "paused";
  const stays = job.state === "finishing" && job.label !== "outline" && state.profile && !state.profile.go_home;
  $("jobText").textContent = job.state === "idle" ? "" : t("job" + job.state[0].toUpperCase() + job.state.slice(1) + (stays ? "Here" : ""), values);
  if (before && before.running && !job.running) jobEnded(job, values);
  showJobTitle(job);
}

function jobEnded(job, values) {
  jobFinished(job, values, state.prefs.notify);
  if (job.warning) toast(t("penMayBeDown", { why: job.warning }), true);
  if (job.state === "failed") return toast(t("jobFailed", values), true);
  if (job.state !== "done") return;
  if (["outline", "scribble"].includes(job.label)) return toast(t(job.label + "Done"));
  toast(t("jobDone", values));
  const n = state.note ? state.note.sheets.length : 0;
  if (job.label === sheetLabel() && !partBox() && state.page < n - 1) {
    askForNext(state.page + 2, n);          // before the page is turned
    act(null, () => showPage(state.page + 1));
  }
}

const command = async (action, extra = {}) => { await api("POST", "command", { action, ...extra }); await refresh(); };

// ---- ports ------------------------------------------------------------------------
const OTHER = "other";      // a typed address

/** A real list: suggestions of a text field are filtered by what it already holds. */
function renderPorts() {
  const label = (p) => p.port === "demo" ? t("demoPort") : p.name ? `${p.port} · ${p.name}` : p.port;
  const wanted = $("port").value;
  $("port").replaceChildren(...state.ports.map((p) => new Option(label(p), p.port)), new Option(t("otherPort"), OTHER));
  selectPort(wanted);
}

function selectPort(port) {
  if ([...$("port").options].some((o) => o.value === port)) $("port").value = port;
  $("addressRow").hidden = $("port").value !== OTHER;
}

async function loadPorts() {
  const ports = await api("GET", "ports");
  if (JSON.stringify(ports) === JSON.stringify(state.ports)) return;
  const before = new Set(state.ports.map((p) => p.port));
  const added = ports.find((p) => !before.has(p.port));
  state.ports = ports;
  renderPorts();
  // the plotter was plugged in just now; never override a choice the person made
  if (added && before.size && !state.portChosen) selectPort(added.port);
}

const chosenPort = () => ($("port").value === OTHER ? $("address").value.trim() : $("port").value);

async function toggleConnection() {
  if (state.status.connected) {
    await api("POST", "disconnect");
  } else {
    $("linkText").textContent = t("connecting");
    await api("POST", "connect", { port: chosenPort() });
    state.probe = null;
    await loadProfile();
  }
  await refresh();
}

// ---- calibration ------------------------------------------------------------------
const byZ = () => $("mechanism").value === "z";

async function loadProfile() {
  state.profile = await api("GET", "profile");
  renderProfile();
}

async function saveProfile(patch) {
  state.profile = await api("PATCH", "profile", patch);
  renderProfile();
  toast(t("saved"));
  await refresh();
  await layout({ settings: true });       // reach, speeds and pen are part of every program
}

function renderProfile() {
  const { pen, axes, motion, travel_x: tx, travel_y: ty, original_g54: g54 } = state.profile;
  $("mechanism").value = pen.mechanism;
  $("zFeed").value = pen.z_feed;
  $("delayUp").value = pen.delay_up;
  $("delayDown").value = pen.delay_down;
  for (const id of ["xDir", "yDir"]) {
    $(id).replaceChildren(...["right", "left", "up", "down"].map((d) => new Option(t("dir" + d[0].toUpperCase() + d.slice(1)), d)));
  }
  $("xDir").value = axes.x_dir;
  $("yDir").value = axes.y_dir;
  $("corner").value = axes.corner;
  $("travelX").value = tx;
  $("travelY").value = ty;
  $("drawFeed").value = motion.draw_feed;
  $("travelFeed").value = motion.travel_feed;
  $("simplify").value = motion.simplify;
  $("restoreG54").hidden = !g54;
  $("goHome").checked = state.profile.go_home;
  $("stayHint").hidden = state.profile.go_home;
  const corner = { "top-left": "topLeft", "top-right": "topRight", "bottom-left": "bottomLeft", "bottom-right": "bottomRight" }[axes.corner];
  $("parkHint").textContent = t("parkHint", { corner: t(corner) });
  renderPen();
}

function renderPen() {
  const pen = state.profile.pen;
  $("penUp").value = byZ() ? pen.z_up : pen.s_up;
  $("penDown").value = byZ() ? pen.z_down : pen.s_down;
  $("zeroZ").hidden = !byZ();
  state.probe = null;
  renderProbe();
}

function renderProbe() {
  $("probe").textContent = state.probe === null ? "?" : byZ() ? `Z ${state.probe.toFixed(1)}` : `S ${state.probe}`;
  for (const b of all("[data-probe]")) {
    const step = Number(b.dataset.probe) * (byZ() ? 0.1 : 1);
    b.textContent = (step > 0 ? "+" : "−") + Math.abs(step);
  }
}

async function probe(steps) {
  const wpos = (state.status.machine || {}).wpos;
  const from = state.probe !== null ? state.probe : byZ() && wpos ? Math.round(wpos[2] * 10) / 10 : 0;
  const limit = byZ() ? state.profile.pen.z_limit : state.profile.pen.s_max;
  const next = byZ() ? Math.round((from + steps * 0.1) * 10) / 10 : from + steps;
  const value = Math.min(limit, Math.max(byZ() ? -limit : 0, next));
  await command("pen_probe", { mechanism: $("mechanism").value, value });
  state.probe = value;
  renderProbe();
}

function take(id) {
  if (state.probe === null) throw new Error(t("moveFirst"));
  $(id).value = state.probe;
}

const number = (id) => Number($(id).value);

const savePen = () => saveProfile({ pen: {
  mechanism: $("mechanism").value,
  ...(byZ() ? { z_up: number("penUp"), z_down: number("penDown") } : { s_up: number("penUp"), s_down: number("penDown") }),
  z_feed: number("zFeed"), delay_up: number("delayUp"), delay_down: number("delayDown"), calibrated: true,
} });

async function saveAxes() {
  const sideways = (id) => ["left", "right"].includes($(id).value);
  if (sideways("xDir") === sideways("yDir")) throw new Error(t("sameEdge"));
  await saveProfile({
    axes: { x_dir: $("xDir").value, y_dir: $("yDir").value, corner: $("corner").value, calibrated: true },
    travel_x: number("travelX"), travel_y: number("travelY"),
  });
}

const saveSpeed = () => saveProfile({ motion: {
  draw_feed: number("drawFeed"), travel_feed: number("travelFeed"), simplify: number("simplify") } });

// ---- wiring --------------------------------------------------------------------------
function wireCompose() {
  $("text").addEventListener("input", () => layoutSoon());
  $("file").addEventListener("change", (e) => { if (e.target.files[0]) { setFile(e.target.files[0]); layoutSoon(0); } });
  $("clearFile").addEventListener("click", () => { setFile(null); layoutSoon(0); });
  on("editFile", "click", editFile);
  wireTables();
  wirePictures();
  wireNotes();
  wirePart();
  wireRest();
  wireTools();
  wireFonts();
  $("pdfMode").addEventListener("change", renderFileRows);
  $("pdfMode").addEventListener("change", () => { $("editFile").hidden = !state.file || isDrawing(state.file); $("drawingRow").hidden = !state.file || !isDrawing(state.file); });
  for (const e of [$("format"), $("pdfMode"), $("pdfPages"), $("filePictures"), ...all("[data-photo], [data-drawing]")]) e.addEventListener("change", () => layoutSoon(0));
  $("sheet").addEventListener("change", applyPreset);
  $("font").addEventListener("change", renderFontTools);
  for (const e of [...all("[data-sheet], [data-style]"), $("sheet"), $("font"), $("fromZero")]) {
    e.addEventListener("change", () => { savePreferences(); layoutSoon(0); });
  }
  on("readText", "click", readPhotoText);
  on("ttf", "change", async (e) => { if (e.target.files[0]) await addFont(e.target.files[0]); });
  on("removeFont", "click", async () => {
    await api("DELETE", "fonts/" + encodeURIComponent($("font").value));
    await loadFonts(state.fonts[0].id);
    savePreferences();
    await layout();
  });
  $("download").addEventListener("click", download);
}

async function quit() {
  if (state.status.connected && !window.confirm(t("quitConfirm"))) return;
  await saveDraft();
  const { motors_left_on: left } = await api("POST", "quit");
  clearInterval(state.polling);
  $("offText").textContent = t(left ? "motorsLeft" : "offText");
  $("off").addEventListener("cancel", (e) => e.preventDefault());
  for (const open of all("dialog[open]")) open.close();
  $("off").showModal();
}

function wirePlotter() {
  on("connect", "click", toggleConnection);
  on("quit", "click", quit);
  for (const b of all("[data-stop]")) b.addEventListener("click", () => act(null, () => command("stop")));
  on("unlock", "click", () => command("unlock"));
  for (const b of all("[data-jog]")) {
    b.addEventListener("click", () => act(b, () => command("jog_page", { direction: b.dataset.jog, value: Number($("step").value) })));
  }
  on("home", "click", () => command("go_home"));
  on("goHome", "change", async () => {
    try {
      await saveProfile({ go_home: $("goHome").checked });
    } catch (e) {
      renderProfile();      // what was not saved is not shown
      throw e;
    }
  });
  on("zero", "click", async () => {
    if (!window.confirm(t("zeroConfirm"))) return;
    await command("zero");
    toast(t("zeroDone"));
  });
  on("outline", "click", async () => {
    await api("POST", "outline", { width: state.note.width, height: state.note.height });
    await refresh();
  });
  const lookAt = (look) => {
    state.look = look;
    if (state.note) drawSheet();
    placeNib();
    renderLook();
  };
  on("lookOther", "click", () => lookAt(state.look === "note" ? "job" : "note"));
  on("write", "click", async () => {
    await api("POST", "draw", { gcode: state.program.gcode, label: sheetLabel(), width: state.note.width, height: state.note.height });
    await refresh();
  });
  on("pause", "click", async () => {
    const resumes = ["paused", "held"].includes(state.status.job.state);
    await api("POST", resumes ? "job/resume" : "job/pause");
    if (resumes && state.look === "note") lookAt("job");      // who goes on wants to follow the pen
    await refresh();
  });
  on("cancel", "click", async () => { await api("POST", "job/cancel"); await refresh(); });
  for (const b of all("[data-do]")) {
    b.addEventListener("click", () => act(b, async () => {
      if (b.dataset.confirm && !window.confirm(t(b.dataset.confirm))) return;
      await command(b.dataset.do);
      if (b.dataset.do === "zero_z") { state.probe = 0; renderProbe(); }
    }));
  }
}

function wireCalibration() {
  const dialog = $("dialog");
  for (const b of all("[data-calibrate]")) b.addEventListener("click", () => { dialog.append($("toasts")); dialog.showModal(); });
  for (const b of all("[data-wizard]")) b.addEventListener("click", () => { dialog.close(); openWizard(b.dataset.wizard); });
  dialog.addEventListener("close", () => { if (!$("wizard").open) document.body.append($("toasts")); });
  $("mechanism").addEventListener("change", () => { renderPen(); applyStatus(state.status); });
  for (const b of all("[data-probe]")) b.addEventListener("click", () => act(b, () => probe(Number(b.dataset.probe))));
  for (const b of all("[data-axis]")) b.addEventListener("click", () => act(b, () => command("jog", b.dataset.axis === "x" ? { dx: 10 } : { dy: 10 })));
  on("takeUp", "click", () => take("penUp"));
  on("takeDown", "click", () => take("penDown"));
  on("savePen", "click", savePen);
  on("saveAxes", "click", saveAxes);
  on("saveSpeed", "click", saveSpeed);
}

// ---- updates ------------------------------------------------------------------
const DRAFT = "vecscribe-after-update";
const SILENCE = 45000;      // ms; a restart takes a few seconds, more under an antivirus
const installing = (u) => ["downloading", "checking", "restarting", "lost"].includes(u.state);

function renderUpdate() {
  const u = state.update;
  if (!u) return;
  const working = installing(u);
  $("version").textContent = u.current;
  $("updateText").textContent = u.available ? t("newVersion", { v: u.latest }) : u.latest ? t("upToDate") : t("neverChecked");
  $("news").hidden = !u.available;
  const percent = u.total ? Math.floor(100 * u.done / u.total) : 0;
  const failed = u.state === "failed" ? t(STRINGS["e." + u.code] ? "e." + u.code : "e.update_failed") : "";
  $("newsText").textContent = working ? t("u." + u.state, { v: u.latest, n: percent }) : failed || t("newVersion", { v: u.latest });
  $("newsProgress").hidden = u.state !== "downloading";
  $("newsBar").style.transform = `scaleX(${percent / 100})`;
  $("newsPage").href = u.page;
  $("newsPage").textContent = t(u.can_install ? "whatsNew" : "getIt");
  $("install").hidden = working || !u.can_install;
  $("install").textContent = t(failed ? "updateRetry" : "updateNow");
}

async function loadUpdate() {
  state.update = await api("GET", "update");
  renderUpdate();
}

async function installUpdate() {
  if (state.status.connected && !confirm(t("updateConfirm"))) return;
  state.update = await api("POST", "update/install");
  followUpdate();
}

// Follows the download, then waits for the new program to answer, however long:
// when it has to be started by hand, the page still finds it.
async function followUpdate() {
  state.waitingFor = state.update.latest;
  renderUpdate();
  const problem = await untilUpdated();
  state.waitingFor = "";
  renderUpdate();
  if (problem) toast(t(problem), true);
}

async function untilUpdated() {
  let heard = Date.now();
  for (;;) {
    await new Promise((done) => setTimeout(done, state.update.state === "lost" ? 2000 : 500));
    try {
      state.update = await api("GET", "update");
      heard = Date.now();
    } catch (_) {
      state.update = { ...state.update, state: Date.now() - heard > SILENCE ? "lost" : "restarting" };
    }
    renderUpdate();
    if (state.update.state === "failed") return "";             // the banner tells why
    if (state.update.current === state.waitingFor) { reloadAfterUpdate(); return ""; }
    if (state.update.state === "idle") return "notReplaced";    // back, but the old one
  }
}

function reloadAfterUpdate() {
  try {
    sessionStorage.setItem(DRAFT, JSON.stringify({ text: $("text").value, format: $("format").value }));
  } catch (_) { /* a private window: the text is typed again */ }
  location.reload();
}

function restoreDraft() {
  try {
    const draft = JSON.parse(sessionStorage.getItem(DRAFT));
    sessionStorage.removeItem(DRAFT);
    if (!draft) return false;
    $("text").value = draft.text;
    $("format").value = draft.format;
    renderTables();
    return true;
  } catch (_) {
    return false;
  }
}

async function startUpdates() {
  $("autoCheck").checked = state.prefs.checkUpdates !== false;
  $("autoCheck").addEventListener("change", () => {
    state.prefs.checkUpdates = $("autoCheck").checked;
    savePreferences();
  });
  on("install", "click", installUpdate);
  on("checkUpdate", "click", async () => { state.update = await api("POST", "update/check"); renderUpdate(); });
  await loadUpdate();
  setTimeout(() => loadUpdate().catch(() => {}), 4000);       // the answer of GitHub
  setInterval(() => { if (!state.waitingFor) loadUpdate().catch(() => {}); }, 10 * 60 * 1000);
  if (installing(state.update)) followUpdate();
  if (state.updated) toast(t("updated", { v: state.update.current }));
}

function setLang(value) {
  lang = value;
  $("lang").value = value;
  translate();
  if (state.presets) renderSheets();
  if (state.profile) renderProfile();
  if (state.ports.length) renderPorts();
  renderUpdate();
  renderTables();
  renderPictures();
  renderNoteHead();
  renderPart();
  renderStretch();
  renderRest();
  renderTools();
  renderCoach(false);
  applyStatus(state.status);
}

async function start() {
  wireCompose();
  wirePlotter();
  wireStretch();
  wireView();
  wireCalibration();
  wireWizard();
  wireTour();
  state.prefs = await api("GET", "preferences").catch(() => ({}));
  setLang(state.prefs.lang || (/^(ru|uk|be|kk)/.test(navigator.language || "") ? "ru" : "en"));
  $("lang").addEventListener("change", (e) => { setLang(e.target.value); savePreferences(); });
  wireNotify();
  state.presets = await api("GET", "presets");
  renderSheets();
  if (state.prefs.sheet) $("sheet").value = state.prefs.sheet;
  applyPreset();
  writeGroup("style", state.presets.style);
  writeGroup("sheet", state.prefs.overrides || {});
  writeGroup("style", state.prefs.style || {});
  $("fromZero").checked = state.prefs.fromZero !== false;
  await loadFonts();
  await loadProfile();
  await loadPorts();
  state.updated = restoreDraft();
  await act(null, loadDraft);
  window.addEventListener("pagehide", saveDraftAtTheEnd);
  $("port").addEventListener("change", () => {
    state.portChosen = true;
    selectPort($("port").value);
    if ($("port").value === OTHER) $("address").focus();
  });
  setInterval(() => { if (!state.status.connected) loadPorts().catch(() => {}); }, 3000);
  await layout();
  await refresh();
  state.polling = setInterval(refresh, 700);
  window.addEventListener("resize", placeNib);
  if (state.prefs.tutorial !== "done") welcome();
  await startUpdates();
}

act(null, start);
