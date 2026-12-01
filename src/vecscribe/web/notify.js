// "The sheet is done" for somebody who walked away: a system notice, a soft chime and the progress in the tab title.
// Nothing here runs at load, and a missing browser feature never throws.
const PAGE_TITLE = "VecScribe";
const ENDINGS = ["done", "failed", "stopped"];
const notice = { audio: null, done: false, listening: false };

/** 0..1: strokes on the paper, else lines sent. */
function jobRatio(job) {
  const [part, whole] = job.strokes ? [job.drawn, job.strokes] : [job.sent, job.total];
  return whole ? Math.min(1, Math.max(0, part / whole)) : 0;
}

/** The tab title: progress while a job runs, "done" after a sheet until the page is looked at. */
function jobTitle(job, done = false) {
  if (job && job.running) {
    const waiting = ["paused", "held"].includes(job.state);
    return `${waiting ? t("titlePaused") : Math.round(jobRatio(job) * 100) + "%"} · ${PAGE_TITLE}`;
  }
  return done ? `${t("titleDone")} · ${PAGE_TITLE}` : PAGE_TITLE;
}

/** Whether a job that has just ended is worth a message: not a cancelled one, not the outline. */
const worthTelling = (job) => ENDINGS.includes(job.state) && !["outline", "scribble"].includes(job.label);

function showJobTitle(job) {
  try { document.title = jobTitle(job, notice.done); } catch (_) { /* no title, no progress */ }
}

function seen() {
  if (!notice.done || document.hidden || !document.hasFocus()) return;
  notice.done = false;
  document.title = PAGE_TITLE;
}

async function askForNotices() {
  try {
    if (!("Notification" in window)) return false;
    notice.audio = notice.audio || new AudioContext();      // made on a click, or the browser keeps it silent
    notice.audio.resume();
    if (Notification.permission === "default") await Notification.requestPermission();
    return Notification.permission === "granted";
  } catch (_) {
    return false;
  }
}

function chime() {
  try {
    const ctx = notice.audio;
    if (!ctx) return;
    ctx.resume();
    [[660, 0], [880, 0.22]].forEach(([hz, after]) => {
      const tone = ctx.createOscillator(), volume = ctx.createGain(), at = ctx.currentTime + after;
      tone.frequency.value = hz;
      volume.gain.setValueAtTime(0.0001, at);
      volume.gain.exponentialRampToValueAtTime(0.12, at + 0.03);
      volume.gain.exponentialRampToValueAtTime(0.0001, at + 0.6);
      tone.connect(volume).connect(ctx.destination);
      tone.start(at);
      tone.stop(at + 0.65);
    });
  } catch (_) { /* silence is fine */ }
}

/** A job has ended: the title always, the notice and the chime when the person asked for them. */
function jobFinished(job, values, wanted) {
  if (!worthTelling(job)) return;
  try {
    if (job.state === "done" && (document.hidden || !document.hasFocus())) {
      notice.done = true;
      if (!notice.listening) {
        notice.listening = true;
        window.addEventListener("focus", seen);
        document.addEventListener("visibilitychange", seen);
      }
    }
    if (!wanted) return;
    chime();
    if (!document.hidden && document.hasFocus()) return;
    if (!("Notification" in window) || Notification.permission !== "granted") return;
    const text = job.state === "done" ? t("jobDone", values) : job.state === "failed" ? t("jobFailed", values) : t("jobStopped");
    const box = new Notification(PAGE_TITLE, { body: text, tag: "vecscribe-job", icon: "icon.svg" });
    box.onclick = () => { window.focus(); box.close(); };
  } catch (_) { /* a notice that cannot be shown is not an error */ }
}

function wireNotify() {
  const box = $("notify");
  box.checked = !!state.prefs.notify;
  document.addEventListener("pointerdown", () => {       // a browser lets a page sound only after a click
    try { if (box.checked && !notice.audio) notice.audio = new AudioContext(); } catch (_) { /* silent */ }
  });
  box.addEventListener("change", async () => {
    if (box.checked && !(await askForNotices())) {
      box.checked = false;
      toast(t("notifyDenied"), true);
    }
    state.prefs.notify = box.checked;
    savePreferences();
  });
}
