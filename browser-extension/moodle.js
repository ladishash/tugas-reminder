// Shared by the background worker and the LMS-page content script.
// Reads your Moodle (CeLOE) Timeline the same way the Dashboard does.

var TR = (typeof TR !== "undefined") ? TR : {};

TR.LMS_BASE = "https://lms.telkomuniversity.ac.id";
TR.LMS_HOST = "lms.telkomuniversity.ac.id";
TR.APP = "http://127.0.0.1:47321";
TR.DAYS_BACK = 30;      // overdue items still on the Timeline
TR.DAYS_AHEAD = 120;    // upcoming deadlines

TR.LoggedOut = class extends Error {};

TR.findSesskey = function (html) {
  const m = html.match(/"sesskey":"([A-Za-z0-9]+)"/);
  return m ? m[1] : null;
};

TR.moodleCall = async function (sesskey, methodname, args) {
  const url = `${TR.LMS_BASE}/lib/ajax/service.php?sesskey=${encodeURIComponent(sesskey)}&info=${methodname}`;
  const r = await fetch(url, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify([{ index: 0, methodname, args }]),
  });
  if (!r.ok) throw new Error(`LMS HTTP ${r.status}`);
  const res = (await r.json())[0];
  if (res.error) {
    const code = (res.exception && res.exception.errorcode) || "";
    if (code === "servicerequireslogin" || code === "invalidsesskey" || code === "requireloginerror") {
      throw new TR.LoggedOut("Not logged in to the LMS");
    }
    const err = new Error((res.exception && res.exception.message) || "LMS error");
    err.code = code;
    throw err;
  }
  return res.data;
};

// All Timeline events between (now - DAYS_BACK) and (now + DAYS_AHEAD).
TR.fetchTimeline = async function (sesskey) {
  const now = Math.floor(Date.now() / 1000);
  const from = now - TR.DAYS_BACK * 86400;
  const to = now + TR.DAYS_AHEAD * 86400;
  const events = [];
  let after = 0;
  let useSuspendedFlag = true;
  for (let page = 0; page < 20; page++) {
    const args = { limitnum: 50, timesortfrom: from, timesortto: to };
    if (after) args.aftereventid = after;
    if (useSuspendedFlag) args.limittononsuspendedevents = true;
    let data;
    try {
      data = await TR.moodleCall(sesskey, "core_calendar_get_action_events_by_timesort", args);
    } catch (e) {
      if (useSuspendedFlag && e.code === "invalidparameter") { useSuspendedFlag = false; page--; continue; }
      throw e;
    }
    const batch = data.events || [];
    for (const e of batch) {
      events.push({
        id: e.id,
        name: e.name,
        activityname: e.activityname || "",
        modulename: e.modulename || "",
        course: { fullname: (e.course && e.course.fullname) || "" },
        timesort: e.timesort,
        url: e.url || (e.action && e.action.url) || "",
        action: e.action ? e.action.name : "",
        overdue: !!e.overdue,
      });
    }
    if (batch.length < 50 || !data.lastid) break;
    after = data.lastid;
  }
  return { host: TR.LMS_HOST, from, to, fetched_at: now, events };
};

// Talk to the desktop app (only works from the extension, not web pages).
TR.app = async function (path, body) {
  const opts = { headers: { "X-Tugas-Client": "extension" } };
  if (body !== undefined) {
    opts.method = "POST";
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  const r = await fetch(TR.APP + path, opts);
  if (!r.ok) throw new Error(`App HTTP ${r.status}`);
  return r.json();
};
