"use strict";
// The first-run tour.  It works on the real page: a ring marks what to use and
// a lesson ends by itself once the thing is done.

const tutorial = { on: false, step: 0, target: null, waiting: false };

const readyFor = (name) => (status) => !!(status.readiness && status.readiness[name]);
const writing = (status) => status.job.running && status.job.label !== "outline";

// target: what the ring marks; done: ends the lesson; offline: possible without a plotter;
// extra: one more button, way: it is the usual way to finish the lesson
const LESSONS = [
  { id: "connect", target: "#connectRow", offline: true, done: (s) => s.connected,
    extra: ["tDemo", connectDemo] },
  { id: "pen", target: "[data-ready=pen]", done: readyFor("pen"), extra: ["setUp", () => openWizard("pen")], way: true },
  { id: "axes", target: "[data-ready=axes]", done: readyFor("axes"), extra: ["setUp", () => openWizard("axes")], way: true },
  { id: "origin", target: "[data-ready=origin]", done: readyFor("origin") },
  { id: "outline", target: "#outline", done: (s, was) => was && was.job.running && !s.job.running && s.job.label === "outline" && s.job.state === "done",
    extra: ["tWrongWay", () => openWizard("axes")] },
  { id: "sheet", target: "#sheetRow", offline: true },
  { id: "text", target: "#text", offline: true, done: () => !!state.program, stay: true, extra: ["tSample", insertSample], way: true },
  { id: "look", target: "#sheetBox", offline: true },
  { id: "write", target: "#write", done: writing },
  { id: "running", target: "#jobButtons", done: (s) => !s.job.running, reading: true },
  { id: "end", target: "#tour", offline: true },
];

async function connectDemo() {
  if (state.status.connected) return;
  $("port").value = "demo";
  selectPort("demo");
  await toggleConnection();
}

async function insertSample() {
  try { await keepText(); } catch (error) { return toast(error.message, true); }
  $("text").value = t("tSampleText");
  layoutSoon(0);
}

const lesson = () => LESSONS[tutorial.step];

function startTour() {
  tutorial.on = true;
  tutorial.step = -1;
  nextLesson();
}

function endTour() {
  tutorial.on = false;
  light(null);
  $("coach").hidden = true;
  rememberTour();
}

function rememberTour() {
  state.prefs.tutorial = "done";
  savePreferences();
}

// Lessons about something that is ready already are not given.
function nextLesson() {
  const last = LESSONS.length - 1;
  do tutorial.step += 1;
  while (tutorial.step < last && !lesson().stay && lesson().done && lesson().done(state.status));
  renderCoach(true);
}

function previousLesson() {
  tutorial.step = Math.max(0, tutorial.step - 1);
  renderCoach(true);
}

// Called with every status report.
function tourStatus(status, before) {
  if (!tutorial.on) return;
  if (!status.connected && !lesson().offline && before.connected) {
    tutorial.step = 0;              // the plotter went away: back to connecting
    return renderCoach(true);
  }
  const done = !!lesson().done && lesson().done(status, before);
  if (done && tutorial.waiting && !lesson().stay) return nextLesson();
  renderCoach(false);
}

function light(element) {
  if (tutorial.target === element) return;
  if (tutorial.target) tutorial.target.classList.remove("lit");
  tutorial.target = element;
  if (!element) return;
  element.classList.add("lit");
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  element.scrollIntoView({ block: "center", behavior: calm ? "auto" : "smooth" });
}

function renderCoach(fresh) {
  if (!tutorial.on) return;
  const l = lesson(), last = tutorial.step === LESSONS.length - 1;
  if (fresh) {
    light(null);
    tutorial.waiting = !!l.done && !l.done(state.status, state.status);     // going back to a finished lesson stays there
  }
  const target = document.querySelector(l.target);
  light(target && target.offsetParent !== null ? target : null);
  const finished = !l.done || l.reading || l.done(state.status, state.status);
  $("coach").hidden = false;
  $("coachCount").textContent = t("tCount", { i: tutorial.step + 1, n: LESSONS.length });
  $("coachBar").style.transform = `scaleX(${(tutorial.step + 1) / LESSONS.length})`;
  $("coachTitle").textContent = t(`t.${l.id}`);
  $("coachText").textContent = t(`t.${l.id}Text`);
  $("coachExtra").hidden = !l.extra;
  if (l.extra) $("coachExtra").textContent = t(l.extra[0]);
  $("coachBack").hidden = tutorial.step === 0;
  $("coachNext").textContent = t(last ? "tFinish" : finished ? "tNext" : "tSkip");
  $("coachNext").classList.toggle("primary", finished);
  $("coachExtra").classList.toggle("primary", !finished && !!l.way);
}

function welcome() {
  $("welcomeLang").value = lang;
  $("welcome").showModal();
}

function wireTour() {
  on("tour", "click", startTour);
  on("coachNext", "click", () => (tutorial.step === LESSONS.length - 1 ? endTour() : nextLesson()));
  on("coachBack", "click", previousLesson);
  on("coachClose", "click", endTour);
  on("coachExtra", "click", () => lesson().extra[1]());
  on("welcomeStart", "click", () => { $("welcome").close(); startTour(); });
  on("welcomeSkip", "click", () => $("welcome").close());
  $("welcome").addEventListener("close", () => { if (!tutorial.on) rememberTour(); });
  $("welcomeLang").addEventListener("change", (e) => { setLang(e.target.value); savePreferences(); });
}
