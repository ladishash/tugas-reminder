// Runs on LMS pages. Uses this tab's login to read the Timeline, so syncing
// always works while you're on the LMS - including right after you submit.
(async () => {
  const sesskey = TR.findSesskey(document.documentElement.innerHTML);
  if (!sesskey) return; // login page / not logged in

  // Pages you land on after submitting -> always sync right away.
  const afterSubmit = /\/mod\/(assign\/view|quiz\/(review|summary|view))\.php/.test(location.pathname);
  let go;
  try {
    go = await chrome.runtime.sendMessage({ type: "shouldSync", force: afterSubmit });
  } catch (_) {
    return; // extension reloaded; ignore
  }
  if (!go) return;

  try {
    const snap = await TR.fetchTimeline(sesskey);
    chrome.runtime.sendMessage({ type: "snapshot", snap, from: "page" });
  } catch (e) {
    chrome.runtime.sendMessage({ type: "syncError", error: String(e.message || e), loggedOut: e instanceof TR.LoggedOut });
  }
})();
