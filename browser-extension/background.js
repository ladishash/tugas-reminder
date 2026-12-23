importScripts("moodle.js");

const SYNC_MINUTES = 15;
const PAGE_THROTTLE_MS = 20 * 1000;

async function setState(patch) {
  const cur = (await chrome.storage.local.get("state")).state || {};
  const next = { ...cur, ...patch };
  await chrome.storage.local.set({ state: next });
  return next;
}

// Background sync: uses your browser's LMS login (no password stored).
async function backgroundSync() {
  try {
    const r = await fetch(`${TR.LMS_BASE}/my/`, { credentials: "include" });
    if (r.url.includes("/login/")) throw new TR.LoggedOut("Not logged in to the LMS");
    const sesskey = TR.findSesskey(await r.text());
    if (!sesskey) throw new TR.LoggedOut("Not logged in to the LMS");
    const snap = await TR.fetchTimeline(sesskey);
    return await deliver(snap);
  } catch (e) {
    return await failed(String(e.message || e), e instanceof TR.LoggedOut);
  }
}

async function deliver(snap) {
  await setState({ lastFetch: Date.now(), lms: "ok", lmsError: null, count: snap.events.length });
  try {
    await TR.app("/lms/timeline", snap);
    await setState({ app: "ok", lastSync: Date.now() });
  } catch (e) {
    await setState({ app: "offline" });
  }
  await updateBadge();
  return (await chrome.storage.local.get("state")).state;
}

async function failed(msg, loggedOut) {
  await setState({ lms: loggedOut ? "logged-out" : "error", lmsError: msg });
  try { await TR.app("/lms/status", { state: loggedOut ? "logged-out" : "error" }); } catch (_) {}
  await updateBadge();
  return (await chrome.storage.local.get("state")).state;
}

// Badge: number of tugas due within 24h (or overdue); "!" if logged out.
async function updateBadge() {
  const st = (await chrome.storage.local.get("state")).state || {};
  try {
    const data = await TR.app("/tasks");
    const now = Date.now();
    const urgent = data.tasks.filter(t => !t.done && new Date(t.due).getTime() - now < 86400000);
    const overdue = urgent.some(t => new Date(t.due).getTime() < now);
    await chrome.action.setBadgeText({ text: urgent.length ? String(urgent.length) : "" });
    await chrome.action.setBadgeBackgroundColor({ color: overdue ? "#ff5c5c" : "#ff9f43" });
    await setState({ app: "ok" });
  } catch (_) {
    await chrome.action.setBadgeText({ text: "" });
    await setState({ app: "offline" });
  }
  if (st.lms === "logged-out") {
    await chrome.action.setBadgeText({ text: "!" });
    await chrome.action.setBadgeBackgroundColor({ color: "#8b7bff" });
  }
}

function schedule() {
  chrome.alarms.create("sync", { periodInMinutes: SYNC_MINUTES, delayInMinutes: 0.1 });
  chrome.alarms.create("badge", { periodInMinutes: 5 });
}

chrome.runtime.onInstalled.addListener(schedule);
chrome.runtime.onStartup.addListener(schedule);
chrome.alarms.onAlarm.addListener(a => {
  if (a.name === "sync") backgroundSync();
  if (a.name === "badge") updateBadge();
});

chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
  (async () => {
    if (msg.type === "shouldSync") {
      const st = (await chrome.storage.local.get("state")).state || {};
      const ok = msg.force || !st.lastFetch || Date.now() - st.lastFetch > PAGE_THROTTLE_MS;
      if (ok) await setState({ lastFetch: Date.now() });
      reply(ok);
    } else if (msg.type === "snapshot") {
      reply(await deliver(msg.snap));
    } else if (msg.type === "syncError") {
      reply(await failed(msg.error, msg.loggedOut));
    } else if (msg.type === "syncNow") {
      reply(await backgroundSync());
    } else if (msg.type === "refreshBadge") {
      await updateBadge();
      reply(true);
    } else {
      reply(null);
    }
  })();
  return true; // async reply
});
