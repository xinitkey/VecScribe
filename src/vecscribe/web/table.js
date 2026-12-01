"use strict";
// Tables: how they stand in the text (as in document/tables.py) and their editor.
//
// A table is { rows, aligns, widths, header }: all rows equally long, a cell is
// { text, across, down }, null where another cell reaches over; widths in mm,
// null for automatic.

const CELL_LEFT = "<<", CELL_UP = "^^";
const TABLE_RULE = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;
const TABLE_OPTIONS = /^\s*<!--\s*table:\s*(.*?)\s*-->\s*$/;
const MOST_CELLS = 2000;

// ---- the text of a table --------------------------------------------------------
const blankCell = (text = "") => ({ text, across: 1, down: 1 });
const columns = (m) => m.rows[0].length;
const copyOf = (m) => ({ rows: m.rows.map((row) => row.map((cell) => cell && { ...cell })), aligns: [...m.aligns], widths: [...m.widths], header: m.header });

function newTable(height, width) {
  return { rows: Array.from({ length: height }, () => Array.from({ length: width }, () => blankCell())),
    aligns: Array(width).fill("left"), widths: Array(width).fill(null), header: true };
}

function splitRow(line) {
  const parts = line.trim().split(/(?<!\\)\|/);
  if (parts.length && !parts[0].trim()) parts.shift();
  if (parts.length && !parts[parts.length - 1].trim()) parts.pop();
  return parts.map((p) => p.replaceAll("\\|", "|").trim());
}

// The table that begins in line i, and the line after it.
function tableAt(lines, i) {
  const options = TABLE_OPTIONS.exec(lines[i]);
  const start = options ? i + 1 : i;
  if (start + 1 >= lines.length || !lines[start].includes("|") || !lines[start + 1].includes("|") || !TABLE_RULE.test(lines[start + 1])) return null;
  const texts = [splitRow(lines[start])];
  let end = start + 2;
  while (end < lines.length && lines[end].includes("|")) texts.push(splitRow(lines[end++]));
  const width = Math.max(...texts.map((row) => row.length));
  for (const row of texts) while (row.length < width) row.push("");
  const words = options ? options[1].split(/\s+/) : [];
  const widths = words.filter((w) => w === "*" || /^\d{1,3}(\.\d+)?$/.test(w)).map((w) => (w === "*" ? null : Number(w)));
  const rules = splitRow(lines[start + 1]);
  const align = (rule = "") => (rule.endsWith(":") ? (rule.startsWith(":") ? "center" : "right") : "left");
  return { start: i, end, model: {
    rows: cellsOf(texts), header: !words.includes("noheader"), align: words.find((w) => w === "center" || w === "right") || "left",
    aligns: Array.from({ length: width }, (_, c) => align(rules[c])), widths: Array.from({ length: width }, (_, c) => widths[c] || null) } };
}

function cellsOf(texts) {
  const owner = texts.map((row) => row.map(() => null)), members = new Map();
  texts.forEach((row, r) => row.forEach((text, c) => {
    owner[r][c] = text === CELL_LEFT && c ? owner[r][c - 1] : text === CELL_UP && r ? owner[r - 1][c] : `${r},${c}`;
    members.set(owner[r][c], [...(members.get(owner[r][c]) || []), [r, c]]);
  }));
  const rows = texts.map((row) => row.map(() => null));
  for (const [key, places] of members) {
    const [r, c] = key.split(",").map(Number);
    const down = Math.max(...places.map((p) => p[0])) - r + 1, across = Math.max(...places.map((p) => p[1])) - c + 1;
    const whole = down * across === places.length;
    for (const [a, b] of places) rows[a][b] = whole ? null : blankCell();
    rows[r][c] = { text: texts[r][c] === CELL_LEFT || texts[r][c] === CELL_UP ? "" : texts[r][c].replace(/\s*<br\s*\/?>\s*/gi, "\n"), across: whole ? across : 1, down: whole ? down : 1 };
  }
  return rows;
}

function writeTable(m) {
  const texts = m.rows.map((row) => row.map(() => ""));
  m.rows.forEach((row, r) => row.forEach((cell, c) => {
    if (!cell) return;
    for (let i = 0; i < cell.down; i++) for (let j = 0; j < cell.across; j++) texts[r + i][c + j] = j ? CELL_LEFT : CELL_UP;
    texts[r][c] = cell.text.trim().replaceAll("|", "\\|").replace(/\s*\n\s*/g, "<br>") || " ";
  }));
  const options = m.widths.some(Boolean) ? m.widths.map((w) => (w ? String(w) : "*")) : [];
  if (m.align && m.align !== "left") options.push(m.align);
  if (!m.header) options.push("noheader");
  const rule = { left: "---", center: ":-:", right: "--:" };
  const line = (cells) => "| " + cells.join(" | ") + " |";
  return [...(options.length ? [`<!-- table: ${options.join(" ")} -->`] : []), line(texts[0]), line(m.aligns.map((a) => rule[a])), ...texts.slice(1).map(line)];
}

// Every table of a text, by line.
function tablesOf(text) {
  const lines = text.split("\n"), found = [];
  let fence = "";
  for (let i = 0; i < lines.length; i++) {
    const mark = /^ {0,3}(```|~~~)/.exec(lines[i]);
    if (mark && (!fence || fence === mark[1])) fence = fence ? "" : mark[1];
    const table = !fence && !mark && tableAt(lines, i);
    if (table) { found.push(table); i = table.end - 1; }
  }
  return found;
}

// ---- from other programs ---------------------------------------------------------
const numeric = (text) => /^[-+−]?[\d\s  ]*\d([.,]\d+)?\s*[%₽$€]?$/.test(text.trim());

function fromTexts(texts) {
  const width = Math.max(...texts.map((row) => row.length));
  const m = newTable(texts.length, width);
  texts.forEach((row, r) => row.forEach((text, c) => { m.rows[r][c].text = text.trim(); }));
  const first = texts[0].filter((text) => text.trim());
  m.header = texts.length > 2 && first.length > 1 && first.length >= 0.6 * width && !first.some(numeric);
  m.aligns = m.aligns.map((_, c) => {
    const filled = texts.slice(m.header ? 1 : 0).map((row) => row[c] || "").filter((text) => text.trim());
    return filled.length && filled.filter(numeric).length > 0.6 * filled.length ? "right" : "left";
  });
  return m;
}

// Cells as a spreadsheet copies them: tabs between, quotes around those with line ends.
function parseTabs(text) {
  const rows = [[]];
  let i = 0;
  const source = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  while (i <= source.length) {
    let cell = "";
    const quoted = source[i] === "\"" && /^"((?:[^"]|"")*)"(?=[\t\n]|$)/.exec(source.slice(i));
    if (quoted) {
      cell = quoted[1].replaceAll("\"\"", "\"");
      i += quoted[0].length;
    } else {
      const end = source.slice(i).search(/[\t\n]/);
      cell = end < 0 ? source.slice(i) : source.slice(i, i + end);
      i = end < 0 ? source.length : i + end;
    }
    rows[rows.length - 1].push(cell);
    if (i >= source.length) break;
    if (source[i] === "\n") rows.push([]);
    i += 1;
  }
  return rows;
}

// Text with tables in it, ready for the text field; null if there is none.
function pastedText(text) {
  if (!text.includes("\t")) return null;
  const whole = parseTabs(text);
  if (whole.length * whole[0].length > 1 && whole[0].length > 1 && whole.every((row) => row.length === whole[0].length) && !listLike(whole)) {
    return { text: writeTable(fromTexts(whole)).join("\n"), tables: 1 };
  }
  const out = [], lines = text.replace(/\r\n?/g, "\n").split("\n");
  let tables = 0;
  for (let i = 0; i < lines.length;) {
    const cells = lines[i].split("\t");
    let j = i;
    while (j < lines.length && cells.length > 1 && lines[j].split("\t").length === cells.length) j += 1;
    const rows = lines.slice(i, j).map((line) => line.split("\t"));
    if (rows.length > 1 && !listLike(rows)) {
      out.push("", ...writeTable(fromTexts(rows)), "");
      tables += 1;
      i = j;
    } else {
      out.push(lines[i].replace(/^(\s*)(\d{1,3}[.)]|[•·o▪–—*-])\t/, (_, space, mark) => `${space}${/\d/.test(mark) ? mark : "-"} `).replaceAll("\t", " "));
      i += 1;
    }
  }
  return tables ? { text: out.join("\n").replace(/\n{3,}/g, "\n\n").trim(), tables } : null;
}

// Numbered lines of a word processor have tabs, too.
const listLike = (rows) => rows[0].length === 2 && rows.every((row) => /^\s*(\d{1,3}[.)]|[•·o▪–—*-])?\s*$/.test(row[0]) || /^\s*$/.test(row[0]));

// ---- changing a table ---------------------------------------------------------------
function ownersOf(m) {
  const out = m.rows.map((row) => row.map(() => null));
  m.rows.forEach((row, r) => row.forEach((cell, c) => {
    if (cell) for (let i = 0; i < cell.down; i++) for (let j = 0; j < cell.across; j++) out[r + i][c + j] = [r, c];
  }));
  return out;
}

const samePlace = (a, b) => a[0] === b[0] && a[1] === b[1];

function insertColumn(source, at) {
  const m = copyOf(source), owner = ownersOf(m), grown = new Set();
  m.rows.forEach((row, r) => {
    const inside = at > 0 && at < columns(source) && samePlace(owner[r][at - 1], owner[r][at]);
    if (inside) grown.add(owner[r][at].join());
    row.splice(at, 0, inside ? null : blankCell());
  });
  for (const key of grown) {
    const [r, c] = key.split(",").map(Number);
    m.rows[r][c].across += 1;
  }
  m.aligns.splice(at, 0, "left");
  m.widths.splice(at, 0, null);
  return m;
}

function deleteColumn(source, c) {
  if (columns(source) < 2) return source;
  const m = copyOf(source), owner = ownersOf(m);
  m.rows.forEach((row, r) => {
    const cell = row[c], [or, oc] = owner[r][c];
    if (cell && cell.across > 1) row[c + 1] = { ...cell, across: cell.across - 1 };
    else if (!cell && or === r && oc < c) m.rows[or][oc].across -= 1;
  });
  for (const row of m.rows) row.splice(c, 1);
  m.aligns.splice(c, 1);
  m.widths.splice(c, 1);
  return m;
}

function moveColumn(source, c, to) {
  if (to < 0 || to >= columns(source)) return source;
  const owner = ownersOf(source), both = source.rows.map((_, r) => samePlace(owner[r][c], owner[r][to]));      // one cell over both
  const alone = (k) => source.rows.every((row, r) => both[r] || (owner[r][k][1] === k && source.rows[owner[r][k][0]][k].across === 1));
  if (!alone(c) || !alone(to)) throw new Error(t("tableSplitFirst"));
  const m = copyOf(source);
  for (const list of [...m.rows.filter((_, r) => !both[r]), m.aligns, m.widths]) [list[c], list[to]] = [list[to], list[c]];
  return m;
}

// Rows are columns of the table on its side.
function turned(m) {
  const rows = Array.from({ length: columns(m) }, (_, c) => m.rows.map((row) => row[c] && { text: row[c].text, across: row[c].down, down: row[c].across }));
  return { rows, aligns: m.rows.map(() => "left"), widths: m.rows.map(() => null), header: m.header };
}

const onRows = (work) => (m, ...args) => ({ ...turned(work(turned(m), ...args)), aligns: [...m.aligns], widths: [...m.widths] });
const insertRow = onRows(insertColumn), deleteRow = onRows(deleteColumn), moveRow = onRows(moveColumn);

// The smallest rectangle around an area that cuts no merged cell.
function wholeArea(m, area) {
  const owner = ownersOf(m), out = { ...area };
  for (let again = true; again;) {
    again = false;
    for (let r = out.r0; r <= out.r1; r++) {
      for (let c = out.c0; c <= out.c1; c++) {
        const [or, oc] = owner[r][c], cell = m.rows[or][oc];
        const grown = { r0: Math.min(out.r0, or), c0: Math.min(out.c0, oc), r1: Math.max(out.r1, or + cell.down - 1), c1: Math.max(out.c1, oc + cell.across - 1) };
        if (Object.keys(out).some((k) => out[k] !== grown[k])) { Object.assign(out, grown); again = true; }
      }
    }
  }
  return out;
}

function mergeArea(source, area) {
  const m = copyOf(source), { r0, c0, r1, c1 } = wholeArea(source, area);
  const texts = [];
  for (let r = r0; r <= r1; r++) {
    for (let c = c0; c <= c1; c++) {
      if (m.rows[r][c] && m.rows[r][c].text.trim()) texts.push(m.rows[r][c].text.trim());
      m.rows[r][c] = null;
    }
  }
  m.rows[r0][c0] = { text: texts.join("\n"), across: c1 - c0 + 1, down: r1 - r0 + 1 };
  return m;
}

function splitArea(source, area) {
  const m = copyOf(source), { r0, c0, r1, c1 } = wholeArea(source, area);
  for (let r = r0; r <= r1; r++) {
    for (let c = c0; c <= c1; c++) m.rows[r][c] = m.rows[r][c] ? { ...m.rows[r][c], across: 1, down: 1 } : blankCell();
  }
  return m;
}

// Cells from the clipboard, from (r, c) on; the table grows as needed.
function fillCells(source, r, c, texts) {
  let m = copyOf(source);
  while (m.rows.length < r + texts.length) m = insertRow(m, m.rows.length);
  while (columns(m) < c + Math.max(...texts.map((row) => row.length))) m = insertColumn(m, columns(m));
  const owner = ownersOf(m);
  texts.forEach((row, i) => row.forEach((text, j) => {
    const [or, oc] = owner[r + i][c + j];
    if (or === r + i && oc === c + j) m.rows[or][oc].text = text.trim();
  }));
  return m;
}

// ---- the editor -----------------------------------------------------------------------
const tabler = { model: null, from: null, to: null, history: [], lines: null, dragging: false };

function openTable(model, lines) {
  Object.assign(tabler, { model: copyOf(model), from: [0, 0], to: [0, 0], history: [], lines });
  $("tableDialog").append($("toasts"));
  $("tableDialog").showModal();
  renderTable([0, 0]);
}

const tableArea = () => wholeArea(tabler.model, {
  r0: Math.min(tabler.from[0], tabler.to[0]), r1: Math.max(tabler.from[0], tabler.to[0]),
  c0: Math.min(tabler.from[1], tabler.to[1]), c1: Math.max(tabler.from[1], tabler.to[1]) });

function changeTable(work, focus) {
  const before = copyOf(tabler.model);
  let after;
  try {
    after = work(tabler.model, tableArea());
  } catch (error) {
    return toast(error.message, true);
  }
  if (after.rows.length * columns(after) > MOST_CELLS) return toast(t("tableLarge"), true);
  tabler.history.push(before);
  tabler.model = after;
  const keep = ([r, c]) => [Math.min(Math.max(0, r), after.rows.length - 1), Math.min(Math.max(0, c), columns(after) - 1)];
  tabler.from = keep(focus || tabler.from);
  tabler.to = keep(focus || tabler.to);
  renderTable(tabler.from);
}

function undoTable() {
  if (!tabler.history.length) return;
  tabler.model = tabler.history.pop();
  tabler.from = tabler.to = [0, 0];
  renderTable([0, 0]);
}

// Several rows or columns at once, from the last, so the numbers stay right.
const eachOf = (from, to, work) => (m) => { for (let k = to; k >= from; k--) m = work(m, k); return m; };

function tableTools() {
  const area = tableArea();
  const tool = (key, work, off = false) => el("button", { type: "button", disabled: off, onclick: work }, t(key));
  const group = (key, ...tools) => el("div", { class: "group" }, el("span", {}, t(key)), ...tools);
  const { r0, c0, r1, c1 } = area, m = tabler.model;
  const cell = m.rows[r0][c0];
  const merged = m.rows.slice(r0, r1 + 1).some((row) => row.slice(c0, c1 + 1).some((x) => !x || x.across * x.down > 1));
  const align = (value) => (model) => { const out = copyOf(model); for (let c = c0; c <= c1; c++) out.aligns[c] = value; return out; };
  return [
    group("tableColumns",
      tool("tableBefore", () => changeTable((x) => insertColumn(x, c0), [r0, c0])), tool("tableAfter", () => changeTable((x) => insertColumn(x, c1 + 1), [r0, c1 + 1])),
      tool("tableToLeft", () => changeTable((x) => moveColumn(x, c0, c0 - 1), [r0, c0 - 1]), c0 !== c1 || !c0), tool("tableToRight", () => changeTable((x) => moveColumn(x, c0, c0 + 1), [r0, c0 + 1]), c0 !== c1 || c1 === columns(m) - 1),
      tool("tableDelete", () => changeTable(eachOf(c0, c1, deleteColumn), [r0, c0]), c1 - c0 + 1 >= columns(m))),
    group("tableRows",
      tool("tableAbove", () => changeTable((x) => insertRow(x, r0), [r0, c0])), tool("tableBelow", () => changeTable((x) => insertRow(x, r1 + 1), [r1 + 1, c0])),
      tool("tableUp", () => changeTable((x) => moveRow(x, r0, r0 - 1), [r0 - 1, c0]), r0 !== r1 || !r0), tool("tableDown", () => changeTable((x) => moveRow(x, r0, r0 + 1), [r0 + 1, c0]), r0 !== r1 || r1 === m.rows.length - 1),
      tool("tableDelete", () => changeTable(eachOf(r0, r1, deleteRow), [r0, c0]), r1 - r0 + 1 >= m.rows.length)),
    group("tableCells",
      tool("tableMerge", () => changeTable(mergeArea, [r0, c0]), r0 === r1 && c0 === c1 || !!cell && cell.down === r1 - r0 + 1 && cell.across === c1 - c0 + 1),
      tool("tableSplit", () => changeTable(splitArea, [r0, c0]), !merged)),
    group("tableText",
      tool("tableLeft", () => changeTable(align("left"))), tool("tableCenter", () => changeTable(align("center"))), tool("tableRight", () => changeTable(align("right")))),
    el("button", { type: "button", class: "quiet", disabled: !tabler.history.length, onclick: undoTable }, t("tableUndo")),
  ];
}

function renderTable(focus) {
  const m = tabler.model, grid = $("tableGrid");
  const head = el("tr", {}, el("th", {}), ...m.widths.map((width, c) => {
    const size = el("input", { type: "number", min: "5", max: "400", step: "1", value: width || "", placeholder: t("tableAuto"), "aria-label": t("tableWidth", { n: c + 1 }),
      onchange: () => changeTable((x) => { const out = copyOf(x); out.widths[c] = Number(size.value) >= 5 ? Math.min(400, Number(size.value)) : null; return out; }) });
    return el("th", { class: "column", onclick: (e) => { if (e.target !== size) choose([0, c], [m.rows.length - 1, c], e.shiftKey); } }, size);
  }));
  const rows = m.rows.map((row, r) => el("tr", {}, el("th", { class: "line", onclick: (e) => choose([r, 0], [r, columns(m) - 1], e.shiftKey) }, String(r + 1)),
    ...row.map((cell, c) => cell && tableCell(cell, r, c)).filter(Boolean)));
  grid.replaceChildren(el("thead", {}, head), el("tbody", {}, ...rows));
  for (const area of grid.querySelectorAll("textarea")) fitCell(area);
  $("tableHeader").checked = m.header;
  showChoice();
  if (focus) {
    const [r, c] = ownersOf(m)[focus[0]][focus[1]];
    const area = grid.querySelector(`textarea[data-at="${r},${c}"]`);
    if (area) area.focus();
  }
}

function fitCell(area) {
  area.style.height = "auto";
  area.style.height = `${area.scrollHeight}px`;
}

function tableCell(cell, r, c) {
  const area = el("textarea", { rows: 1, spellcheck: true, "data-at": `${r},${c}`, class: cell.across > 1 ? "center" : tabler.model.aligns[c],
    oninput: () => {
      if (!tabler.touched) { tabler.history.push(copyOf(tabler.model)); tabler.touched = true; }      // one step of undo per cell
      tabler.model.rows[r][c].text = area.value;
      fitCell(area);
    },
    onfocus: () => { tabler.touched = false; if (!tabler.dragging) { tabler.from = tabler.to = [r, c]; showChoice(); } },
    onkeydown: (e) => tableKey(e, area, r, c),
    onpaste: (e) => {
      const texts = parseTabs(e.clipboardData.getData("text/plain"));
      if (texts.length * texts[0].length < 2 || !texts.some((row) => row.length > 1) && texts.length > 1 && !e.clipboardData.types.includes("text/html")) return;
      e.preventDefault();
      changeTable((x) => fillCells(x, r, c, texts), [r, c]);
    } });
  area.value = cell.text;
  const td = el("td", { onpointerdown: (e) => {
    if (e.shiftKey) { e.preventDefault(); tabler.to = [r, c]; showChoice(); } else { tabler.dragging = false; tabler.start = [r, c]; }
  }, onpointerenter: (e) => {
    if (!(e.buttons & 1) || !tabler.start || samePlace(tabler.start, [r, c])) return;
    tabler.dragging = true;
    tabler.from = tabler.start;
    tabler.to = [r, c];
    getSelection().removeAllRanges();
    showChoice();
  } }, area);
  td.colSpan = cell.across;
  td.rowSpan = cell.down;
  const width = tabler.model.widths[c];
  if (width && cell.across === 1) td.style.width = td.style.minWidth = `${Math.max(48, width * 3.4)}px`;
  return td;
}

// Arrows leave a cell at its edges, like in a spreadsheet.
function tableKey(e, area, r, c) {
  const step = { ArrowUp: [-1, 0], ArrowDown: [1, 0] }[e.key];
  if (!step || e.shiftKey || e.altKey || e.ctrlKey || e.metaKey) return;
  const rest = step[0] < 0 ? area.value.slice(0, area.selectionStart) : area.value.slice(area.selectionEnd);
  const row = r + (step[0] < 0 ? -1 : tabler.model.rows[r][c].down);
  if (rest.includes("\n") || row < 0 || row >= tabler.model.rows.length) return;
  e.preventDefault();
  const [or, oc] = ownersOf(tabler.model)[row][c];
  $("tableGrid").querySelector(`textarea[data-at="${or},${oc}"]`).focus();
}

function choose(from, to, extend) {
  if (!extend) tabler.from = from;
  tabler.to = to;
  showChoice();
}

function showChoice() {
  const { r0, c0, r1, c1 } = tableArea(), many = r0 !== r1 || c0 !== c1;
  for (const area of $("tableGrid").querySelectorAll("textarea")) {
    const [r, c] = area.dataset.at.split(",").map(Number);
    area.parentElement.classList.toggle("on", many && r >= r0 && r <= r1 && c >= c0 && c <= c1);
  }
  $("tableTools").replaceChildren(...tableTools());
}

// The tables of the text field, as buttons.
function renderTables() {
  const box = $("tables"), found = state.file ? [] : tablesOf($("text").value);
  box.hidden = !found.length;
  box.replaceChildren(...found.map(({ start, end, model }, n) => {
    const name = (model.rows[0].find((cell) => cell && cell.text.trim()) || { text: "" }).text.split("\n")[0].slice(0, 18);
    return el("button", { type: "button", title: t("tableEdit"), onclick: () => openTable(model, { start, end }) },
      t("tableName", { n: n + 1, size: `${model.rows.length}×${columns(model)}` }) + (name ? ` · ${name}` : ""));
  }));
}

// Puts the edited table where it was, or a new one where the cursor is.
function saveTable(remove = false) {
  const field = $("text"), lines = field.value.split("\n"), written = remove ? [] : writeTable(tabler.model);
  if (tabler.lines) lines.splice(tabler.lines.start, tabler.lines.end - tabler.lines.start, ...written);
  else if (!remove) {
    const row = field.value.slice(0, field.selectionStart).split("\n").length;
    const at = field.value.trim() ? row : 0;
    lines.splice(at, 0, ...(at && lines[at - 1].trim() ? [""] : []), ...written, ...(lines[at] && lines[at].trim() ? [""] : []));
  }
  field.value = lines.join("\n");
  closeTable();
  field.dispatchEvent(new Event("input"));
}

function closeTable() {
  document.body.append($("toasts"));
  $("tableDialog").close();
}

function pasteIntoText(e) {
  const pasted = pastedText(e.clipboardData.getData("text/plain"));
  if (!pasted) return;
  e.preventDefault();
  const field = $("text");
  const before = field.value.slice(0, field.selectionStart), after = field.value.slice(field.selectionEnd);
  const text = (before && !before.endsWith("\n\n") ? (before.endsWith("\n") ? "\n" : "\n\n") : "") + pasted.text + (after.startsWith("\n") || !after ? "\n" : "\n\n");
  if (!document.execCommand("insertText", false, text)) {         // keeps Ctrl+Z
    field.setRangeText(text, field.selectionStart, field.selectionEnd, "end");
    field.dispatchEvent(new Event("input"));
  }
  toast(t("tablePasted"));
}

function wireTables() {
  on("newTable", "click", () => openTable(newTable(3, 3), null));
  on("tableSave", "click", () => saveTable());
  on("tableRemove", "click", () => saveTable(true));
  on("tableCancel", "click", closeTable);
  on("tableClose", "click", closeTable);
  $("tableDialog").addEventListener("cancel", () => document.body.append($("toasts")));
  $("tableHeader").addEventListener("change", (e) => { tabler.history.push(copyOf(tabler.model)); tabler.model.header = e.target.checked; showChoice(); });
  window.addEventListener("pointerup", () => { tabler.start = null; setTimeout(() => { tabler.dragging = false; }); });
  $("text").addEventListener("paste", pasteIntoText);
  $("text").addEventListener("input", renderTables);
}
