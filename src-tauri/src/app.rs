//! The app itself. All of it runs on one thread (the "logic thread"): the
//! widget, the tray and the browser extension hand work to it, so nothing races.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, WebviewWindow};

use crate::notify::{self, Note, task_line};
use crate::ops::{self, Reminder, TaskInput, Undo};
use crate::store::{Data, Store};
use crate::timefmt::{self, countdown, fmt_due, iso_sec};
use crate::tray::Tray;
use crate::win32::{self, Active, Monitor};
use crate::{autostart, lms, log};

const WIDTH: f64 = 360.0; // CSS px
const MARGIN: i32 = 24;
/// Off-screen, so it's out of your way but still in Alt-Tab and on the taskbar.
const PARKED: (i32, i32) = (-32000, -32000);
pub const MODES: [&str; 4] = ["focus", "maximized", "fullscreen", "off"];

type Job = Box<dyn FnOnce(&mut App) + Send>;

/// Gives work to the logic thread.
#[derive(Clone)]
pub struct Handle(mpsc::Sender<Job>);

impl Handle {
    pub fn new() -> (Self, mpsc::Receiver<Job>) {
        let (tx, rx) = mpsc::channel();
        (Handle(tx), rx)
    }

    pub fn send(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        let _ = self.0.send(Box::new(f));
    }

    /// Runs it there and waits for the answer.
    pub fn call<R: Send + 'static>(&self, f: impl FnOnce(&mut App) -> R + Send + 'static) -> Result<R, String> {
        let (tx, rx) = mpsc::channel();
        self.send(move |a| {
            let _ = tx.send(f(a));
        });
        rx.recv_timeout(Duration::from_secs(60)).map_err(|_| "Something went wrong. See error.log.".into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Timer {
    Tray,
    EnsureShown,
    Summary,
    Reminders,
    Lms,
    Monitor,
    DecideActivation,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Main,
    Second,
    Parked,
}

pub struct Paths {
    pub exe: PathBuf,
    pub data_dir: PathBuf,
    /// False for test runs: they leave the sign-in task and shortcuts alone.
    pub installed: bool,
}

pub struct App {
    data: Data,
    store: Store,
    paths: Paths,
    handle: Handle,
    app: AppHandle,
    win: WebviewWindow,
    hwnd: isize,
    tray: Option<Tray>,
    timers: Vec<(Instant, Timer)>,

    visible: bool,
    shown: bool,
    content_h: f64, // CSS px, reported by the page
    min_h: f64,     // more while a dialog or menu is open
    size: (i32, i32),
    /// Where we last put the widget.
    pos: Option<(i32, i32)>,
    /// (before, after) growing for a dialog moved it up.
    pushed: Option<((i32, i32), (i32, i32))>,
    our_move_until: Instant,
    dragged_at: Option<Instant>,

    spot: Option<Spot>,
    was_own: bool,
    activated_at: Instant,
    last_click: Option<Instant>,
    /// Stay put until this window is no longer the active one.
    hold: Option<isize>,
    relocated: bool,
    streak: u32,
    /// Busy windows you deliberately dropped the widget on.
    ignored: HashSet<isize>,

    autostart: bool,
    syncing: bool,
    summary_done: bool,
    notify_failing: bool,
    save_error: Option<String>,
    undo: Option<Undo>,
    undo_id: u64,
}

impl App {
    pub fn new(data: Data, store: Store, paths: Paths, handle: Handle, win: WebviewWindow, hwnd: isize) -> Self {
        let now = Instant::now();
        App {
            data,
            store,
            paths,
            handle,
            app: tauri::Manager::app_handle(&win).clone(),
            win,
            hwnd,
            tray: None,
            timers: Vec::new(),
            visible: true,
            shown: false,
            content_h: 420.0,
            min_h: 0.0,
            size: (0, 0),
            pos: None,
            pushed: None,
            our_move_until: now,
            dragged_at: None,
            spot: None,
            was_own: false,
            activated_at: now,
            last_click: None,
            hold: None,
            relocated: false,
            streak: 0,
            ignored: HashSet::new(),
            autostart: false,
            syncing: false,
            summary_done: false,
            notify_failing: false,
            save_error: None,
            undo: None,
            undo_id: 0,
        }
    }

    pub fn run(mut self, jobs: mpsc::Receiver<Job>) {
        self.after(0.5, Timer::Tray);
        self.after(4.0, Timer::EnsureShown); // in case the page is slow
        self.after(5.0, Timer::Summary);
        self.after(6.0, Timer::Lms);
        self.after(1.0, Timer::Monitor);
        self.after(30.0, Timer::Reminders);
        self.init_autostart();
        loop {
            let now = Instant::now();
            while let Some(i) = self.timers.iter().position(|(at, _)| *at <= now) {
                let (_, t) = self.timers.swap_remove(i);
                self.guarded(|a| a.on_timer(t));
            }
            let next = self.timers.iter().map(|(at, _)| *at).min().unwrap_or(now + Duration::from_secs(1));
            match jobs.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(job) => self.guarded(job),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// One mistake must not stop the reminders (the panic itself is logged).
    fn guarded(&mut self, f: impl FnOnce(&mut App)) {
        let _ = catch_unwind(AssertUnwindSafe(|| f(self)));
    }

    fn after(&mut self, seconds: f64, t: Timer) {
        self.timers.retain(|(_, other)| *other != t);
        self.timers.push((Instant::now() + Duration::from_secs_f64(seconds), t));
    }

    fn on_timer(&mut self, t: Timer) {
        match t {
            Timer::Tray => self.start_tray(),
            Timer::EnsureShown => self.first_show(),
            Timer::Summary => self.startup_summary(),
            Timer::Reminders => {
                self.after(30.0, Timer::Reminders); // first, so it always repeats
                self.check_reminders();
                self.refresh_tray();
            }
            Timer::Lms => {
                self.after(lms::SYNC_EVERY.as_secs_f64(), Timer::Lms);
                if self.data.settings.lms_url.is_some() {
                    self.sync_lms(false);
                } else if !self.data.settings.lms_prompted {
                    self.data.settings.lms_prompted = true; // offer the setup once
                    self.save();
                    self.open_with(json!({"openLms": true}));
                }
            }
            Timer::Monitor => {
                let every = if self.data.settings.relocate_mode == "focus" { 0.1 } else { 0.7 };
                self.after(every, Timer::Monitor);
                self.monitor_tick();
            }
            Timer::DecideActivation => self.decide_activation(),
        }
    }

    fn save(&mut self) {
        let failed = self.store.save(&self.data).err().map(|e| e.to_string());
        if let (Some(e), None) = (&failed, &self.save_error) {
            log(&format!("saving failed: {e}"));
        }
        self.save_error = failed;
    }

    // ------------------------------------------------------------ the page

    pub fn ui_state(&self) -> Value {
        let s = &self.data.settings;
        let tasks: Vec<Value> = (self.data.tasks.iter())
            .map(|t| {
                json!({"id": t.id, "title": t.title, "course": t.course, "due": t.due, "done": t.done,
                       "done_by": t.done_by, "done_at": t.done_at, "notes": t.notes,
                       "lms": t.lms_uid.is_some(), "link": ops::link(t), "snooze_until": t.snooze_until,
                       "lms_gone": t.lms_gone})
            })
            .collect();
        json!({
            "tasks": tasks,
            "settings": {
                "show_done": s.show_done, "collapsed": s.collapsed, "topmost": s.topmost,
                "relocate_mode": s.relocate_mode, "autostart": self.autostart,
                "lms_connected": s.lms_url.is_some(), "lms_last_sync": s.lms_last_sync,
                "lms_last_error": s.lms_last_error, "ext_last_sync": s.ext_last_sync,
            },
            "courses": ops::known_courses(&self.data),
            "undo": self.undo.as_ref().map(|u| json!({"id": self.undo_id, "label": u.label})),
            "problem": self.problem(),
        })
    }

    /// Something you should know about, shown at the top of the widget.
    fn problem(&self) -> Option<Value> {
        if let Some(e) = &self.save_error {
            return Some(json!({"text": format!("Your changes can't be saved: {e}"), "action": null}));
        }
        (self.data.settings.ext_state.as_deref() == Some("logged-out")).then(
            || json!({"text": "Log in to the LMS so your tugas stay up to date.", "action": "open_lms_login"}),
        )
    }

    fn push(&self, event: Value) {
        let js = format!("window.__tugasPush && window.__tugasPush({}, {event})", self.ui_state());
        if let Err(e) = self.win.eval(js) {
            log(&format!("page: {e}"));
        }
    }

    /// Save, then update the tray and the page.
    fn changed(&mut self) {
        self.save();
        self.refresh_tray();
        self.push(json!({}));
    }

    /// Like `changed`, for what the page asked for: it gets the new state back.
    fn changed_by_page(&mut self) -> Value {
        self.save();
        self.refresh_tray();
        self.ui_state()
    }

    fn set_undo(&mut self, u: Option<Undo>) {
        if u.is_some() {
            self.undo = u;
            self.undo_id += 1;
        }
    }

    pub fn ui_save_task(&mut self, id: Option<&str>, p: TaskInput) -> Result<Value, String> {
        ops::save_task(&mut self.data, id, p, timefmt::now())?;
        Ok(self.changed_by_page())
    }

    pub fn ui_toggle(&mut self, id: &str) -> Value {
        self.toggle(id);
        self.changed_by_page()
    }

    pub fn ui_delete(&mut self, id: &str) -> Value {
        let u = ops::delete(&mut self.data, id);
        self.set_undo(u);
        self.changed_by_page()
    }

    pub fn ui_clear_completed(&mut self) -> Value {
        let u = ops::clear_completed(&mut self.data);
        self.set_undo(u);
        self.changed_by_page()
    }

    pub fn ui_undo(&mut self) -> Value {
        if let Some(u) = self.undo.take() {
            ops::undo(&mut self.data, u);
        }
        self.changed_by_page()
    }

    pub fn ui_set_setting(&mut self, name: &str, value: &Value) -> Value {
        let on = value.as_bool().unwrap_or(false);
        match name {
            "show_done" => self.data.settings.show_done = on,
            "collapsed" => self.data.settings.collapsed = on,
            "topmost" => self.set_topmost(on),
            "relocate_mode" => self.set_mode(value.as_str().unwrap_or("")),
            "autostart" if on != self.autostart => self.toggle_autostart(),
            _ => {}
        }
        self.changed_by_page()
    }

    pub fn ui_disconnect(&mut self) -> Value {
        let s = &mut self.data.settings;
        (s.lms_url, s.lms_last_sync, s.lms_last_error) = (None, None, None);
        self.changed_by_page()
    }

    pub fn open_in_lms(&self, id: &str) {
        if let Some(l) = ops::find(&self.data, id).and_then(ops::link) {
            win32::open(&l);
        }
    }

    fn toggle(&mut self, id: &str) {
        if let Some(done) = ops::find(&self.data, id).map(|t| t.done) {
            let u = ops::set_done(&mut self.data, id, !done, timefmt::now());
            self.set_undo(u);
        }
    }

    // ------------------------------------------------- browser extension

    pub fn api_reply(&self, with_tasks: bool) -> Value {
        let mut v = json!({"ok": true, "app": "TugasReminder", "pending": ops::pending(&self.data).len(),
                           "ical_connected": self.data.settings.lms_url.is_some(),
                           "ext_last_sync": self.data.settings.ext_last_sync});
        if with_tasks {
            v["tasks"] = ops::api_tasks(&self.data, timefmt::now()).into();
        }
        v
    }

    pub fn toggle_from_extension(&mut self, id: &str) {
        self.toggle(id);
        self.changed();
    }

    pub fn on_ext_status(&mut self, body: &Value) {
        let state: String = body["state"].as_str().unwrap_or("").chars().take(40).collect();
        self.data.settings.ext_state = Some(state);
        self.data.settings.ext_seen = Some(iso_sec(timefmt::now()));
        self.changed();
    }

    pub fn on_timeline(&mut self, snap: &Value) {
        let now = timefmt::now();
        let r = match ops::apply_timeline(&mut self.data, snap, now) {
            Ok(r) => r,
            Err(e) => return log(&e),
        };
        self.data.settings.ext_last_sync = Some(iso_sec(now));
        self.data.settings.ext_state = Some("ok".into());
        self.changed();
        if r.gone.len() > 3 {
            let gone: Vec<String> = r.gone.iter().map(|g| g.title.clone()).collect();
            self.notify("Not on your LMS Timeline anymore. Submitted?", titles(&gone));
        } else {
            for g in &r.gone {
                self.show_note(gone_note(g, now));
            }
        }
        self.notify_added(&r.added);
        if !r.reopened.is_empty() {
            self.notify("Back on your LMS Timeline", titles(&r.reopened));
        }
    }

    // ---------------------------------------------------------------- LMS

    pub fn sync_lms(&mut self, manual: bool) {
        let Some(url) = self.data.settings.lms_url.clone() else { return };
        if std::mem::replace(&mut self.syncing, true) {
            return;
        }
        let h = self.handle.clone();
        std::thread::spawn(move || {
            let r = catch_unwind(|| lms::fetch(&url).map(|t| lms::parse_ics(&t)));
            let r = r.unwrap_or_else(|_| Err("the calendar couldn't be read".into()));
            h.send(move |a| {
                a.syncing = false;
                if a.data.settings.lms_url.as_deref() != Some(&url) {
                    return; // disconnected or changed in the meantime
                }
                match r {
                    Ok(items) => {
                        a.apply_calendar(&items, manual);
                    }
                    Err(e) => {
                        a.lms_failed(&e);
                        if manual {
                            a.notify("LMS sync failed", vec![e]);
                        }
                    }
                }
            });
        });
    }

    fn lms_failed(&mut self, e: &str) {
        self.data.settings.lms_last_error = Some(e.to_owned());
        self.changed();
    }

    fn apply_calendar(&mut self, items: &[lms::Item], manual: bool) -> String {
        let now = timefmt::now();
        let r = ops::apply_calendar(&mut self.data, items, now);
        self.data.settings.lms_last_sync = Some(iso_sec(now));
        self.data.settings.lms_last_error = None;
        self.changed();
        self.notify_added(&r.added);
        if manual && r.added.is_empty() {
            self.notify("LMS synced", vec!["No new tugas.".into()]);
        }
        let updated = if r.updated > 0 { format!(", {} updated", r.updated) } else { String::new() };
        format!("Synced ✓ {} upcoming deadline(s) on the LMS, {} new tugas added{updated}.", r.upcoming, r.added.len())
    }

    // ------------------------------------------------------- notifications

    fn show_note(&mut self, note: Note) -> bool {
        let h = self.handle.clone();
        match notify::show(&note, move |action| h.send(move |a| a.on_note_action(&action))) {
            Ok(()) => {
                self.notify_failing = false;
                true
            }
            Err(e) => {
                if !std::mem::replace(&mut self.notify_failing, true) {
                    log(&e); // once: retries don't fill up the log
                }
                false
            }
        }
    }

    fn notify(&mut self, title: &str, lines: Vec<String>) -> bool {
        self.show_note(Note { title: title.into(), lines, ..Default::default() })
    }

    fn notify_added(&mut self, added: &ops::Lines) {
        if !added.is_empty() {
            let lines = added.iter().map(|(t, time)| task_line(t, time)).collect();
            self.notify(&format!("{} new tugas from LMS", added.len()), lines);
        }
    }

    /// A button on a notification, or a click on the notification itself ("").
    fn on_note_action(&mut self, action: &str) {
        let now = timefmt::now();
        match action.split_once(':') {
            Some(("done", id)) => {
                if let Some(u) = ops::set_done(&mut self.data, id, true, now) {
                    self.set_undo(Some(u));
                    self.changed();
                }
            }
            Some((kind @ ("snooze" | "snooze30"), id)) => {
                let minutes = if kind == "snooze" { 60 } else { 30 };
                if ops::snooze(&mut self.data, id, now + chrono::Duration::minutes(minutes)) {
                    self.changed();
                }
            }
            Some(("open", id)) => self.open_in_lms(id),
            _ => self.show(),
        }
    }

    /// One notification with buttons per tugas, or a single list if there are many.
    fn check_reminders(&mut self) {
        let now = timefmt::now();
        let due = ops::due_reminders(&self.data, now);
        if due.is_empty() || !self.summary_done {
            return;
        }
        let mut told = Vec::new();
        if due.len() > 3 {
            let lines = due.iter().map(|r| task_line(&r.title, &countdown(r.due, now))).collect();
            if self.notify("Tugas deadlines coming up!", lines) {
                told = due.into_iter().map(|r| r.id).collect();
            }
        } else {
            for r in due {
                let link = ops::find(&self.data, &r.id).is_some_and(|t| ops::link(t).is_some());
                if self.show_note(reminder_note(&r, link, now)) {
                    told.push(r.id);
                }
            }
        }
        // Only remember it once it's shown, so a failed one is tried again.
        if !told.is_empty() {
            ops::mark_reminded(&mut self.data, &told, now);
            self.changed(); // the widget shows when the next reminder is
        }
    }

    /// One notification at startup, instead of a burst of separate ones.
    fn startup_summary(&mut self) {
        self.summary_done = true;
        let now = timefmt::now();
        let pending = ops::pending(&self.data);
        if pending.is_empty() {
            return;
        }
        let overdue = pending.iter().filter(|t| t.due_at() < now).count();
        let mut title = format!("You have {} tugas pending", pending.len());
        if overdue > 0 {
            title += &format!(" ({overdue} overdue)");
        }
        let due = ops::due_reminders(&self.data, now);
        let lines = if due.is_empty() {
            pending.iter().take(3).map(|t| task_line(&t.title, &countdown(t.due_at(), now))).collect()
        } else {
            due.iter().map(|r| task_line(&r.title, &countdown(r.due, now))).collect()
        };
        let ids: Vec<String> = due.into_iter().map(|r| r.id).collect();
        if self.notify(&title, lines) && !ids.is_empty() {
            ops::mark_reminded(&mut self.data, &ids, now);
            self.changed();
        }
    }

    // ---------------------------------------------------------------- tray

    fn start_tray(&mut self) {
        if !win32::taskbar_exists() {
            return self.after(2.0, Timer::Tray); // right after sign-in
        }
        let (app, h) = (self.app.clone(), self.handle.clone());
        let build = move || match Tray::build(&app, h.clone()) {
            Ok(t) => h.send(move |a| {
                a.tray = Some(t);
                a.refresh_tray();
            }),
            Err(e) => {
                log(&format!("tray: {e}"));
                h.send(|a| a.after(5.0, Timer::Tray));
            }
        };
        if let Err(e) = self.app.run_on_main_thread(build) {
            log(&format!("tray: {e}"));
        }
    }

    fn refresh_tray(&mut self) {
        let Some(tray) = &mut self.tray else { return };
        let now = timefmt::now();
        let pending = ops::pending(&self.data);
        let color = match pending.first().map(|t| timefmt::urgency_color(t.due_at(), now)) {
            Some(c) if c == timefmt::OVERDUE || c == timefmt::URGENT => c,
            _ => timefmt::ACCENT,
        };
        let tooltip = match pending.iter().find(|t| t.due_at() >= now).or(pending.first()) {
            None => "Tugas Reminder - all done".to_owned(),
            Some(t) => format!(
                "Tugas Reminder - {} pending\nNext: {}",
                pending.len(),
                task_line(&t.title, &countdown(t.due_at(), now))
            ),
        };
        tray.update(pending.len(), color, &tooltip, &self.data.settings, self.autostart);
    }

    pub fn on_menu(&mut self, id: &str) {
        match id {
            "toggle" => self.toggle_visible(),
            "add" => self.open_with(json!({"openAdd": true})),
            "lms" => self.open_with(json!({"openLms": true})),
            "sync" => self.sync_lms(true),
            "topmost" => {
                self.set_topmost(!self.data.settings.topmost);
                self.changed();
            }
            "autostart" => {
                self.toggle_autostart();
                self.changed();
            }
            "reset" => self.reset_position(),
            "clear" => {
                let u = ops::clear_completed(&mut self.data);
                self.set_undo(u);
                self.changed();
            }
            "folder" => win32::open(&self.paths.data_dir.to_string_lossy()),
            "quit" => self.quit(),
            _ => {
                if let Some(mode) = id.strip_prefix("mode:") {
                    self.set_mode(mode);
                    self.changed();
                }
            }
        }
    }

    // ------------------------------------------------------------ settings

    fn set_mode(&mut self, mode: &str) {
        if MODES.contains(&mode) {
            self.data.settings.relocate_mode = mode.into();
            self.streak = 0;
            self.ignored.clear();
        }
    }

    fn set_topmost(&mut self, on: bool) {
        self.data.settings.topmost = on;
        self.apply_topmost();
    }

    fn apply_topmost(&self) {
        let _ = self.win.set_always_on_top(self.data.settings.topmost);
    }

    fn toggle_autostart(&mut self) {
        if !self.paths.installed {
            self.autostart = !self.autostart;
            return;
        }
        match autostart::set(!self.autostart, &self.paths.exe, &self.paths.data_dir) {
            Ok(()) => self.autostart = !self.autostart,
            Err(e) => {
                log(&e);
                self.notify("Couldn't change Start with Windows", vec!["See error.log in the data folder.".into()]);
            }
        }
    }

    /// Keeps the sign-in task and the shortcuts pointing at this program. Runs
    /// in the background, so it never slows down startup.
    fn init_autostart(&mut self) {
        if !self.paths.installed {
            return;
        }
        let first = !std::mem::replace(&mut self.data.settings.autostart_initialized, true);
        let exe_id = json!(self.paths.exe.to_string_lossy());
        let moved = self.data.settings.extra.get("shortcuts_for") != Some(&exe_id);
        let (exe, dir, h) = (self.paths.exe.clone(), self.paths.data_dir.clone(), self.handle.clone());
        std::thread::spawn(move || {
            let on = first || autostart::status() == Some(true);
            if on && let Err(e) = autostart::set(true, &exe, &dir) {
                log(&e);
            }
            let shortcuts_ok = moved && autostart::update_shortcuts(&exe).map_err(|e| log(&e)).is_ok();
            h.send(move |a| {
                a.autostart = on;
                if shortcuts_ok {
                    a.data.settings.extra.insert("shortcuts_for".into(), exe_id);
                }
                a.changed();
            });
        });
    }

    pub fn quit(&mut self) {
        self.save();
        self.app.exit(0);
    }

    // ------------------------------------------------------ show and hide

    fn first_show(&mut self) {
        if std::mem::replace(&mut self.shown, true) {
            return;
        }
        self.apply_size(true);
        if self.data.settings.relocate_mode == "focus" {
            self.present_on_main();
        } else {
            self.go_home();
        }
        let _ = self.win.show();
        self.apply_topmost();
        win32::focus(self.hwnd);
    }

    pub fn show(&mut self) {
        if !self.shown {
            return self.first_show();
        }
        if !self.visible {
            self.visible = true;
            let _ = self.win.show();
            self.apply_topmost();
        }
        if self.data.settings.relocate_mode == "focus" {
            self.present_on_main();
        }
        win32::focus(self.hwnd);
    }

    fn open_with(&mut self, event: Value) {
        self.show();
        self.push(event);
    }

    pub fn hide(&mut self) {
        self.visible = false;
        let _ = self.win.hide();
    }

    /// Alt+F4 or "Close window" on the taskbar hides it instead of quitting.
    pub fn close_to_tray(&mut self) {
        self.hide();
        if !std::mem::replace(&mut self.data.settings.close_hint_shown, true) {
            self.save();
            let how = "Click the tray icon to bring it back. Use Quit in the tray menu to close it.";
            self.notify("Tugas Reminder is still running", vec![how.into()]);
        }
    }

    pub fn toggle_visible(&mut self) {
        if self.visible && self.spot != Some(Spot::Parked) { self.hide() } else { self.show() }
    }

    fn reset_position(&mut self) {
        (self.data.settings.home, self.data.settings.alt) = (None, None);
        self.relocated = false;
        self.ignored.clear();
        if self.data.settings.relocate_mode != "focus" {
            self.go_home();
        }
        self.save();
        self.show();
    }

    // ----------------------------------------------------- size and place

    /// The widget's size on a monitor, in real pixels.
    fn size_on(&self, m: &Monitor) -> (i32, i32) {
        let h = (self.content_h.max(self.min_h) * m.scale).round() as i32;
        ((WIDTH * m.scale).round() as i32, h.min(m.work.3 - m.work.1))
    }

    fn clamp(&self, x: i32, y: i32, m: &Monitor) -> (i32, i32) {
        let (w, h) = self.size_on(m);
        let (l, t, r, b) = m.work;
        (x.min(r - w).max(l), y.min(b - h).max(t))
    }

    fn top_right(&self, m: &Monitor) -> (i32, i32) {
        self.clamp(m.work.2 - self.size_on(m).0 - MARGIN, m.work.1 + MARGIN, m)
    }

    fn center(&self, m: &Monitor) -> (i32, i32) {
        let ((w, h), (l, t, r, b)) = (self.size_on(m), m.work);
        self.clamp(l + (r - l - w) / 2, t + (b - t - h) / 2, m)
    }

    fn current_pos(&self) -> (i32, i32) {
        win32::window_rect(self.hwnd).map_or((0, 0), |r| (r.0, r.1))
    }

    fn our_move(&mut self, pos: (i32, i32)) {
        self.pos = Some(pos);
        self.our_move_until = Instant::now() + Duration::from_millis(500);
    }

    fn move_to(&mut self, pos: (i32, i32)) {
        self.pushed = None;
        self.our_move(pos);
        if self.current_pos() != pos {
            win32::move_to(self.hwnd, pos.0, pos.1);
        }
    }

    pub fn set_content_height(&mut self, h: f64) {
        self.content_h = h.clamp(60.0, 2000.0);
        self.apply_size(false);
        self.first_show();
    }

    pub fn set_min_height(&mut self, h: f64) {
        self.min_h = h.clamp(0.0, 2000.0);
        self.apply_size(false);
    }

    fn apply_size(&mut self, force: bool) {
        let old = self.current_pos();
        if self.spot == Some(Spot::Parked) {
            let sc = win32::window_scale(self.hwnd);
            let size = ((WIDTH * sc).round() as i32, (self.content_h.max(self.min_h) * sc).round() as i32);
            if size != self.size || force {
                self.size = size;
                self.our_move(old);
                win32::place(self.hwnd, old.0, old.1, size.0, size.1);
            }
            return;
        }
        let mons = win32::monitors();
        let Some(m) = nearest(&mons, old.0 + self.size.0 / 2, old.1 + 10) else { return };
        let size = self.size_on(m);
        if size == self.size && !force {
            return;
        }
        // A dialog that pushed the widget up lets it go back down afterwards.
        let from = match self.pushed {
            Some((before, after)) if after == old => before,
            _ => old,
        };
        let pos = self.clamp(from.0, from.1, m);
        self.pushed = (pos != from).then_some((from, pos));
        self.size = size;
        self.our_move(pos);
        win32::place(self.hwnd, pos.0, pos.1, size.0, size.1);
    }

    /// It landed on a monitor with another scale: Windows has resized it, so
    /// put our own size and place back.
    pub fn on_scale_changed(&mut self) {
        if self.dragged_at.is_some() || !self.shown {
            return; // finish_drag does it
        }
        if let (Some(p), false) = (self.pos, self.spot == Some(Spot::Parked)) {
            let mons = win32::monitors();
            if let Some(m) = nearest(&mons, p.0 + 10, p.1 + 10) {
                self.size = self.size_on(m);
                self.our_move(p);
                win32::place(self.hwnd, p.0, p.1, self.size.0, self.size.1);
            }
        }
    }

    pub fn on_moved(&mut self) {
        // Windows can move it too, e.g. when a monitor is unplugged. That isn't you.
        if Instant::now() > self.our_move_until && (self.dragged_at.is_some() || win32::mouse_down()) {
            self.dragged_at = Some(Instant::now());
        }
    }

    /// The monitor you keep the widget on, choosing a place if there's none yet.
    fn home_monitor(&mut self, mons: &[Monitor]) -> Option<Monitor> {
        let home = self.data.settings.home;
        if let Some(m) = home.and_then(|[x, y]| at(mons, x + self.size.0 / 2, y + 10)) {
            return Some(*m);
        }
        let m = *mons.first()?;
        let (x, y) = self.top_right(&m);
        self.data.settings.home = Some([x, y]);
        Some(m)
    }

    fn go_home(&mut self) {
        if let Some(m) = self.home_monitor(&win32::monitors()) {
            let [x, y] = self.data.settings.home.unwrap_or_default();
            self.move_to(self.clamp(x, y, &m));
        }
    }

    fn other_monitor_spot(&self, mons: &[Monitor], home: &Monitor) -> Option<(i32, i32)> {
        if let Some([x, y]) = self.data.settings.alt
            && let Some(m) = at(mons, x + self.size.0 / 2, y + 10).filter(|m| m.handle != home.handle)
        {
            return Some(self.clamp(x, y, m));
        }
        mons.iter().find(|m| m.handle != home.handle).map(|m| self.top_right(m))
    }

    // Follow focus:
    //   you use the widget (Alt-Tab, taskbar, tray) -> middle of the main monitor
    //   you use an app on the main monitor          -> top right of the second one
    //   you use an app on the second monitor        -> parked off-screen

    fn go(&mut self, spot: Spot, pos: (i32, i32)) {
        if self.spot != Some(spot) {
            self.spot = Some(spot);
            self.move_to(pos);
            if spot != Spot::Parked {
                self.apply_size(false); // the list may have changed while parked
            }
        }
    }

    /// Middle of the main monitor, until you switch to another window.
    fn present_on_main(&mut self) {
        if let Some(main) = win32::monitors().first() {
            self.spot = None;
            self.go(Spot::Main, self.center(main));
        }
        self.hold = match win32::active_window() {
            Active::App { window, .. } | Active::Other(window) => Some(window),
            Active::Own => None,
        };
    }

    fn follow_focus(&mut self) {
        let active = win32::active_window();
        let was_own = std::mem::replace(&mut self.was_own, active == Active::Own);
        match active {
            Active::Other(_) => {}
            Active::Own => {
                self.hold = None;
                // Decide a moment later, once the page has reported the click
                // (if a click is what made it active).
                if !was_own && !self.timers.iter().any(|(_, t)| *t == Timer::DecideActivation) {
                    self.activated_at = Instant::now();
                    self.after(0.15, Timer::DecideActivation);
                }
            }
            Active::App { monitor, window } => {
                if self.hold == Some(window) {
                    return; // just shown: wait until you switch
                }
                self.hold = None;
                self.timers.retain(|(_, t)| *t != Timer::DecideActivation);
                let mons = win32::monitors();
                let Some(main) = mons.first() else { return };
                match mons.iter().find(|m| m.handle != main.handle) {
                    Some(second) if monitor == second.handle => self.go(Spot::Parked, PARKED),
                    Some(second) => self.go(Spot::Second, self.top_right(second)),
                    // One monitor: leave it, but bring it back if the monitor
                    // it was on has just been unplugged.
                    None if matches!(self.spot, Some(Spot::Second | Spot::Parked)) => {
                        self.go(Spot::Main, self.top_right(main))
                    }
                    None => {}
                }
            }
        }
    }

    pub fn on_click(&mut self, at: Instant) {
        self.last_click = Some(at);
    }

    fn decide_activation(&mut self) {
        if win32::active_window() != Active::Own {
            return;
        }
        let clicked = win32::mouse_down()
            || self.last_click.is_some_and(|c| c + Duration::from_millis(250) >= self.activated_at);
        if clicked && self.spot != Some(Spot::Parked) {
            return; // you clicked it: it stays there
        }
        if let Some(main) = win32::monitors().first() {
            self.go(Spot::Main, self.center(main));
        }
    }

    fn monitor_tick(&mut self) {
        if let Some(at) = self.dragged_at {
            if !win32::mouse_down() && at.elapsed() > Duration::from_millis(300) {
                self.dragged_at = None;
                self.finish_drag();
            }
            return;
        }
        if !self.shown || !self.visible {
            return;
        }
        let mode = self.data.settings.relocate_mode.clone();
        if mode == "focus" {
            return self.follow_focus();
        }
        if self.min_h > 0.0 {
            return; // a dialog or menu is open
        }
        let mons = win32::monitors();
        let Some(home) = self.home_monitor(&mons) else { return };
        if self.spot.take().is_some() {
            self.relocated = false; // just left follow-focus
            self.go_home();
        }
        let busy = if mode == "off" { HashSet::new() } else { win32::busy_windows(&home, mode == "maximized") };
        self.ignored.retain(|h| busy.contains(h));
        let away = busy.len() > self.ignored.len() && mons.len() > 1;
        if away == self.relocated {
            self.streak = 0;
            return;
        }
        self.streak += 1;
        if self.streak >= 2 {
            self.streak = 0;
            if !away {
                self.go_home();
            } else if let Some(p) = self.other_monitor_spot(&mons, &home) {
                self.move_to(p);
            }
            self.relocated = away;
        }
    }

    /// You dropped the widget somewhere: keep it on screen and (except when it
    /// follows the focus) remember the spot.
    fn finish_drag(&mut self) {
        let mons = win32::monitors();
        let (x, y) = self.current_pos();
        let Some(m) = nearest(&mons, x + self.size.0 / 2, y + 10).copied() else { return };
        let pos = self.clamp(x, y, &m);
        self.move_to(pos);
        self.apply_size(true);
        if self.data.settings.relocate_mode == "focus" {
            return;
        }
        let home = self.home_monitor(&mons);
        if self.relocated && home.is_some_and(|h| h.handle != m.handle) {
            self.data.settings.alt = Some([pos.0, pos.1]);
        } else {
            self.data.settings.home = Some([pos.0, pos.1]);
            self.relocated = false;
            self.ignored = match self.data.settings.relocate_mode.as_str() {
                "off" => HashSet::new(),
                mode => win32::busy_windows(&m, mode == "maximized"),
            };
        }
        self.streak = 0;
        self.save();
    }
}

fn titles(v: &[String]) -> Vec<String> {
    v.iter().map(|t| notify::shorten(t, 52)).collect()
}

/// Asks about a tugas that left the LMS Timeline before its deadline.
fn gone_note(r: &Reminder, now: chrono::NaiveDateTime) -> Note {
    let lines = vec![
        "Not on your LMS Timeline anymore. Did you submit it?".into(),
        format!("Due {} · {}", fmt_due(r.due, now), countdown(r.due, now)),
    ];
    let buttons = vec![("Mark done", format!("done:{}", r.id)), ("Open in LMS", format!("open:{}", r.id))];
    Note { title: r.title.clone(), lines, buttons, long: true }
}

fn reminder_note(r: &Reminder, link: bool, now: chrono::NaiveDateTime) -> Note {
    let was = if r.due < now { "Was due" } else { "Due" };
    let mut lines = vec![format!("{was} {} · {}", fmt_due(r.due, now), countdown(r.due, now))];
    if !r.course.is_empty() {
        lines.insert(0, notify::shorten(&r.course, 60));
    }
    // In the last hour, "In 1 hour" would only come after the deadline.
    let left = r.due - now;
    let again = if left > chrono::Duration::zero() && left <= chrono::Duration::hours(1) {
        ("In 30 min", format!("snooze30:{}", r.id))
    } else {
        ("In 1 hour", format!("snooze:{}", r.id))
    };
    let mut buttons = vec![("Mark done", format!("done:{}", r.id)), again];
    if link {
        buttons.push(("Open in LMS", format!("open:{}", r.id)));
    }
    Note { title: r.title.clone(), lines, buttons, long: true }
}

fn at(mons: &[Monitor], x: i32, y: i32) -> Option<&Monitor> {
    mons.iter().find(|m| (m.rect.0..m.rect.2).contains(&x) && (m.rect.1..m.rect.3).contains(&y))
}

fn nearest(mons: &[Monitor], x: i32, y: i32) -> Option<&Monitor> {
    mons.iter().min_by_key(|m| {
        let dx = (m.rect.0 - x).max(x - m.rect.2 + 1).max(0) as i64;
        let dy = (m.rect.1 - y).max(y - m.rect.3 + 1).max(0) as i64;
        dx * dx + dy * dy
    })
}

/// Sync and wait for the result, for the "Connect LMS" dialog. Not on the
/// logic thread, because the LMS can take a while.
pub fn lms_connect(h: &Handle, url: &str) -> Value {
    let url = url.trim().to_owned();
    if !url.to_lowercase().starts_with("http") || !url.contains("authtoken") {
        return json!({"ok": false, "message": "That doesn't look like the calendar URL. It should contain “export_execute.php” and “authtoken”."});
    }
    let saved = h.call(move |a| {
        a.data.settings.lms_url = Some(url);
        a.save();
    });
    match saved {
        Ok(()) => lms_sync_now(h),
        Err(e) => json!({"ok": false, "message": e}),
    }
}

pub fn lms_sync_now(h: &Handle) -> Value {
    let result = (|| {
        let url = h.call(|a| a.data.settings.lms_url.clone())?.ok_or("Not connected yet.")?;
        match lms::fetch(&url) {
            Ok(text) => {
                let items = lms::parse_ics(&text);
                h.call(move |a| a.apply_calendar(&items, false))
            }
            Err(e) => {
                let msg =
                    format!("Couldn't sync: {e}. Check your internet, or get a fresh calendar URL from the LMS.");
                h.call(move |a| a.lms_failed(&e))?;
                Err(msg)
            }
        }
    })();
    match result {
        Ok(m) => json!({"ok": true, "message": m}),
        Err(m) => json!({"ok": false, "message": m}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(handle: isize, rect: win32::Rect) -> Monitor {
        Monitor { handle, rect, work: (rect.0, rect.1, rect.2, rect.3 - 48), primary: handle == 1, scale: 1.0 }
    }

    #[test]
    fn finds_monitors() {
        let m = [mon(1, (0, 0, 1920, 1080)), mon(2, (1920, 0, 3840, 1080)), mon(3, (-1280, 0, 0, 1024))];
        assert_eq!(at(&m, 1919, 5).map(|m| m.handle), Some(1));
        assert_eq!(at(&m, 1920, 5).map(|m| m.handle), Some(2));
        assert_eq!(at(&m, -5, 1050).map(|m| m.handle), None);
        assert_eq!(nearest(&m, -5, 1050).map(|m| m.handle), Some(1));
        assert_eq!(nearest(&m, -900, 1050).map(|m| m.handle), Some(3));
        assert_eq!(nearest(&m, 9000, -400).map(|m| m.handle), Some(2));
        assert!(nearest(&[], 0, 0).is_none());
    }

    #[test]
    fn reminder_texts() {
        let now = timefmt::parse_iso("2026-12-23T12:00").unwrap();
        let r = |due: &str| Reminder {
            id: "1".into(),
            title: "Quiz".into(),
            course: "Kalkulus".into(),
            due: timefmt::parse_iso(due).unwrap(),
        };
        let n = reminder_note(&r("2026-12-23T15:00"), true, now);
        assert_eq!(n.lines, ["Kalkulus", "Due Today 15:00 · 3h 0m left"]);
        assert_eq!(n.buttons.len(), 3);
        let n = reminder_note(&r("2026-12-23T11:30"), false, now);
        assert_eq!(n.lines[1], "Was due Today 11:30 · overdue 30m");
        assert_eq!(n.buttons.len(), 2);
    }
}
