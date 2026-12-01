"use strict";

// What stands on a sheet in a frame of its own: it is stretched, moved to a side, opened and removed there.
// All of that stands in the text, so it is an edit of the text like any other, and Ctrl+Z takes it back.

// grips: the edges they move. keep: the shape stays. wide: only the width is chosen.
const STRETCH = {
  picture: { keep: true, grips: ["sw", "se"] },
  qr: { keep: true, grips: ["sw", "se"] },
  photo: { keep: true, grips: ["sw", "se"] },
  formula: { keep: true, grips: ["sw", "se"] },
  graph: { grips: ["w", "e", "s", "sw", "se"] },
  table: { wide: true, grips: ["e"] },
};
const MOVED = ["picture", "qr", "graph", "table"];      // these have an alignment
const LEAST_COLUMN = 8;                         // mm
const tenth = (value) => Math.round(value * 10) / 10;
const TABLE_GRIPS = { left: ["e"], center: ["w", "e"], right: ["w"] };          // at its free edges
const gripsOf = (e) => [...(e.kind === "table" ? TABLE_GRIPS[e.align] : STRETCH[e.kind].grips), ...(e.columns || []).slice(1).map((_, n) => `c${n + 1}`)];
const within = (value, least, most) => Math.min(Math.floor(most + 1e-6), Math.max(Math.ceil(least - 1e-6), Math.round(value)));

// The size of an element whose grip was moved by so many millimetres.
function stretchedSize(e, grip, dx, dy) {
  const kind = STRETCH[e.kind], shape = e.height / e.width;
  if (grip[0] === "c") {                // the border of two columns: what one gets the other loses
    const n = Number(grip.slice(1)), [a, b] = [e.columns[n - 1], e.columns[n]], least = Math.min(LEAST_COLUMN, a, b);
    const by = Math.min(b - least, Math.max(least - a, dx)), columns = [...e.columns];
    [columns[n - 1], columns[n]] = [tenth(a + by), tenth(a + b - tenth(a + by))];
    return { width: e.width, height: e.height, columns };
  }
  const side = grip.includes("e") ? 1 : grip.includes("w") ? -1 : 0, down = grip.includes("s") ? 1 : 0;
  const twice = e.align === "center" ? 2 : 1;          // it grows to both sides
  let width = e.width + side * twice * dx, height = e.height + down * (e.kind === "photo" ? twice : 1) * dy;
  if (kind.keep) {
    if (!side || down && Math.abs(height / shape - e.width) > Math.abs(width - e.width)) width = height / shape;
    width = e.kind === "formula" ? tenth(Math.min(e.most, Math.max(e.least, width))) : within(width, e.least, Math.min(e.most, e.tallest / shape));
    return { width, height: tenth(width * shape) };
  }
  width = side ? within(width, e.least, e.most) : e.width;
  return { width, height: kind.wide || !down ? e.height : within(height, e.least, e.tallest) };
}

// Where its frame is then: the top stays, and the edge it stands at.
function stretchedPlace(e, size) {
  const rest = size.width - e.width;
  return {
    x: e.x - { left: 0, center: rest / 2, right: rest }[e.align],
    y: e.kind === "photo" && e.align === "center" ? e.y - (size.height - e.height) / 2 : e.y,
  };
}

// The side an element is nearer to when it was moved by so many millimetres.
function movedSide(e, dx) {
  const left = e.x - { left: 0, center: (e.most - e.width) / 2, right: e.most - e.width }[e.align], free = e.most - e.width;
  const at = free > 1 ? (e.x + dx - left) / free : 0.5;
  return at < 0.25 ? "left" : at > 0.75 ? "right" : "center";
}

const fenceEnd = (lines, a) => {
  const mark = /^ {0,3}(```+|~~~+)/.exec(lines[a])[1];
  const end = lines.findIndex((line, n) => n > a && line.trim().startsWith(mark));
  return end < 0 ? lines.length : end;
};

// A setting of a ```qr or ```graph. A QR code has settings only at its ends, what is between them is its content.
function setInFence(lines, a, key, value, atTheEnds) {
  const end = fenceEnd(lines, a), setting = new RegExp(`^\\s*${key}\\s*=`, "i"), any = /^\s*((width|level)\s*=|align\s*=\s*(left|center|right)\s*$)/i;
  const places = [];
  if (atTheEnds) {
    for (let n = a + 1; n < end && (!lines[n].trim() || any.test(lines[n])); n++) places.push(n);
    for (let n = end - 1; n > a && (!lines[n].trim() || any.test(lines[n])); n--) places.push(n);
  } else {
    for (let n = a + 1; n < end; n++) places.push(n);
  }
  const found = places.filter((n) => setting.test(lines[n]));
  if (value === null) return [...new Set(found)].sort((p, q) => q - p).forEach((n) => lines.splice(n, 1));
  for (const n of found) lines[n] = `${key} = ${value}`;
  if (!found.length) lines.splice(a + 1, 0, `${key} = ${value}`);
}

// The text with the element in its new size; null if it is not there any more.
function stretchText(text, e, size) {
  const lines = text.split("\n"), a = e.lines ? e.lines[0] : -1;
  if (!(a >= 0 && a < lines.length)) return null;
  if (e.kind === "picture") {
    const picture = pictureLine(lines[a]);
    if (!picture) return null;
    lines[a] = writePicture({ ...picture, options: { ...picture.options, width: String(size.width) } });
  } else if (e.kind === "table") {
    const widths = (size.columns || e.columns.map((w) => tenth((w * size.width) / e.width))).join(" ");
    const options = /^\s*<!--\s*table:\s*(.*?)\s*-->\s*$/.exec(lines[a]);
    if (!lines[options ? a + 1 : a]?.includes("|")) return null;
    writeTableOptions(lines, a, options, widths.split(" "), e.align);
  } else if (e.kind === "formula") {
    const last = Math.min(e.lines[1], lines.length) - 1, end = lines[last].lastIndexOf("$$");
    if (!/^\s*\$\$/.test(lines[a]) || end < 0) return null;
    const percent = Math.round((100 * e.scale * size.width) / e.width);
    lines[last] = lines[last].slice(0, end + 2) + (percent === 100 ? "" : `{size=${percent}}`);
  } else {
    if (!/^ {0,3}(```|~~~)/.test(lines[a])) return null;
    if (e.kind === "graph") setInFence(lines, a, "height", Math.round(size.height), false);     // or it follows the width
    setInFence(lines, a, "width", size.width, e.kind === "qr");
  }
  return lines.join("\n");
}

// The line of settings above a table: widths, side, noheader; none if it says nothing.
function writeTableOptions(lines, a, options, widths, align) {
  const words = options ? options[1].split(/\s+/).filter(Boolean) : [];
  const kept = words.filter((w) => !/^(\*|\d{1,3}(\.\d+)?|center|right|left)$/.test(w));
  const all_ = [...widths, ...(align !== "left" ? [align] : []), ...kept];
  lines.splice(a, options ? 1 : 0, ...(all_.length ? [`<!-- table: ${all_.join(" ")} -->`] : []));
}

// The text with the element at the left, in the middle or at the right.
function alignText(text, e, align) {
  const lines = text.split("\n"), a = e.lines ? e.lines[0] : -1;
  if (!(a >= 0 && a < lines.length)) return null;
  if (e.kind === "picture") {
    const picture = pictureLine(lines[a]);
    if (!picture) return null;
    lines[a] = writePicture({ ...picture, options: { ...picture.options, align } });
  } else if (e.kind === "table") {
    const options = /^\s*<!--\s*table:\s*(.*?)\s*-->\s*$/.exec(lines[a]);
    if (!lines[options ? a + 1 : a]?.includes("|")) return null;
    const widths = options ? options[1].split(/\s+/).filter((w) => /^(\*|\d{1,3}(\.\d+)?)$/.test(w)) : [];
    writeTableOptions(lines, a, options, widths, align);
  } else {
    if (!/^ {0,3}(```|~~~)/.test(lines[a])) return null;
    setInFence(lines, a, "align", align === "center" ? null : align, e.kind === "qr");
  }
  return lines.join("\n");
}

// The text without the element, and where the cursor is then.
function removeText(text, e) {
  const lines = text.split("\n"), [a, b] = e.lines;
  if (a >= lines.length) return null;
  let last = Math.min(b, lines.length);
  if (last < lines.length && !lines[last].trim() && (a === 0 || !lines[a - 1].trim())) last += 1;       // one blank line is enough
  const start = lines.slice(0, a).join("\n").length + (a ? 1 : 0);
  lines.splice(a, last - a);
  const after = lines.join("\n");
  return { text: after, start: Math.min(start, after.length), end: Math.min(start, after.length) };
}

// The lines of the element, to be seen and changed in the text.
function selectText(text, e) {
  const lines = text.split("\n"), [a, b] = e.lines;
  const start = lines.slice(0, a).join("\n").length + (a ? 1 : 0);
  return { text, start, end: start + lines.slice(a, b).join("\n").length };
}

// Where the word at a place of the sheet is in the text: the same one of the same words.
const LETTERS = "[\\p{L}\\p{N}]";
const bareWord = (text) => text.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");

function wordInText(text, note, sheet, x, y) {
  const words = note.words.map((w, n) => ({ n, sheet: w[0], block: w[1], x: w[2], y: w[3], width: w[4], text: w[5] }));
  const far = (w) => Math.hypot(Math.max(0, w.x - x, x - w.x - w.width), Math.max(0, y - w.y - 1, w.y - 4.5 - y));
  const here = words.filter((w) => w.sheet === sheet && bareWord(w.text)).map((w) => [far(w), w]).sort((a, b) => a[0] - b[0])[0];
  if (!here || here[0] > 4) return null;
  const word = here[1], bare = bareWord(word.text), place = note.places[word.block];
  const lines = text.split("\n"), at = (line) => lines.slice(0, line).join("\n").length + (line ? 1 : 0);
  const from = place ? at(place[0]) : 0, to = place ? Math.min(text.length, at(place[1])) : text.length;
  const same = words.filter((w) => w.n < word.n && (!place || w.block === word.block) && bareWord(w.text) === bare).length;
  const part = text.slice(from, to), escaped = bare.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  for (const find of [`(?<!${LETTERS})${escaped}(?!${LETTERS})`, `(?<!${LETTERS})${escaped}`, `${escaped}(?!${LETTERS})`, escaped]) {
    const found = [...part.matchAll(new RegExp(find, "gu"))];
    if (found.length) {
      const hit = found[Math.min(same, found.length - 1)];
      return { start: from + hit.index, end: from + hit.index + bare.length };
    }
  }
  return place ? { start: from, end: from } : null;            // a word written otherwise than typed
}

// ---- in the page -----------------------------------------------------------------------
const stretch = { shown: "", picked: -1, drag: null, keys: null };

function stretchable() {
  const note = state.note, job = state.status.job;
  if (!note || !note.elements || state.rest || part.choosing || partBox() || job.running && state.look === "job") return [];
  return note.elements.map((e, n) => ({ ...e, n })).filter((e) => e.sheet === state.page && (e.lines || e.kind === "photo" && state.file));
}

const stretchLabel = (e, size) => t(STRETCH[e.kind].wide ? "stretchWide" : "stretchSize", {
  name: t("stretch." + e.kind), w: Math.round(size.width), h: Math.round(size.height) });

function frameStyle(e, size) {
  const { width, height } = state.note, at = stretchedPlace(e, size), part_ = (v, all_) => `${(100 * v) / all_}%`;
  return `left:${part_(at.x, width)};top:${part_(at.y, height)};width:${part_(size.width, width)};height:${part_(size.height, height)}`;
}

function renderStretch() {
  if (stretch.drag) return;
  const found = stretchable(), shown = JSON.stringify([lang, found]);
  if (shown === stretch.shown) return;
  stretch.shown = shown;
  const focused = document.activeElement && document.activeElement.closest(".frame");
  const was = focused ? Number(focused.dataset.n) : -1;
  $("stretch").replaceChildren(...found.map((e) => el("div", {
    class: "frame" + (e.n === stretch.picked ? " on" : ""), style: frameStyle(e, e), tabindex: "0", role: "group", "data-n": String(e.n),
    "aria-label": stretchLabel(e, e), title: t("stretchHint") },
    ...gripsOf(e).map((grip) => el("i", { class: `grip ${grip[0] === "c" ? "c" : grip}`, "data-grip": grip, style: columnStyle(e, grip, e.columns) })),
    el("span", { class: "tag" }, stretchLabel(e, e)))));
  if (was >= 0) frameOf(was)?.focus({ preventScroll: true });
}

function columnStyle(e, grip, columns) {
  if (grip[0] !== "c") return "";
  const before = columns.slice(0, Number(grip.slice(1))).reduce((sum, w) => sum + w, 0);
  return `left:${(100 * before) / e.width}%`;
}

const frameOf = (n) => $("stretch").querySelector(`[data-n="${n}"]`);

function showSide(e, side, dx) {
  const frame = frameOf(e.n);
  if (!frame) return;
  frame.style.cssText = frameStyle({ ...e, x: e.x + dx }, e);
  frame.querySelector(".tag").textContent = t({ left: "alignLeft", center: "alignCenter", right: "alignRight" }[side]);
}

function pickElement(n) {
  if (stretch.picked === n) return;
  stretch.picked = n;                  // the frames stay the same: a double click needs its target twice
  for (const frame of $("stretch").children) frame.classList.toggle("on", Number(frame.dataset.n) === n);
}

function showSize(e, size) {
  const frame = frameOf(e.n);
  if (!frame) return;
  frame.style.cssText = frameStyle(e, size);
  if (size.columns) for (const grip of frame.querySelectorAll(".grip.c")) grip.style.cssText = columnStyle(e, grip.dataset.grip, size.columns);
  frame.querySelector(".tag").textContent = stretchLabel(e, size);
  frame.setAttribute("aria-label", stretchLabel(e, size));
}

// A photo that is the whole note has a size in percent; everything else stands in the text.
function applyStretch(e, size) {
  const same = !size.columns || size.columns.every((w, n) => w === e.columns[n]);
  if (size.width === e.width && size.height === e.height && same) return renderStretchAnew();
  if (e.kind === "photo") {
    const field = document.querySelector('[data-photo="size"]');
    field.value = within((Number(field.value) * size.width) / e.width, 10, 100);
    field.dispatchEvent(new Event("change"));
    return;
  }
  editElement((text) => stretchText(text, e, size));
}

// A change of the text by what was done on the sheet; nothing if somebody typed meanwhile.
function editElement(work) {
  const field = $("text"), done = state.noteText === field.value ? work(field.value) : null;
  const edit = typeof done === "string" ? { text: done, start: field.selectionStart, end: field.selectionStart } : done;
  if (!edit || edit.text === field.value) return renderStretchAnew();
  const caret = Math.min(edit.start, edit.text.length), focused = document.activeElement;
  field.focus({ preventScroll: true });
  applyEdit({ text: edit.text, start: caret, end: caret });
  if (focused && focused.closest(".frame")) focused.focus({ preventScroll: true });
  layoutSoon(0);
}

// A double click: a picture and a table in their own windows, the others in the text.
function openElement(e) {
  const field = $("text");
  if (e.kind === "photo" || state.noteText !== field.value) return;
  const picture = e.kind === "picture" && picturesOf(field.value).find((p) => p.at === e.lines[0]);
  const table = e.kind === "table" && tablesOf(field.value).find((found) => found.start === e.lines[0]);
  if (picture) return openPicture(picture);
  if (table) return openTable(table.model, { start: table.start, end: table.end });
  applyEdit(selectText(field.value, e));
}

function renderStretchAnew() {
  stretch.shown = "";
  renderStretch();
}

function wireStretch() {
  const box = $("stretch");
  const element = (node) => stretchable().find((e) => e.n === Number(node.dataset.n));
  const end = (apply) => {
    const drag = stretch.drag;
    if (!drag) return;
    stretch.drag = null;
    if (!apply) renderStretchAnew();
    else if (drag.grip) applyStretch(drag.e, drag.size);
    else if (drag.side !== drag.e.align) editElement((text) => alignText(text, drag.e, drag.side));
    else renderStretchAnew();
  };
  box.addEventListener("pointerdown", (event) => {
    const frame = event.target.closest(".frame"), grip = event.target.dataset.grip, e = frame && element(frame);
    if (!e) return;
    pickElement(e.n);
    if (!grip && (!MOVED.includes(e.kind) || event.pointerType === "touch" || event.button)) return;      // a finger scrolls the page
    event.preventDefault();
    if (grip) box.setPointerCapture(event.pointerId);        // not for the frame: a double click has to reach it
    frameOf(e.n).focus({ preventScroll: true });
    stretch.drag = { e, grip, x: event.clientX, y: event.clientY, size: { width: e.width, height: e.height }, side: e.align };
  });
  window.addEventListener("pointermove", (event) => {        // a quick hand leaves the frame before it is noticed
    const drag = stretch.drag;
    if (!drag) return;
    const k = state.note.width / $("canvas").getBoundingClientRect().width;
    const dx = event.clientX - drag.x, dy = event.clientY - drag.y, moved = Math.hypot(dx, dy) > 3;       // a click is no change
    if (!drag.grip) {
      if (!moved) return;
      drag.side = movedSide(drag.e, dx * k);
      return showSide(drag.e, drag.side, dx * k);
    }
    drag.size = moved ? stretchedSize(drag.e, drag.grip, dx * k, dy * k) : { width: drag.e.width, height: drag.e.height };
    showSize(drag.e, drag.size);
  });
  box.addEventListener("dblclick", (event) => {
    const frame = event.target.closest(".frame"), e = frame && element(frame);
    if (e) openElement(e);
  });
  window.addEventListener("pointerup", () => end(true));
  window.addEventListener("pointercancel", () => end(false));
  box.addEventListener("keydown", (event) => {
    const frame = event.target.closest(".frame"), e = frame && element(frame);
    const undo = (event.ctrlKey || event.metaKey) && event.code === "KeyZ";      // the text has the undo
    if (undo && event.target.closest("#stretch") && (!e || e.kind !== "photo")) {
      event.preventDefault();
      $("text").focus({ preventScroll: true });
      document.execCommand(event.shiftKey ? "redo" : "undo");
      return (e ? frameOf(e.n) || box : box).focus({ preventScroll: true });
    }
    if (!e) return;
    if (event.key === "Escape") {
      if (stretch.drag) end(false);
      else { clearTimeout(stretch.keys && stretch.keys.timer); stretch.keys = null; pickElement(-1); renderStretchAnew(); }
      return;
    }
    if ((event.key === "Delete" || event.key === "Backspace") && e.lines) {
      event.preventDefault();
      if (event.repeat) return;
      pickElement(-1);
      editElement((text) => removeText(text, e));
      return box.focus({ preventScroll: true });        // not the next element, and not the text: the key may still be down
    }
    if (event.key === "Enter") {
      event.preventDefault();
      return openElement(e);
    }
    const step = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, 1], ArrowUp: [0, -1] }[event.key];
    if (!step || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    const by = event.shiftKey ? 5 : 1, kind = STRETCH[e.kind];
    if (kind.wide && step[1]) return;
    const now = stretch.keys && stretch.keys.n === e.n ? stretch.keys.size : { width: e.width, height: e.height };
    const from = { ...e, width: now.width, height: now.height }, wide = kind.keep ? step[0] || step[1] : step[0];
    const size = stretchedSize({ ...from, align: "left" }, wide ? "e" : "s", by * wide, by * step[1]);
    clearTimeout(stretch.keys && stretch.keys.timer);
    stretch.keys = { n: e.n, size, timer: setTimeout(() => { const { size: last } = stretch.keys; stretch.keys = null; applyStretch(e, last); }, 450) };
    showSize(e, size);
  });
  document.addEventListener("pointerdown", (event) => {
    if (stretch.picked >= 0 && !event.composedPath().includes(box)) pickElement(-1);
  });
}
