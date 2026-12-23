const $ = id => document.getElementById(id);

function delta(sec) {
  const s = Math.abs(Math.floor(sec));
  const d = Math.floor(s / 86400), h = Math.floor(s % 86400 / 3600), m = Math.floor(s % 3600 / 60);
  return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${Math.max(m, 1)}m`;
}

function countdown(due) {
  const sec = (new Date(due).getTime() - Date.now()) / 1000;
  return sec >= 0 ? `${delta(sec)} left` : `overdue ${delta(sec)}`;
}

function fmtDue(due) {
  const d = new Date(due), now = new Date();
  const days = Math.round((new Date(d.toDateString()) - new Date(now.toDateString())) / 86400000);
  const t = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
  if (days === 0) return `Today ${t}`;
  if (days === 1) return `Tomorrow ${t}`;
  if (days === -1) return `Yesterday ${t}`;
  if (days > 1 && days < 7) return `${d.toLocaleDateString("en-GB", { weekday: "short" })} ${t}`;
  return `${d.toLocaleDateString("en-GB", { day: "2-digit", month: "short" })} ${t}`;
}

function ago(ms) {
  if (!ms) return "never";
  const s = (Date.now() - ms) / 1000;
  return s < 60 ? "just now" : `${delta(s)} ago`;
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function renderItem(t) {
  const it = el("div", "item" + (t.done ? " done" : ""));
  it.style.setProperty("--c", t.color);
  const check = el("div", "check");
  check.title = t.done ? "Mark not done" : "Mark done";
  check.onclick = async () => {
    await TR.app(`/tasks/${t.id}/toggle`, {});
    setTimeout(load, 250);
  };
  const body = el("div", "body");
  body.append(el("div", "t", t.title));
  if (t.course) body.append(el("div", "c", (t.lms ? "LMS · " : "") + t.course));
  const label = { lms: "Submitted on LMS", lms_closed: "Closed on LMS" }[t.done_by] || "Done";
  body.append(el("div", "d", t.done ? label : `${fmtDue(t.due)}  ·  ${countdown(t.due)}`));
  it.append(check, body);
  if (t.link) {
    const a = el("a", "open", "↗");
    a.href = t.link;
    a.title = "Open in LMS";
    a.onclick = e => { e.preventDefault(); chrome.tabs.create({ url: t.link }); };
    it.append(a);
  }
  return it;
}

async function load() {
  const st = (await chrome.storage.local.get("state")).state || {};
  const status = $("status");
  status.className = "status";
  $("synced").textContent = `LMS synced ${ago(st.lastSync)}`;

  let data;
  try {
    data = await TR.app("/tasks");
  } catch (_) {
    status.className = "status err";
    status.textContent = "Tugas Reminder isn't running on your PC. Start it, then reopen this.";
    $("list").replaceChildren(el("div", "empty", "No connection to the desktop app."));
    $("show").disabled = true;
    return;
  }

  if (st.lms === "logged-out") {
    status.className = "status warn";
    status.innerHTML = 'Log in to the LMS so I can sync. <a href="#" id="login">Open LMS</a>';
    $("login").onclick = e => { e.preventDefault(); chrome.tabs.create({ url: TR.LMS_BASE + "/my/" }); };
  } else if (st.lms === "error") {
    status.className = "status err";
    status.textContent = `LMS sync failed: ${st.lmsError || "unknown error"}`;
  } else {
    status.textContent = "Connected ✓  After you submit on the LMS, the app asks to tick it off.";
  }

  const pending = data.tasks.filter(t => !t.done);
  const done = data.tasks.filter(t => t.done);
  const count = $("count");
  count.textContent = pending.length;
  count.classList.toggle("red", pending.some(t => new Date(t.due) < new Date()));

  const list = $("list");
  list.replaceChildren();
  if (!pending.length) list.append(el("div", "empty", "All caught up ✓"));
  pending.forEach(t => list.append(renderItem(t)));
  if (done.length) {
    list.append(el("div", "section", "RECENTLY DONE"));
    done.forEach(t => list.append(renderItem(t)));
  }
  chrome.runtime.sendMessage({ type: "refreshBadge" });
}

$("sync").onclick = async () => {
  const b = $("sync");
  b.disabled = true;
  b.textContent = "Syncing…";
  await chrome.runtime.sendMessage({ type: "syncNow" });
  setTimeout(async () => { await load(); b.disabled = false; b.textContent = "↻ Sync"; }, 400);
};
$("show").onclick = () => TR.app("/show", {}).then(() => window.close());
$("openLms").onclick = e => { e.preventDefault(); chrome.tabs.create({ url: TR.LMS_BASE + "/my/" }); };

load();
