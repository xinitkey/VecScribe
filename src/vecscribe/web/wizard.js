"use strict";
// Step-by-step calibration: the plotter moves a little, the person says what
// they saw.  Nothing is saved before the answers agree with each other.

const ARROWS = { up: "↑", left: "←", right: "→", down: "↓" };
const OPPOSITE = { up: "down", down: "up", left: "right", right: "left" };
const VECTORS = { right: [1, 0], left: [-1, 0], up: [0, -1], down: [0, 1] };
const CORNERS = ["top-left", "top-right", "bottom-left", "bottom-right"];
const FAR_CORNER = { "top-left": "bottom-right", "top-right": "bottom-left", "bottom-left": "top-right", "bottom-right": "top-left" };
const CORNER_TEXT = { "top-left": "topLeft", "top-right": "topRight", "bottom-left": "bottomLeft", "bottom-right": "bottomRight" };
const TESTS = [["x", 1], ["x", -1], ["y", 1], ["y", -1]];
const MARGIN = 2;           // mm kept from the far stop
const PEN_TRY = 1;          // mm, the first move that shows which way the pen goes
const LEAST_FIELD = 20;     // mm
const SETTLE = 600;         // ms a new screen ignores clicks: the buttons of two screens lie on top of each other

const wizard = { screen: "", busy: false, opened: 0, key: "", shown: 0 };

const sideways = (direction) => direction === "left" || direction === "right";
const cornerName = (corner) => t(CORNER_TEXT[corner]);

function el(tag, attributes = {}, ...children) {
  const e = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name.startsWith("on")) e.addEventListener(name.slice(2), value);
    else if (name in e && typeof value !== "string") e[name] = value;
    else e.setAttribute(name, value);
  }
  e.append(...children);
  return e;
}

const line = (key, values, className = "") => el("p", className ? { class: className } : {}, t(key, values));
const list = (...keys) => el("ol", { class: "todo" }, ...keys.map((key) => el("li", {}, t(key))));

// A button of the wizard: one action at a time, buttons wait until it is over.
function choice(label, work, className = "") {
  return el("button", { type: "button", class: className, onclick: () => perform(work) }, label);
}

async function perform(work) {
  if (wizard.busy || performance.now() - wizard.shown < SETTLE) return;
  const opened = wizard.opened;
  wizard.busy = true;
  renderWizard();
  try {
    await work();
  } catch (error) {
    if (opened === wizard.opened) toast(error.message, true);
  } finally {
    if (opened === wizard.opened) {
      wizard.busy = false;
      renderWizard();
    }
  }
}

function go(screen, changes = {}) {
  Object.assign(wizard, { phase: "", problem: "" }, changes, { screen });
}

// ---- opening and closing -------------------------------------------------------
function openWizard(stage) {
  if (!state.status.connected) return toast(t("e.no_device"), true);
  Object.assign(wizard, { stage, busy: false, opened: wizard.opened + 1, distance: 60, agreed: false, step: 10, probing: false });
  if (stage === "field") {            // the directions are known, only the size is wrong
    const { x_dir, y_dir, corner } = state.profile.axes;
    go("corner", { axes: { x_dir, y_dir }, corner, field: null });
  } else go(stage === "pen" ? "penKind" : "middle");
  $("wizard").append($("toasts"));
  $("wizard").showModal();
  renderWizard();
}

function closeWizard() {
  $("wizard").close();
}

function wizardClosed() {
  wizard.opened += 1;
  document.body.append($("toasts"));
  if (wizard.probing && state.status.connected && !state.status.stopped) {
    wizard.probing = false;         // given up with the pen lowered
    command("pen_probe", { mechanism: "z", value: state.profile.pen.z_up }).catch(() => {});
  }
  if (state.status.connected) refresh();
}

// Called with every status report.
function wizardStatus(status) {
  if (!$("wizard").open) return;
  if (!status.connected) return closeWizard();
  const stopped = status.stopped || (status.machine || {}).state === "Alarm";
  if (stopped && wizard.screen !== "stopped") {
    wizard.probing = false;
    go("stopped");
    wizard.opened += 1;             // whatever was going on is over
    wizard.busy = false;
    return renderWizard();
  }
  if (wizard.screen === "outline" && wizard.phase === "running" && !status.job.running) {
    wizard.phase = status.job.state === "done" ? "ask" : "";
    return renderWizard();
  }
  moveDot(status);
}

function renderWizard() {
  const dialog = $("wizard");
  if (!dialog.open) return;
  const key = [wizard.opened, wizard.screen, wizard.phase === "ask", wizard.at].join();
  if (key !== wizard.key) Object.assign(wizard, { key, shown: performance.now() });
  const body = $("wBody"), foot = $("wFoot");
  body.replaceChildren();
  foot.replaceChildren();
  $("wTitle").textContent = t({ pen: "wPen", axes: "wAxes", field: "wReach" }[wizard.stage]);
  SCREENS[wizard.screen](body, foot);
  if (wizard.busy) for (const e of dialog.querySelectorAll("#wBody button, #wBody input, #wBody select, #wFoot button")) e.disabled = true;
  moveDot(state.status);
}

// ---- pen -------------------------------------------------------------------------
const millimetres = (value) => (Math.round(value * 10) / 10).toFixed(1);

async function choosePen(mechanism) {
  if (state.profile.pen.mechanism !== mechanism) await quietly({ pen: { mechanism, calibrated: false } });
  go(mechanism === "z" ? "penUp" : "servo", { s: state.profile.pen.s_up, servoUp: null, servoDown: null });
}

async function quietly(patch) {
  state.profile = await api("PATCH", "profile", patch);
  renderProfile();
  await refresh();
}

async function probeTo(z) {
  wizard.probing = z !== state.profile.pen.z_up;
  await command("pen_probe", { mechanism: "z", value: Math.round(z * 10) / 10 });
  wizard.z = Math.round(z * 10) / 10;
}

const depth = () => wizard.sign * (wizard.z - state.profile.pen.z_up);

async function lower(by) {
  const pen = state.profile.pen;
  const z = pen.z_up + wizard.sign * Math.max(0, depth() + by);
  if (Math.abs(z) > pen.z_limit) throw new Error(t("wPenLimit", { n: pen.z_limit }));
  await probeTo(z);
}

async function penFinished() {
  wizard.probing = false;
  await saveProfile({ pen: { ...wizard.pen, calibrated: true } });
  if (state.status.simulated || state.status.readiness.axes) return go("penDone");
  wizard.stage = "axes";
  go("middle");
}

function motorsNote(body) {
  if (state.status.motors !== "released" || state.profile.pen.mechanism !== "z") return;
  body.append(el("div", { class: "note warn" }, t("motorsHint"),
    choice(t("keepMotors"), async () => { if (confirm(t("motorsConfirm"))) await command("keep_motors_on"); })));
}

// ---- axes --------------------------------------------------------------------------
const settled = () => api("POST", "position");

async function shift(axis, distance) {
  await api("POST", "command", { action: "axis_test", [axis === "x" ? "dx" : "dy"]: distance });
  return settled();
}

async function startTests() {
  wizard.centre = await settled();
  go("tests", { at: 0, answers: [], phase: "moving" });
  renderWizard();
  await runTest();
}

async function runTest() {
  const [axis, sign] = TESTS[wizard.at];
  wizard.phase = "moving";
  renderWizard();
  await shift(axis, sign * wizard.distance);
  wizard.phase = "ask";
}

async function goBack() {
  const [axis, sign] = TESTS[wizard.at];
  wizard.phase = "back";
  renderWizard();
  await shift(axis, -sign * wizard.distance);
}

async function repeatTest() {
  await goBack();
  await runTest();
}

// The answers have to agree: X- runs against X+, Y across X.
function contradiction(answers) {
  const [a, b, c, d] = answers;
  if (b && b !== OPPOSITE[a]) return { key: "wDiffer", from: 0, values: { axis: "X", a: ARROWS[a], b: ARROWS[b] } };
  if (c && sideways(c) === sideways(a)) return { key: "wSameEdge", from: 0, values: { a: ARROWS[a], b: ARROWS[c] } };
  if (d && d !== OPPOSITE[c]) return { key: "wDiffer", from: 2, values: { axis: "Y", a: ARROWS[c], b: ARROWS[d] } };
  return null;
}

async function answerTest(direction) {
  wizard.answers[wizard.at] = direction;
  wizard.problem = "";
  await goBack();
  const trouble = contradiction(wizard.answers);
  if (trouble) {
    wizard.at = trouble.from;
    wizard.answers.length = trouble.from;
    wizard.phase = "problem";
    wizard.problem = t(trouble.key, trouble.values);
    return;
  }
  if (wizard.at < TESTS.length - 1) {
    wizard.at += 1;
    return runTest();
  }
  go("arrows", { axes: { x_dir: wizard.answers[0], y_dir: wizard.answers[2] } });
}

// Machine move for a direction seen on the sheet, as in geometry/orientation.py.
function machineMove(direction, distance) {
  const [px, py] = VECTORS[direction], ux = VECTORS[wizard.axes.x_dir], uy = VECTORS[wizard.axes.y_dir];
  return { dx: (px * ux[0] + py * ux[1]) * distance, dy: (px * uy[0] + py * uy[1]) * distance };
}

async function nudge(direction) {
  await api("POST", "command", { action: "jog", ...machineMove(direction, wizard.step) });
  wizard.here = await settled();
}

// From the parking corner to the far one, as seen on the sheet.
function measuredField(park, far) {
  const dx = far.x - park.x, dy = far.y - park.y;
  const ux = VECTORS[wizard.axes.x_dir], uy = VECTORS[wizard.axes.y_dir];
  const inwardX = wizard.corner.endsWith("left") ? 1 : -1, inwardY = wizard.corner.startsWith("top") ? 1 : -1;
  return { width: (dx * ux[0] + dy * uy[0]) * inwardX, height: (dx * ux[1] + dy * uy[1]) * inwardY };
}

// What has been measured so far, with the margin taken off.
function fieldNow() {
  if (wizard.field) return { ...wizard.field, ok: true };
  const field = measuredField(wizard.here, wizard.far);
  const width = Math.floor(field.width - MARGIN), height = Math.floor(field.height - MARGIN);
  return { width, height, ok: width >= LEAST_FIELD && height >= LEAST_FIELD };
}

function fieldText(field) {
  if (field.ok) return t("wField", { w: field.width, h: field.height });
  if (field.width < -MARGIN || field.height < -MARGIN) return t("wFieldWrong", { corner: cornerName(wizard.corner) });
  return t("wFieldNone");
}

async function parked() {
  if (!wizard.field) {
    wizard.here = await settled();
    if (wizard.here.resets !== wizard.far.resets) { go("far"); throw new Error(t("wLostPlace")); }
  }
  const { width, height, ok } = fieldNow();
  if (!ok) throw new Error(fieldText(fieldNow()));
  const alongX = sideways(wizard.axes.x_dir);
  wizard.result = { width, height };
  await saveProfile({
    axes: { ...wizard.axes, corner: wizard.corner, calibrated: true },
    travel_x: alongX ? width : height, travel_y: alongX ? height : width,
  });
  await command("zero");
  go("axesDone");
}

async function traceOutline() {
  const sheet = state.note || readGroup("sheet");
  await api("POST", "outline", { width: sheet.width, height: sheet.height });
  await refresh();
  go("outline", { phase: "running" });
}

// ---- pictures ------------------------------------------------------------------------
// The sheet as the reader sees it, with four big answers around it.
function compass(work, options = {}) {
  const box = el("div", { class: "compass" });
  for (const side of Object.keys(ARROWS)) {
    const b = choice(ARROWS[side], () => work(side), "arrow " + side);
    b.setAttribute("aria-label", t("dir" + side[0].toUpperCase() + side.slice(1)));
    b.disabled = !!options.disabled;
    box.append(b);
  }
  const page = el("div", { class: "page" }, el("span", {}, t("wPageTop")));
  if (options.goal) page.append(el("b", { class: "goal " + options.goal }));
  else page.append(el("i", { class: "dot" + (state.status.simulated ? " live" : "") }));
  box.append(page);
  return box;
}

// Only the simulator can tell where its carriage "really" is.
function moveDot(status) {
  const dot = document.querySelector("#wizard .dot.live"), mpos = (status.machine || {}).mpos;
  if (!dot || !mpos || !wizard.centre) return;
  dot.style.transform = `translate(${((mpos[0] - wizard.centre.x) * 0.5).toFixed(1)}px, ${((mpos[1] - wizard.centre.y) * 0.5).toFixed(1)}px)`;
}

function stepPicker() {
  const select = el("select", { "aria-label": t("step"), onchange: (e) => { wizard.step = Number(e.target.value); } });
  for (const n of [1, 5, 10, 50]) select.append(new Option(t("wStep", { n }), n, false, n === wizard.step));
  return select;
}

function cornerPicker() {
  const box = el("div", { class: "corners" });
  for (const corner of CORNERS) {
    const b = el("button", { type: "button", class: corner + (wizard.corner === corner ? " on" : ""),
      onclick: () => { wizard.corner = corner; renderWizard(); } }, cornerName(corner));
    b.setAttribute("aria-pressed", String(wizard.corner === corner));
    box.append(b);
  }
  return box;
}

// ---- screens ---------------------------------------------------------------------------
const SCREENS = {
  penKind(body) {
    body.append(line("wKind"),
      el("div", { class: "options" },
        choice(t("wKindZ"), () => choosePen("z")), choice(t("wKindS"), () => choosePen("spindle"))),
      line("wKindHint", {}, "hint"));
  },

  penUp(body, foot) {
    body.append(line("wUp"), list("wUp1", "wUp2", "wUp3"));
    motorsNote(body);
    body.append(line("wUpStuck", {}, "hint"),
      el("div", { class: "options small" },
        choice("Z −1", () => command("jog", { dz: -1 })), choice("Z +1", () => command("jog", { dz: 1 }))));
    foot.append(choice(t("wIsUp"), async () => {
      await command("pen_is_up");
      go("penWay", { z: state.profile.pen.z_up });
    }, "primary"));
  },

  penWay(body, foot) {
    if (wizard.phase !== "ask") {
      body.append(line("wWay"));
      foot.append(choice(t("wWayTry"), async () => {
        const pen = state.profile.pen;
        await probeTo(pen.z_up + PEN_TRY > pen.z_limit ? pen.z_up - PEN_TRY : pen.z_up + PEN_TRY);
        await settled();
        wizard.phase = "ask";
      }, "primary"));
      return;
    }
    const tried = Math.sign(wizard.z - state.profile.pen.z_up);
    const back = () => probeTo(state.profile.pen.z_up);
    body.append(line("wWayAsk", {}, "ask"), el("div", { class: "options" },
      choice(t("wWayDown"), () => go("penDown", { sign: tried })),
      choice(t("wWayUp"), async () => { await back(); go("penDown", { sign: -tried }); }),
      choice(t("wWayNone"), async () => { await back(); go("penDead"); })));
  },

  penDead(body, foot) {
    body.append(line("wDead"), list("wDead1", "wDead2", "wDead3"));
    foot.append(choice(t("wTryServo"), () => choosePen("spindle")), choice(t("wAgain"), () => go("penUp"), "primary"));
  },

  penDown(body, foot) {
    body.append(line("wDown"), el("div", { class: "probe" },
      choice(t("wHigher", { n: "0.5" }), () => lower(-0.5)), choice(t("wHigher", { n: "0.1" }), () => lower(-0.1)),
      el("output", {}, t("wDepth", { n: millimetres(depth()) })),
      choice(t("wLower", { n: "0.1" }), () => lower(0.1)), choice(t("wLower", { n: "0.5" }), () => lower(0.5))),
      line("wDownHint", {}, "hint"));
    const write = choice(t("wWrites"), async () => {
      const { z_up: zUp } = state.profile.pen;
      const found = { z_up: zUp, z_down: wizard.z };
      await probeTo(zUp);
      await settled();
      go("penLift", { pen: found });
    }, "primary");
    write.disabled = depth() <= 0;
    foot.append(write);
  },

  penLift(body, foot) {
    body.append(line("wLift", {}, "ask"));
    foot.append(choice(t("wLiftNo"), () => go("penUp")),
      choice(t("wLiftAgain"), async () => {
        await probeTo(wizard.pen.z_down);
        await settled();
        await probeTo(wizard.pen.z_up);
        await settled();
      }),
      choice(t("wLiftYes"), penFinished, "primary"));
  },

  servo(body, foot) {
    const set = (by) => async () => {
      const s = Math.min(state.profile.pen.s_max, Math.max(0, wizard.s + by));
      await command("pen_probe", { mechanism: "spindle", value: s });
      wizard.s = s;
    };
    body.append(line("wServo"), el("div", { class: "probe" },
      choice("−5", set(-5)), choice("−1", set(-1)), el("output", {}, `S ${wizard.s}`), choice("+1", set(1)), choice("+5", set(5))),
      el("div", { class: "options" },
        choice(t("takeUp") + (wizard.servoUp === null ? "" : `: ${wizard.servoUp}`), () => { wizard.servoUp = wizard.s; }),
        choice(t("takeDown") + (wizard.servoDown === null ? "" : `: ${wizard.servoDown}`), () => { wizard.servoDown = wizard.s; })),
      line("wServoHint", {}, "hint"));
    const save = choice(t("savePen"), async () => {
      wizard.pen = { s_up: wizard.servoUp, s_down: wizard.servoDown };
      await command("pen_probe", { mechanism: "spindle", value: wizard.servoUp });
      await penFinished();
    }, "primary");
    save.disabled = wizard.servoUp === null || wizard.servoDown === null || wizard.servoUp === wizard.servoDown;
    foot.append(save);
  },

  penDone(body, foot) {
    body.append(line("wPenDone"));
    foot.append(choice(t("wToAxes"), () => { wizard.stage = "axes"; go("middle"); }), choice(t("wFinish"), closeWizard, "primary"));
  },

  middle(body, foot) {
    const raw = (label, move) => choice(label, async () => { await api("POST", "command", { action: "jog", ...move }); await settled(); });
    const distance = el("select", { onchange: (e) => { wizard.distance = Number(e.target.value); renderWizard(); } });
    for (const n of [60, 30, 10]) distance.append(new Option(t("wCm", { n: n / 10 }), n, false, n === wizard.distance));
    body.append(line("wMiddle"), list("wMiddle1", "wMiddle2", "wMiddle3"),
      line("wMiddleRaw", {}, "hint"),
      el("div", { class: "options small four" }, raw("X −", { dx: -10 }), raw("X +", { dx: 10 }), raw("Y −", { dy: -10 }), raw("Y +", { dy: 10 })),
      el("label", { class: "inline" }, el("span", {}, t("wDistance")), distance),
      el("label", { class: "check" },
        el("input", { type: "checkbox", checked: wizard.agreed, onchange: (e) => { wizard.agreed = e.target.checked; renderWizard(); } }),
        el("span", {}, t("wAgree", { n: wizard.distance / 10 + 1 }))));
    const start = choice(t("wStart"), startTests, "primary");
    start.disabled = !wizard.agreed;
    foot.append(start);
  },

  tests(body, foot) {
    const asking = wizard.phase === "ask";
    body.append(el("p", { class: "count" }, t("wCount", { i: wizard.at + 1, n: TESTS.length })));
    if (wizard.phase === "problem") {
      body.append(el("p", { class: "note warn" }, wizard.problem));
      foot.append(choice(t("wFromMiddle"), () => go("middle")), choice(t("wRepeatPair"), runTest, "primary"));
      return;
    }
    body.append(line(asking ? "wAsk" : wizard.phase === "back" ? "wBack" : "wMoving", { n: wizard.distance / 10 }, "ask"),
      compass(answerTest, { disabled: !asking }), line("wAskHint", {}, "hint"));
    if (asking) foot.append(choice(t("wTrouble"), () => go("trouble")), choice(t("wRepeat"), repeatTest));
  },

  trouble(body, foot) {
    body.append(line("wTroubleText"), list("wTrouble1", "wTrouble2", "wTrouble3", "wTrouble4"));
    foot.append(choice(t("wRestart"), () => go("middle", { agreed: false }), "primary"));
  },

  arrows(body, foot) {
    wizard.step = Math.min(wizard.step, 10);
    body.append(line("wArrows"), compass(nudge), line("wArrowsHint", {}, "hint"));
    foot.append(choice(t("wArrowsNo"), () => go("middle", { agreed: false })),
      choice(t("wArrowsYes"), () => go("corner", { corner: state.profile.axes.corner, field: null }), "primary"));
  },

  corner(body, foot) {
    body.append(line("wCorner"), cornerPicker(), line("wCornerHint", {}, "hint"));
    foot.append(choice(t("wTypeField"), () => go("typed")), choice(t("wNext"), () => go("far"), "primary"));
  },

  far(body, foot) {
    const goal = FAR_CORNER[wizard.corner], corner = cornerName(goal);
    body.append(el("p", { class: "count" }, t("wCornerCount", { i: 1 })), line("wFar", { corner }, "ask"), line("wFarNotSheet", {}, "note"),
      compass(nudge, { goal }), el("label", { class: "inline" }, el("span", {}, t("step")), stepPicker()),
      line("wFarHint", {}, "hint"));
    foot.append(choice(t("wTypeField"), () => go("typed")),
      choice(t("wFarHere", { corner }), async () => {
        const far = await settled();
        go("park", { far, here: far, field: null });
      }, "primary"));
  },

  typed(body, foot) {
    const width = el("input", { type: "number", min: "20", max: "2000" }), height = el("input", { type: "number", min: "20", max: "2000" });
    body.append(line("wTyped"), el("div", { class: "row" },
      el("label", {}, el("span", {}, t("wWidth")), width), el("label", {}, el("span", {}, t("wHeight")), height)));
    foot.append(choice(t("wMeasure"), () => go("far")),
      choice(t("wNext"), () => {
        const field = { width: Number(width.value), height: Number(height.value) };
        if (!(field.width >= 20 && field.height >= 20)) throw new Error(t("wTypedBad"));
        go("park", { field });
      }, "primary"));
  },

  park(body, foot) {
    const corner = cornerName(wizard.corner), field = fieldNow();
    body.append(el("p", { class: "count" }, t("wCornerCount", { i: 2 })), line("wPark", { corner }, "ask"),
      compass(nudge, { goal: wizard.corner }), el("p", { class: field.ok ? "measured ok" : "measured" }, fieldText(field)), el("label", { class: "inline" }, el("span", {}, t("step")), stepPicker()),
      line("wParkHint", { corner }, "hint"));
    const here = choice(t("wParkHere"), parked, "primary");
    here.disabled = !field.ok;
    foot.append(choice(t("wToFar"), () => go(wizard.field ? "typed" : "far")), here);
  },

  axesDone(body, foot) {
    body.append(line("wAxesDone", { w: wizard.result.width, h: wizard.result.height, corner: cornerName(wizard.corner) }));
    if (!state.status.readiness.pen) {
      foot.append(choice(t("wToPen"), () => { wizard.stage = "pen"; go("penKind"); }, "primary"));
      return;
    }
    if (state.status.job.running) {         // a sheet is paused: the outline has to wait
      body.append(line("wGoOn", {}, "hint"));
      foot.append(choice(t("wFinish"), closeWizard, "primary"));
      return;
    }
    body.append(line("wOutlineHint", {}, "hint"));
    foot.append(choice(t("wFinish"), closeWizard), choice(t("outline"), traceOutline, "primary"));
  },

  outline(body, foot) {
    if (wizard.phase === "running") return body.append(line("wOutlineRuns", {}, "ask"));
    if (wizard.phase === "ask") {
      body.append(line("wOutlineAsk", {}, "ask"));
      foot.append(choice(t("wOutlineNo"), () => go("middle", { agreed: false })), choice(t("wOutlineYes"), closeWizard, "primary"));
      return;
    }
    body.append(line("wOutlineBroken"));
    foot.append(choice(t("wRestart"), () => go("middle", { agreed: false }), "primary"));
  },

  stopped(body, foot) {
    body.append(line("wStopped", {}, "ask"), list("wStopped1", "wStopped2", "wStopped3"));
    foot.append(choice(t("wUnlock"), async () => {
      await command("unlock");
      go(wizard.stage === "pen" ? "penKind" : "middle", { agreed: false });
    }, "primary"));
  },
};

function wireWizard() {
  const dialog = $("wizard");
  $("wClose").addEventListener("click", closeWizard);
  dialog.addEventListener("close", wizardClosed);
  dialog.addEventListener("cancel", (e) => { if (wizard.busy) e.preventDefault(); });     // Esc mid-move
}
