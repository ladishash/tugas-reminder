//! Everything that changes your task list. No windows or network here, so all
//! of it can be tested.

use std::collections::{HashMap, HashSet};

use chrono::{Duration, NaiveDateTime};
use serde_json::{Value, json};

use crate::lms;
use crate::store::{Data, Task};
use crate::timefmt::{self, countdown, from_unix, iso_min, iso_sec, parse_iso, thresholds_hit};

pub struct TaskInput {
    pub title: String,
    pub course: String,
    pub due: String,
    pub notes: String,
}

fn new_task(now: NaiveDateTime) -> Task {
    Task { id: uuid::Uuid::new_v4().simple().to_string(), created: iso_sec(now), ..Default::default() }
}

pub fn find<'a>(d: &'a Data, id: &str) -> Option<&'a Task> {
    d.tasks.iter().find(|t| t.id == id)
}

fn find_mut<'a>(d: &'a mut Data, id: &str) -> Option<&'a mut Task> {
    d.tasks.iter_mut().find(|t| t.id == id)
}

/// Adds a task, or changes the one with this id.
pub fn save_task(d: &mut Data, id: Option<&str>, p: TaskInput, now: NaiveDateTime) -> Result<(), String> {
    let title = p.title.trim();
    if title.is_empty() {
        return Err("Give the tugas a name first.".into());
    }
    let due = parse_iso(&p.due).ok_or("That deadline isn't a valid date.")?;
    let t = match id {
        Some(id) => find_mut(d, id).ok_or("That tugas was removed in the meantime.")?,
        None => {
            d.tasks.push(new_task(now));
            d.tasks.last_mut().unwrap()
        }
    };
    t.title = title.to_owned();
    t.course = p.course.trim().to_owned();
    t.notes = p.notes.trim().to_owned();
    let due_iso = iso_min(due);
    if t.due != due_iso {
        t.due = due_iso;
        t.notified = thresholds_hit(due, now); // no alerts for moments already past
        t.snooze_until = None;
    }
    Ok(())
}

/// What's needed to take back the last tick or deletion.
#[derive(Clone, Debug)]
pub struct Undo {
    pub label: String,
    before: Vec<Task>,
    forgot: Vec<String>,
}

pub fn set_done(d: &mut Data, id: &str, done: bool, now: NaiveDateTime) -> Option<Undo> {
    let t = find_mut(d, id).filter(|t| t.done != done)?;
    let before = vec![t.clone()];
    t.done = done;
    t.snooze_until = None;
    if done {
        t.done_at = Some(iso_min(now));
        // Off the Timeline and you say it's done: submitted.
        t.done_by = Some(if t.lms_gone { "lms" } else { "you" }.into());
    } else {
        if t.done_by_lms() {
            t.lms_no_auto = true; // you overrode the LMS: respect it
        }
        t.done_at = None;
        t.done_by = None;
    }
    let what = if done { "Done" } else { "Not done" };
    Some(Undo { label: format!("{what}: {}", t.title), before, forgot: vec![] })
}

fn remove(d: &mut Data, gone: impl Fn(&Task) -> bool) -> (Vec<Task>, Vec<String>) {
    let (out, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut d.tasks).into_iter().partition(|t| gone(t));
    d.tasks = keep;
    let mut forgot = Vec::new();
    for uid in out.iter().filter_map(|t| t.lms_uid.as_ref()) {
        if !d.lms_ignored.contains(uid) {
            d.lms_ignored.push(uid.clone()); // don't add it again on the next sync
            forgot.push(uid.clone());
        }
    }
    let extra = d.lms_ignored.len().saturating_sub(500);
    d.lms_ignored.drain(..extra);
    (out, forgot)
}

pub fn delete(d: &mut Data, id: &str) -> Option<Undo> {
    let (before, forgot) = remove(d, |t| t.id == id);
    Some(Undo { label: format!("Deleted: {}", before.first()?.title), before, forgot })
}

pub fn clear_completed(d: &mut Data) -> Option<Undo> {
    let (before, forgot) = remove(d, |t| t.done);
    (!before.is_empty()).then(|| Undo { label: format!("Cleared {} completed", before.len()), before, forgot })
}

pub fn undo(d: &mut Data, u: Undo) {
    d.lms_ignored.retain(|uid| !u.forgot.contains(uid));
    for old in u.before {
        match find_mut(d, &old.id) {
            // Only the tick: a sync may have changed the rest since then.
            Some(t) => {
                t.done = old.done;
                t.done_at = old.done_at;
                t.done_by = old.done_by;
                t.lms_no_auto = old.lms_no_auto;
            }
            None => d.tasks.push(old),
        }
    }
}

pub fn pending(d: &Data) -> Vec<&Task> {
    let mut v: Vec<_> = d.tasks.iter().filter(|t| !t.done).collect();
    v.sort_by_key(|t| t.due_at());
    v
}

/// Your courses, the most recently used first.
pub fn known_courses(d: &Data) -> Vec<String> {
    let mut tasks: Vec<_> = d.tasks.iter().collect();
    tasks.sort_by(|a, b| b.created.cmp(&a.created));
    let mut seen = HashSet::new();
    tasks
        .iter()
        .map(|t| t.course.trim())
        .filter(|c| !c.is_empty() && seen.insert(c.to_lowercase()))
        .map(str::to_owned)
        .collect()
}

// ------------------------------------------------------------- reminders

#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub course: String,
    pub due: NaiveDateTime,
}

impl Reminder {
    fn of(t: &Task) -> Self {
        Reminder { id: t.id.clone(), title: t.title.clone(), course: t.course.clone(), due: t.due_at() }
    }
}

/// Tasks you should be reminded of now. They stay on this list until
/// `mark_reminded`, so a reminder that couldn't be shown is tried again.
pub fn due_reminders(d: &Data, now: NaiveDateTime) -> Vec<Reminder> {
    let mut v: Vec<_> = pending(d)
        .into_iter()
        .filter(|t| {
            // A snooze adds a reminder. It never holds back the fixed ones.
            let new = thresholds_hit(t.due_at(), now).iter().any(|k| !t.notified.contains(k));
            new || snooze_over(t, now)
        })
        .map(Reminder::of)
        .collect();
    v.sort_by_key(|r| r.due);
    v
}

fn snooze_over(t: &Task, now: NaiveDateTime) -> bool {
    t.snooze_until.as_deref().and_then(parse_iso).is_some_and(|until| until <= now)
}

pub fn mark_reminded(d: &mut Data, ids: &[String], now: NaiveDateTime) {
    for t in d.tasks.iter_mut().filter(|t| ids.contains(&t.id)) {
        for k in thresholds_hit(t.due_at(), now) {
            if !t.notified.contains(&k) {
                t.notified.push(k);
            }
        }
        if snooze_over(t, now) {
            t.snooze_until = None;
        }
    }
}

pub fn snooze(d: &mut Data, id: &str, until: NaiveDateTime) -> bool {
    match find_mut(d, id).filter(|t| !t.done) {
        Some(t) => {
            t.snooze_until = Some(iso_sec(until));
            true
        }
        None => false,
    }
}

// ------------------------------------------------------------------- LMS

/// (title, countdown) of tasks a sync added or changed.
pub type Lines = Vec<(String, String)>;

fn line(t: &Task, now: NaiveDateTime) -> (String, String) {
    (t.title.clone(), countdown(t.due_at(), now))
}

/// Follow a moved deadline, unless you changed it yourself.
fn follow_due(t: &mut Task, due: NaiveDateTime, now: NaiveDateTime) -> bool {
    let due_iso = iso_min(due);
    let moved = t.lms_due.as_deref() == Some(&t.due) && t.due != due_iso;
    if moved {
        // Less time than you thought: the reminders start over, so you hear about it.
        t.notified = if due < t.due_at() { vec![] } else { thresholds_hit(due, now) };
        t.due = due_iso.clone();
        t.snooze_until = None;
    }
    t.lms_due = Some(due_iso);
    moved
}

fn by_event(d: &Data) -> HashMap<String, usize> {
    let key = |t: &Task| t.lms_uid.as_deref().map(|u| lms::event_key(u).to_owned());
    d.tasks.iter().enumerate().filter_map(|(i, t)| Some((key(t)?, i))).collect()
}

fn ignored_events(d: &Data) -> HashSet<String> {
    d.lms_ignored.iter().map(|u| lms::event_key(u).to_owned()).collect()
}

pub struct CalendarResult {
    pub added: Lines,
    pub updated: usize,
    pub upcoming: usize,
}

/// Adds and updates tasks from the calendar link.
pub fn apply_calendar(d: &mut Data, items: &[lms::Item], now: NaiveDateTime) -> CalendarResult {
    let mut known = by_event(d);
    let ignored = ignored_events(d);
    let mut r = CalendarResult { added: vec![], updated: 0, upcoming: items.iter().filter(|i| i.due >= now).count() };
    for it in items {
        let key = lms::event_key(&it.uid);
        if let Some(&i) = known.get(key) {
            let t = &mut d.tasks[i];
            let mut changed = follow_due(t, it.due, now);
            if t.lms_title.as_deref() == Some(&t.title) && t.title != it.title {
                t.title = it.title.clone();
                changed = true;
            }
            t.lms_title = Some(it.title.clone());
            t.lms_activity = it.activity;
            r.updated += changed as usize;
        } else if !ignored.contains(key) && it.due >= now {
            let mut t = new_task(now);
            t.title = it.title.clone();
            t.course = it.course.clone();
            t.notes = it.notes.clone();
            t.due = iso_min(it.due);
            t.notified = thresholds_hit(it.due, now);
            t.lms_uid = Some(it.uid.clone());
            t.lms_due = Some(t.due.clone());
            t.lms_title = Some(it.title.clone());
            t.lms_activity = it.activity;
            r.added.push(line(&t, now));
            known.insert(key.to_owned(), d.tasks.len());
            d.tasks.push(t);
        }
    }
    r
}

#[derive(Default)]
pub struct TimelineResult {
    pub added: Lines,
    /// Left the Timeline before the deadline: ask if it's submitted.
    pub gone: Vec<Reminder>,
    pub reopened: Vec<String>,
}

fn int(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str()?.trim().parse().ok())
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("").trim()
}

/// Only real web links, because clicking one opens it.
fn web_link(v: &Value) -> Option<String> {
    let s = text(v);
    (s.starts_with("https://") || s.starts_with("http://")).then(|| s.to_owned())
}

/// Snapshot of the LMS Timeline from the browser extension. The Timeline only
/// lists things you still have to do, so an LMS tugas that drops off it after its
/// deadline has closed. Before the deadline it may have been submitted, but also
/// just opened, marked as done or deleted there: that one stays, and you're asked.
pub fn apply_timeline(d: &mut Data, snap: &Value, now: NaiveDateTime) -> Result<TimelineResult, String> {
    let moment = |k: &str| int(&snap[k]).and_then(from_unix).ok_or(format!("timeline: no valid \"{k}\""));
    let (from, to) = (moment("from")?, moment("to")?);
    let host = Some(text(&snap["host"])).filter(|h| !h.is_empty()).unwrap_or(lms::HOST);
    let events = snap["events"].as_array().ok_or("timeline: no events")?;

    let mut known = by_event(d);
    let ignored = ignored_events(d);
    let before = d.tasks.len();
    let mut on_timeline = HashSet::new();
    let mut r = TimelineResult::default();

    // Without its number we can't tell which task an event is, so then nothing
    // may be marked as closed based on this list.
    let ids: Option<Vec<i64>> = events.iter().map(|e| int(&e["id"])).collect();
    for (e, eid) in events.iter().zip(ids.ok_or("timeline: an event has no id")?) {
        let eid = eid.to_string();
        let due = int(&e["timesort"]).and_then(from_unix);
        let first_time = on_timeline.insert(eid.clone());
        let Some(due) = due.filter(|_| first_time) else { continue };

        if let Some(&i) = known.get(&eid) {
            let t = &mut d.tasks[i];
            t.lms_seen = true;
            t.lms_gone = false;
            if let Some(url) = web_link(&e["url"]) {
                t.lms_link = Some(url);
            }
            if t.done && t.done_by_lms() {
                // Back on the Timeline, e.g. the submission was reverted.
                t.done = false;
                t.done_at = None;
                t.done_by = None;
                r.reopened.push(t.title.clone());
            }
            follow_due(t, due, now);
        } else if !ignored.contains(&eid) {
            // Still on the Timeline = still to do, even if it's overdue.
            let mut title = text(&e["activityname"]).to_owned();
            if title.is_empty() {
                title = lms::strip_suffix(text(&e["name"]));
            }
            if title.is_empty() {
                title = "LMS activity".into();
            }
            let mut t = new_task(now);
            t.course = match &e["course"] {
                Value::Object(c) => c.get("fullname").map(text).unwrap_or("").to_owned(),
                c => text(c).to_owned(),
            };
            t.due = iso_min(due);
            t.notified = thresholds_hit(due, now);
            t.lms_uid = Some(format!("{eid}@{host}"));
            t.lms_due = Some(t.due.clone());
            t.lms_title = Some(title.clone());
            t.title = title;
            t.lms_seen = true;
            t.lms_activity = true;
            t.lms_link = web_link(&e["url"]);
            r.added.push(line(&t, now));
            known.insert(eid, d.tasks.len());
            d.tasks.push(t);
        }
    }

    for t in &mut d.tasks[..before] {
        let Some(uid) = t.lms_uid.as_deref() else { continue };
        if t.done || t.lms_no_auto || on_timeline.contains(lms::event_key(uid)) {
            continue;
        }
        let lms_due = t.lms_due.as_deref().and_then(parse_iso).unwrap_or_else(|| t.due_at());
        // Skip what the extension didn't look at, and what a Timeline never lists.
        if lms_due < from || lms_due > to || !(t.lms_seen || t.lms_activity) {
            continue;
        }
        if lms_due > now {
            if !std::mem::replace(&mut t.lms_gone, true) {
                r.gone.push(Reminder::of(t));
            }
            continue;
        }
        t.done = true;
        t.done_at = Some(iso_min(now));
        t.done_by = Some("lms_closed".into());
        t.snooze_until = None;
    }
    Ok(r)
}

pub fn link(t: &Task) -> Option<String> {
    if let Some(l) = t.lms_link.as_ref().filter(|l| l.starts_with("http")) {
        return Some(l.clone());
    }
    t.lms_uid.as_ref()?;
    let due = t.lms_due.as_deref().and_then(parse_iso).unwrap_or_else(|| t.due_at());
    Some(format!("https://{}/calendar/view.php?view=day&time={}", lms::HOST, timefmt::to_unix(due)))
}

/// The list for the browser extension: what's open, and what you finished in
/// the last few days.
pub fn api_tasks(d: &Data, now: NaiveDateTime) -> Vec<Value> {
    let recent = |t: &&Task| {
        !t.done || t.done_at.as_deref().and_then(parse_iso).is_some_and(|at| now - at < Duration::days(3))
    };
    let mut v: Vec<&Task> = d.tasks.iter().filter(recent).collect();
    v.sort_by_key(|t| (t.done, t.due_at()));
    v.into_iter()
        .map(|t| {
            let color = if t.done { timefmt::DONE } else { timefmt::urgency_color(t.due_at(), now) };
            json!({"id": t.id, "title": t.title, "course": t.course, "due": t.due, "done": t.done,
                   "done_by": t.done_by, "link": link(t), "lms": t.lms_uid.is_some(), "color": color})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timefmt::to_unix;

    fn t(s: &str) -> NaiveDateTime {
        parse_iso(s).unwrap()
    }
    fn now() -> NaiveDateTime {
        t("2026-12-23T12:00")
    }
    fn input(title: &str, due: &str) -> TaskInput {
        TaskInput { title: title.into(), course: " Kalkulus I ".into(), due: due.into(), notes: String::new() }
    }
    fn with(title: &str, due: &str) -> (Data, String) {
        let mut d = Data::default();
        save_task(&mut d, None, input(title, due), now()).unwrap();
        let id = d.tasks[0].id.clone();
        (d, id)
    }
    fn snap(events: Value) -> Value {
        json!({"from": to_unix(t("2026-11-23T12:00")), "to": to_unix(t("2027-04-22T12:00")), "events": events})
    }
    fn event(id: i64, name: &str, due: &str) -> Value {
        json!({"id": id, "activityname": name, "name": "x is due", "timesort": to_unix(t(due)),
               "course": {"fullname": "Fisika"}, "url": "https://lms.telkomuniversity.ac.id/mod/1"})
    }
    fn item(uid: &str, title: &str, due: &str) -> lms::Item {
        lms::Item { uid: uid.into(), title: title.into(), course: "F".into(), due: t(due), notes: "".into(), activity: true }
    }

    #[test]
    fn adds_and_edits() {
        let (mut d, id) = with(" Tugas ", "2026-12-24T10:00");
        assert_eq!((d.tasks[0].title.as_str(), d.tasks[0].course.as_str()), ("Tugas", "Kalkulus I"));
        assert_eq!(id.len(), 32);
        assert_eq!(d.tasks[0].notified, ["3d", "1d"]);
        save_task(&mut d, Some(&id), input("Tugas 2", "2026-12-30T10:00"), now()).unwrap();
        assert!(d.tasks.len() == 1 && d.tasks[0].notified.is_empty());
        assert!(save_task(&mut d, None, input("  ", "2026-12-30T10:00"), now()).is_err());
        assert!(save_task(&mut d, None, input("x", "besok"), now()).is_err());
        assert!(save_task(&mut d, Some("gone"), input("x", "2026-12-30T10:00"), now()).is_err());
        assert_eq!(d.tasks.len(), 1);
    }

    #[test]
    fn a_reminder_repeats_until_it_was_shown() {
        let (mut d, id) = with("Quiz", "2026-12-27T12:00");
        assert!(due_reminders(&d, now()).is_empty());
        let later = t("2026-12-24T12:00");
        assert_eq!(due_reminders(&d, later).len(), 1);
        assert_eq!(due_reminders(&d, later).len(), 1); // not shown yet: still there
        mark_reminded(&mut d, std::slice::from_ref(&id), later);
        assert!(due_reminders(&d, later).is_empty());
        assert_eq!(due_reminders(&d, t("2026-12-27T12:00")).len(), 1);
        set_done(&mut d, &id, true, later);
        assert!(due_reminders(&d, t("2026-12-27T12:00")).is_empty());
    }

    #[test]
    fn snoozing() {
        let (mut d, id) = with("Quiz", "2026-12-23T14:30");
        assert!(due_reminders(&d, now()).is_empty());
        assert!(snooze(&mut d, &id, t("2026-12-23T13:00")));
        assert!(due_reminders(&d, t("2026-12-23T12:59")).is_empty());
        assert_eq!(due_reminders(&d, t("2026-12-23T13:00")).len(), 1);
        mark_reminded(&mut d, std::slice::from_ref(&id), t("2026-12-23T13:00"));
        assert!(due_reminders(&d, t("2026-12-23T13:00")).is_empty());
        assert_eq!(due_reminders(&d, t("2026-12-23T13:30")).len(), 1); // the 1h one still comes
    }

    #[test]
    fn a_snooze_never_holds_back_the_fixed_reminders() {
        let (mut d, id) = with("Quiz", "2026-12-23T14:30");
        let ids = std::slice::from_ref(&id);
        assert!(snooze(&mut d, &id, t("2026-12-23T14:00")));
        assert_eq!(due_reminders(&d, t("2026-12-23T13:30")).len(), 1); // 1h
        mark_reminded(&mut d, ids, t("2026-12-23T13:30"));
        assert!(due_reminders(&d, t("2026-12-23T13:59")).is_empty());
        assert_eq!(due_reminders(&d, t("2026-12-23T14:00")).len(), 1); // the snoozed one still comes
        mark_reminded(&mut d, ids, t("2026-12-23T14:00"));
        assert!(snooze(&mut d, &id, t("2026-12-23T14:40")));
        assert_eq!(due_reminders(&d, t("2026-12-23T14:30")).len(), 1); // at the deadline, not after it
    }

    #[test]
    fn a_deadline_moved_earlier_reminds_you_again() {
        let mut d = Data::default();
        let moved_to = |d: &mut Data, due: &str| apply_calendar(d, &[item("7@h", "A", due)], now()).updated;
        moved_to(&mut d, "2026-12-30T12:00");
        assert_eq!(moved_to(&mut d, "2026-12-23T12:50"), 1);
        assert_eq!(due_reminders(&d, now()).len(), 1);
        let ids = [d.tasks[0].id.clone()];
        mark_reminded(&mut d, &ids, now());
        assert!(due_reminders(&d, now()).is_empty()); // once
        assert_eq!(moved_to(&mut d, "2026-12-25T12:00"), 1); // later: no extra reminder
        assert!(due_reminders(&d, now()).is_empty());

        let mut d = Data::default(); // the same through the extension
        apply_timeline(&mut d, &snap(json!([event(1, "A", "2026-12-30T12:00")])), now()).unwrap();
        apply_timeline(&mut d, &snap(json!([event(1, "A", "2026-12-23T12:50")])), now()).unwrap();
        assert_eq!(due_reminders(&d, now()).len(), 1);
    }

    #[test]
    fn undo_brings_back_ticks_and_deletions() {
        let mut d = Data::default();
        apply_calendar(&mut d, &[item("7@lms", "A", "2026-12-30T10:00")], now());
        let id = d.tasks[0].id.clone();
        let before = d.clone();
        let u = set_done(&mut d, &id, true, now()).unwrap();
        assert!(set_done(&mut d, &id, true, now()).is_none());
        undo(&mut d, u);
        assert_eq!(d, before);
        let u = delete(&mut d, &id).unwrap();
        assert_eq!(d.lms_ignored, ["7@lms"]);
        assert!(apply_calendar(&mut d, &[item("7@lms", "A", "2026-12-30T10:00")], now()).added.is_empty());
        undo(&mut d, u);
        assert_eq!(d, before);
        assert!(delete(&mut d, "nope").is_none() && clear_completed(&mut d).is_none());
    }

    #[test]
    fn calendar_follows_changes_but_keeps_your_edits() {
        let mut d = Data::default();
        let r = apply_calendar(
            &mut d,
            &[item("7@h", "A", "2026-12-30T10:00"), item("7@h", "A", "2026-12-30T10:00"), item("8@h", "Old", "2026-12-01T10:00")],
            now(),
        );
        assert_eq!((r.added.len(), r.upcoming, d.tasks.len()), (1, 2, 1));
        let r = apply_calendar(&mut d, &[item("7@h", "A2", "2026-12-31T10:00")], now());
        assert_eq!((r.updated, d.tasks[0].due.as_str(), d.tasks[0].title.as_str()), (1, "2026-12-31T10:00", "A2"));
        let id = d.tasks[0].id.clone();
        save_task(&mut d, Some(&id), input("Mine", "2026-12-29T10:00"), now()).unwrap();
        let r = apply_calendar(&mut d, &[item("7@h", "A3", "2027-01-02T10:00")], now());
        assert_eq!((r.updated, d.tasks[0].due.as_str(), d.tasks[0].title.as_str()), (0, "2026-12-29T10:00", "Mine"));
    }

    #[test]
    fn timeline_adds_asks_and_reopens() {
        let mut d = Data::default();
        apply_calendar(&mut d, &[item("1@lms.telkomuniversity.ac.id", "A", "2026-12-30T10:00")], now());
        let both = snap(json!([event(1, "A", "2026-12-30T10:00"), event(2, "B", "2026-12-20T10:00")]));
        let r = apply_timeline(&mut d, &both, now()).unwrap();
        assert_eq!((r.added.len(), d.tasks.len()), (1, 2)); // 1 was known from the calendar
        assert_eq!(d.tasks[1].course, "Fisika");

        let r = apply_timeline(&mut d, &snap(json!([])), now()).unwrap();
        assert_eq!(r.gone.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["A"]);
        assert!(!d.tasks[0].done); // it may not be submitted at all
        assert_eq!(due_reminders(&d, t("2026-12-27T10:00")).len(), 1); // so the reminders go on
        assert_eq!(d.tasks[1].done_by.as_deref(), Some("lms_closed"));
        assert!(apply_timeline(&mut d, &snap(json!([])), now()).unwrap().gone.is_empty()); // asked once

        let id = d.tasks[0].id.clone();
        set_done(&mut d, &id, true, now()); // you say it's submitted
        assert_eq!(d.tasks[0].done_by.as_deref(), Some("lms"));
        let r = apply_timeline(&mut d, &both, now()).unwrap();
        assert_eq!(r.reopened, ["A", "B"]);
        assert!(!d.tasks[0].lms_gone);

        // Never answered: it closes when the deadline has passed.
        apply_timeline(&mut d, &snap(json!([])), now()).unwrap();
        apply_timeline(&mut d, &snap(json!([])), t("2026-12-30T10:01")).unwrap();
        assert_eq!(d.tasks[0].done_by.as_deref(), Some("lms_closed"));
        set_done(&mut d, &id, false, now()); // you say it isn't done
        apply_timeline(&mut d, &snap(json!([])), t("2026-12-30T10:02")).unwrap();
        assert!(!d.tasks[0].done);
    }

    #[test]
    fn a_broken_timeline_never_marks_things_submitted() {
        let mut d = Data::default();
        apply_timeline(&mut d, &snap(json!([event(1, "A", "2026-12-30T10:00")])), now()).unwrap();
        let before = d.clone();
        assert!(apply_timeline(&mut d, &json!({"events": []}), now()).is_err());
        assert!(apply_timeline(&mut d, &snap(json!([event(1, "A", "2027-01-05T10:00"), {"name": "?"}])), now()).is_err());
        assert_eq!(d, before);
        apply_timeline(&mut d, &snap(json!([{"id": "1", "timesort": null}])), now()).unwrap();
        assert!(!d.tasks[0].done);
        // Your own tasks and deadlines outside the window are left alone.
        save_task(&mut d, None, input("Mine", "2026-12-30T10:00"), now()).unwrap();
        d.tasks[0].lms_due = Some("2027-08-01T10:00".into());
        apply_timeline(&mut d, &snap(json!([])), now()).unwrap();
        assert!(d.tasks.iter().all(|t| !t.done));
    }

    #[test]
    fn only_opens_web_links() {
        let mut d = Data::default();
        let mut e = event(1, "A", "2026-12-30T10:00");
        e["url"] = json!("file:///C:/Windows/System32/calc.exe");
        apply_timeline(&mut d, &snap(json!([e])), now()).unwrap();
        assert!(link(&d.tasks[0]).unwrap().starts_with("https://lms.telkomuniversity.ac.id/calendar/"));
    }

    #[test]
    fn list_for_the_extension() {
        let (mut d, id) = with("A", "2026-12-23T18:00");
        save_task(&mut d, None, input("B", "2026-12-23T11:00"), now()).unwrap();
        set_done(&mut d, &id, true, now());
        let v = api_tasks(&d, now());
        assert_eq!((v[0]["title"].as_str(), v[1]["title"].as_str()), (Some("B"), Some("A")));
        assert_eq!(v[0]["color"], timefmt::OVERDUE);
        assert_eq!(api_tasks(&d, t("2026-12-27T12:00")).len(), 1);
    }
}
