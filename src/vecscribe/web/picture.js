"use strict";

// Pictures that stand in the text: ![caption](file.jpg){width=60 mode=waves align=right}
// The same form is read in document/picture.py.

const PICTURE_LINE = /^\s*!\[([^\]]*)\]\(([^()\s]+)\)(?:\{([^{}]*)\})?\s*$/;
const PICTURE_FILE = /\.(jpe?g|png|webp|bmp|gif|tiff?|dxf|svg)$/i;
const PICTURE_ORDER = ["width", "dark", "detail", "mode", "rotate", "thick", "align"];

function pictureLine(line) {
  const m = PICTURE_LINE.exec(line);
  if (!m || m[2].includes("://") || !PICTURE_FILE.test(m[2])) return null;
  const options = {};
  for (const part of (m[3] || "").split(/\s+/).filter(Boolean)) {
    const at = part.indexOf("=");
    if (at > 0) options[part.slice(0, at)] = part.slice(at + 1);
  }
  return { caption: m[1], name: m[2], options };
}

function writePicture({ caption, name, options }) {
  const list = PICTURE_ORDER.filter((k) => options[k] && !(k === "align" && options[k] === "center")).map((k) => `${k}=${options[k]}`);
  return `![${caption.replace(/[\[\]\n]/g, "")}](${name})` + (list.length ? `{${list.join(" ")}}` : "");
}

const picturesOf = (text) => text.split("\n").flatMap((line, at) => {
  const picture = pictureLine(line);
  return picture ? [{ ...picture, at }] : [];
});

// Why a QR code or a graph of the text is not drawn.
function problemText({ code, values, message }) {
  const why = "why." + (values || {}).reason;
  return STRINGS["e." + code] ? t("e." + code, STRINGS[why] ? { ...values, why: t(why, values) } : values) : message;
}

// Where a block of its own begins when it is put at the cursor: the lines before and after.
function putLine(text, cursor, line) {
  const row = text.slice(0, cursor).split("\n").length, lines = text.split("\n");
  const at = text.trim() ? row : 0;
  lines.splice(at, 0, ...(at && lines[at - 1].trim() ? [""] : []), line, ...(lines[at] && lines[at].trim() ? [""] : []));
  return lines.join("\n");
}

// ---- in the page -----------------------------------------------------------------------
const pictured = { at: -1, picture: null };

async function addPictures(files) {
  const field = $("text");
  if ($("format").value !== "markdown") $("format").value = "markdown";      // plain text has no pictures
  const names = [];
  for (const file of files) {
    const form = new FormData();
    form.append("file", file, file.name && PICTURE_FILE.test(file.name) ? file.name : "picture.png");
    const { name } = await api("POST", "pictures", form);
    names.push(name);
    field.value = putLine(field.value, field.selectionEnd, writePicture({ caption: "", name, options: {} }));
  }
  field.dispatchEvent(new Event("input"));
  const added = picturesOf(field.value).filter((p) => names.includes(p.name)).pop();
  if (names.length === 1 && added) openPicture(added);       // its size, how it is drawn, the text on it
  else if (names.length) toast(t("pictureAdded"));
}

// What is written on the picture takes its place in the text.
async function readPicture() {
  const button = $("pictureRead");
  button.textContent = t("readingText");
  try {
    const { text } = await api("POST", "pictures/text", { name: pictured.picture.name, rotate: Number($("pictureRotate").value) });
    const lines = $("text").value.split("\n"), before = lines[pictured.at - 1], after = lines[pictured.at + 1];
    changeLine([...(before && before.trim() ? [""] : []), text.trim(), ...(after && after.trim() ? [""] : [])].join("\n"));
    toast(t("readTextDone"));
  } finally {
    button.textContent = t("pictureRead");
  }
}

function renderPictures() {
  renderTools();        // both go with the format of the text
  const box = $("pictures"), found = state.file || $("format").value !== "markdown" ? [] : picturesOf($("text").value);
  box.hidden = !found.length;
  box.replaceChildren(...found.map((p, n) => el("button", { type: "button", title: t("pictureEdit"), onclick: () => openPicture(p) },
    t("pictureName", { n: n + 1, name: p.caption || p.name }).slice(0, 40))));
}

function openPicture(p) {
  Object.assign(pictured, { at: p.at, picture: p });
  const drawing = /\.(dxf|svg)$/i.test(p.name);
  $("pictureMode").innerHTML = document.querySelector('[data-photo="mode"]').innerHTML;
  $("pictureDetail").innerHTML = document.querySelector('[data-photo="detail"]').innerHTML;
  for (const row of all(".photoOnly")) row.hidden = drawing;
  $("pictureCaption").value = p.caption;
  $("pictureWidth").value = p.options.width || "";
  $("pictureAlign").value = p.options.align || "center";
  $("pictureRotate").value = p.options.rotate || "0";
  $("pictureMode").value = p.options.mode || "lines";
  $("pictureDetail").value = p.options.detail || "normal";
  $("pictureDark").value = p.options.dark || "0";
  $("pictureFile").textContent = p.name;
  $("pictureDialog").append($("toasts"));
  $("pictureDialog").showModal();
}

function closePicture() {
  document.body.append($("toasts"));
  $("pictureDialog").close();
}

function changeLine(written) {
  const lines = $("text").value.split("\n");
  if (written === null) lines.splice(pictured.at, 1);
  else lines[pictured.at] = written;
  $("text").value = lines.join("\n");
  closePicture();
  $("text").dispatchEvent(new Event("input"));
}

function savePicture() {
  const width = parseFloat($("pictureWidth").value.replace(",", "."));
  const photo = /\.(dxf|svg)$/i.test(pictured.picture.name) ? {} : {
    mode: $("pictureMode").value === "lines" ? "" : $("pictureMode").value,
    detail: $("pictureDetail").value === "normal" ? "" : $("pictureDetail").value,
    dark: Number($("pictureDark").value) ? $("pictureDark").value : "",
  };
  changeLine(writePicture({ caption: $("pictureCaption").value, name: pictured.picture.name, options: {
    ...pictured.picture.options, ...photo, width: width > 0 ? String(width) : "", align: $("pictureAlign").value,
    rotate: $("pictureRotate").value === "0" ? "" : $("pictureRotate").value } }));
}

function wirePictures() {
  on("picture", "change", async (e) => { const files = [...e.target.files]; e.target.value = ""; await addPictures(files); });
  on("pictureSave", "click", savePicture);
  on("pictureRead", "click", readPicture);
  on("pictureRemove", "click", () => changeLine(null));
  on("pictureCancel", "click", closePicture);
  $("pictureDialog").addEventListener("cancel", () => document.body.append($("toasts")));
  $("text").addEventListener("input", renderPictures);
  $("format").addEventListener("change", renderPictures);
  const pasted = (list) => [...(list || [])].filter((f) => f.type.startsWith("image/") || PICTURE_FILE.test(f.name));
  for (const [event, files] of [["paste", (e) => e.clipboardData.files], ["drop", (e) => e.dataTransfer.files]]) {
    $("text").addEventListener(event, (e) => {
      const found = pasted(files(e));
      if (!found.length || e.clipboardData && e.clipboardData.getData("text/plain")) return;
      e.preventDefault();
      act(null, () => addPictures(found));
    });
  }
}
