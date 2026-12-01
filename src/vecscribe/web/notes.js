"use strict";

// My notes: texts kept by name, each with its earlier versions.
// The open note is written together with the draft; whatever a program action is about to replace is kept first.
// Nothing here touches the page at load.

const MIN_KEPT = 20;                    // characters; a shorter text is not worth a note of its own

// ---- plain helpers -------------------------------------------------------------------------
/** Whether a text that belongs to no note is long enough to be kept as one. */
const noteKeepable = (text, noteId) => !noteId && text.trim().length >= MIN_KEPT;

/** "5 minutes ago" for a moment in seconds; a date when it is a week or more. */
function whenText(seconds, now = Date.now(), language = "en") {
  const diff = seconds - now / 1000, past = Math.abs(diff), sign = diff < 0 ? -1 : 1;
  const words = new Intl.RelativeTimeFormat(language, { numeric: "auto" });
  if (past < 45) return words.format(0, "second");
  for (const [limit, unit, size] of [[3600, "minute", 60], [86400, "hour", 3600], [604800, "day", 86400]]) {
    if (past < limit) return words.format(sign * Math.max(1, Math.floor(past / size)), unit);
  }
  const date = new Date(seconds * 1000), thisYear = date.getFullYear() === new Date(now).getFullYear();
  return date.toLocaleDateString(language, { day: "numeric", month: "long", ...(thisYear ? {} : { year: "numeric" }) });
}

/** The notes whose name has all the words asked for, in any case. */
function findNotes(notes, query) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return notes.filter((n) => words.every((w) => n.title.toLowerCase().includes(w)));
}

const noteTitle = (note) => note.title || t("noteUnnamed");

// ---- the open note -------------------------------------------------------------------------
// rev: what the server said last, so that it can tell a write that has missed another tab's.
const notebook = { id: "", title: "", rev: null, saved: null, failed: false, line: Promise.resolve(), all: null, versions: [], chosen: null, shown: null };

const noteKey = () => $("text").value + "\0" + $("format").value;

/** One write at a time, in the order asked. */
function inLine(work) {
  const run = notebook.line.then(work, work);
  notebook.line = run.catch(() => {});
  return run;
}

function renderNoteHead() {
  const name = $("noteName");
  if (document.activeElement !== name) name.value = notebook.id ? notebook.title : "";
  name.placeholder = t("noteUnnamed");
  $("noteList").classList.toggle("on", !!notebook.id);
}

/** The text goes into the open note, as a version too when asked.  Throws. */
function writeNote(snapshot = false) {
  return inLine(async () => {
    const id = notebook.id, key = noteKey();
    if (!id || (!snapshot && key === notebook.saved)) return;
    const saved = await api("PUT", "notes/" + id, { text: $("text").value, format: $("format").value, snapshot, rev: notebook.rev });
    if (notebook.id !== id) return;
    Object.assign(notebook, { rev: saved.rev, title: saved.title, saved: key, failed: false });
    renderNoteHead();
  });
}

/** With the draft: a failure is told once, and the draft goes on. */
async function saveOpenNote() {
  try {
    await writeNote();
  } catch (error) {
    if (error.code === "no_note") {
      Object.assign(notebook, { id: "", rev: null, saved: null });
      renderNoteHead();
      toast(t("noteGone"), true);
    } else if (!notebook.failed) {
      toast(t("noteFailed", { reason: error.message }), true);
    }
    if (error.code !== "no_note") notebook.failed = true;
  }
}

/**
 * Before a program action replaces the whole text: a version of the open note, or a note of its own
 * when the text belongs to none and is long enough.  Throws: then the text must not be replaced.
 */
async function keepText(snapshot = true) {
  const text = $("text").value;
  if (notebook.id) return snapshot ? writeNote(true).then(() => !!text.trim() && toast(t("noteKept"))) : writeNote();
  if (!noteKeepable(text, notebook.id)) return;
  await api("POST", "notes", { text, format: $("format").value });
  toast(t("noteKept"));
}

function putText(text, format) {
  if (state.file) setFile(null);
  $("text").value = text;
  $("format").value = format;
  renderTables();
  renderPictures();
  $("text").dispatchEvent(new Event("input"));
}

function detachNote() {
  Object.assign(notebook, { id: "", rev: null, saved: null, title: "", versions: [], chosen: null });
  renderNoteHead();
}

async function newNote() {
  await keepText(false);
  detachNote();
  putText("", $("format").value);
  $("text").focus();
}

async function openNote(id) {
  if (id === notebook.id) return;
  await keepText(false);
  const note = await api("GET", "notes/" + id);
  Object.assign(notebook, { id: note.id, rev: note.rev, title: note.title, saved: note.text + "\0" + note.format, versions: [], chosen: null });
  putText(note.text, note.format);
  renderNoteHead();
}

/** At the start: the draft says which note it belongs to.  Its text is newer than the note's, and is written into it. */
async function attachNote(id) {
  if (!id) return;
  try {
    const note = await api("GET", "notes/" + id);
    Object.assign(notebook, { id: note.id, rev: note.rev, title: note.title, saved: note.text + "\0" + note.format });
  } catch (_) {
    detachNote();
  }
  renderNoteHead();
}

async function nameNote() {
  const title = $("noteName").value.trim();
  if (!notebook.id) {
    if (!title) return;
    const made = await api("POST", "notes", { title, text: $("text").value, format: $("format").value });
    Object.assign(notebook, { id: made.id, rev: made.rev, title: made.title, saved: noteKey() });
  } else if (title !== notebook.title) {
    notebook.title = (await api("PATCH", "notes/" + notebook.id, { title })).title;
  }
  renderNoteHead();
}

// ---- the dialog ----------------------------------------------------------------------------
async function openNotes() {
  await saveOpenNote();
  $("notesSearch").value = "";
  $("notesDialog").append($("toasts"));       // above the dialog
  $("notesDialog").showModal();
  await renderNotes();
}

const closeNotes = () => $("notesDialog").close();

async function renderNotes() {
  const [{ notes }, { notes: deleted }] = await Promise.all([api("GET", "notes"), api("GET", "notes?deleted=true")]);
  notebook.all = notes;
  showNotes();
  $("notesTrash").replaceChildren(...deleted.map(deletedRow));
  $("notesDeleted").hidden = !deleted.length;
  await renderVersions();
}

function showNotes() {
  const shown = findNotes(notebook.all || [], $("notesSearch").value);
  $("notesList").replaceChildren(...shown.map(noteRow));
  $("notesEmpty").hidden = !!shown.length;
  $("notesEmpty").textContent = t(notebook.all && notebook.all.length ? "notesNone" : "notesEmpty");
}

const noteFacts = (note) => `${whenText(note.changed, Date.now(), lang)} · ${t("noteSize", { n: note.size })}`;

function noteRow(note) {
  const open = note.id === notebook.id, name = el("span", { class: "grow" }, el("b", {}, noteTitle(note)), el("span", { class: "hint" }, noteFacts(note) + (open ? ` · ${t("noteIsOpen")}` : "")));
  const rename = el("button", { type: "button", class: "quiet", onclick: () => act(null, () => startRename(note, name)) }, t("noteRename"));
  return el("li", { class: open ? "noteRow current" : "noteRow" },
    el("button", { type: "button", class: "noteOpen", onclick: (e) => act(e.currentTarget, async () => { await openNote(note.id); closeNotes(); }) }, name),
    rename,
    el("button", { type: "button", class: "quiet", onclick: (e) => act(e.currentTarget, () => copyNote(note)) }, t("noteCopy")),
    el("button", { type: "button", class: "quiet", onclick: (e) => act(e.currentTarget, () => deleteNote(note)) }, t("noteDelete")));
}

function deletedRow(note) {
  return el("li", { class: "noteRow" }, el("span", { class: "grow" }, el("b", {}, noteTitle(note)), el("span", { class: "hint" }, noteFacts(note))),
    el("button", { type: "button", class: "quiet", onclick: (e) => act(e.currentTarget, async () => { await api("POST", `notes/${note.id}/restore`); await renderNotes(); }) }, t("noteRestore")));
}

// The name in the list becomes a field until Enter, or Escape.
function startRename(note, cell) {
  const field = el("input", { value: note.custom ? note.title : "", placeholder: noteTitle(note), maxLength: 120 });
  let over = false;
  const finish = (keep) => act(null, async () => {
    if (over) return;
    over = true;
    if (keep && field.value.trim() !== (note.custom ? note.title : "")) {
      const renamed = await api("PATCH", "notes/" + note.id, { title: field.value.trim() });
      if (note.id === notebook.id) { notebook.title = renamed.title; renderNoteHead(); }
    }
    await renderNotes();
  });
  field.addEventListener("keydown", (e) => { if (e.key === "Enter") finish(true); else if (e.key === "Escape") { e.stopPropagation(); finish(false); } });
  field.addEventListener("blur", () => finish(true));
  cell.replaceChildren(field);
  field.focus();
}

async function copyNote(note) {
  if (note.id === notebook.id) await writeNote();
  await api("POST", `notes/${note.id}/copy`, { title: t("noteCopyOf", { title: noteTitle(note) }) });
  await renderNotes();
}

async function deleteNote(note) {
  if (note.id === notebook.id) await writeNote();
  await api("DELETE", "notes/" + note.id);
  if (note.id === notebook.id) detachNote();          // its text stays in the field
  await renderNotes();
  toastUndo(t("noteDeleted", { title: noteTitle(note) }), t("noteUndo"), async () => {
    await api("POST", `notes/${note.id}/restore`);
    if ($("notesDialog").open) await renderNotes();
  });
}

/** A toast with one button. */
function toastUndo(text, label, work) {
  const box = el("div", { class: "toast" }, text, " ", el("button", { type: "button", class: "quiet", onclick: () => { box.remove(); act(null, work); } }, label));
  $("toasts").append(box);
  setTimeout(() => box.remove(), 9000);
}

// ---- earlier versions ----------------------------------------------------------------------
async function renderVersions() {
  const box = $("versionsBox");
  box.hidden = !notebook.id;
  if (!notebook.id) return;
  const { versions } = await api("GET", `notes/${notebook.id}/versions`);
  notebook.versions = versions;
  $("versionsNone").hidden = !!versions.length;
  $("versionList").replaceChildren(...versions.map((v) => el("li", {},
    el("button", { type: "button", class: notebook.chosen === v.n ? "quiet current" : "quiet", "data-n": String(v.n), onclick: () => act(null, () => showVersion(v)) },
      `${whenText(v.at, Date.now(), lang)} · ${t("noteSize", { n: v.size })}`))));
  $("versionText").hidden = !versions.length;
  $("versionTake").hidden = !versions.length;
  if (!versions.length) notebook.chosen = null;
  else if (notebook.chosen === null || !versions.some((v) => v.n === notebook.chosen)) await showVersion(versions[0]);
}

async function showVersion(v) {
  const id = notebook.id, full = await api("GET", `notes/${id}/versions/${v.n}`);
  if (id !== notebook.id) return;
  notebook.chosen = v.n;
  notebook.shown = full;
  $("versionText").textContent = full.text;
  for (const b of $("versionList").querySelectorAll("button")) b.classList.toggle("current", b.dataset.n === String(v.n));
}

// The present text is kept as a version first, so that taking one back loses nothing.
async function takeVersion() {
  const version = notebook.shown;
  if (!notebook.id || !version) return;
  await writeNote(true);
  const saved = await api("PUT", "notes/" + notebook.id, { text: version.text, format: version.format, snapshot: false, rev: notebook.rev });
  Object.assign(notebook, { rev: saved.rev, title: saved.title, saved: version.text + "\0" + version.format, chosen: null });
  putText(version.text, version.format);
  renderNoteHead();
  closeNotes();
  toast(t("versionTaken"));
}

function wireNotes() {
  on("noteNew", "click", newNote);
  on("noteList", "click", openNotes);
  on("noteName", "change", nameNote);
  $("noteName").addEventListener("keydown", (e) => { if (e.key === "Enter") e.target.blur(); });
  on("notesClose", "click", closeNotes);
  $("notesDialog").addEventListener("close", () => document.body.append($("toasts")));
  $("notesSearch").addEventListener("input", showNotes);
  on("versionTake", "click", takeVersion);
  renderNoteHead();
}
