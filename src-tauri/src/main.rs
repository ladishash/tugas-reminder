#![windows_subsystem = "windows"]
//! Tugas Reminder: a floating widget with your college tasks.
//!
//!   main.rs       starts everything, and what the page may call
//!   app.rs        the app: window, monitors, reminders, syncing
//!   ops.rs        every change to your task list
//!   store.rs      data.json
//!   lms.rs        the LMS calendar link
//!   api.rs        the connection for the browser extension

mod api;
mod app;
mod autostart;
mod icon;
mod lms;
mod notify;
mod ops;
mod store;
mod timefmt;
mod tray;
mod win32;

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

use serde::Deserialize;
use serde_json::Value;
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use app::{App, Handle, Paths};

static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();

/// Adds a line to data\error.log.
pub fn log(msg: &str) {
    let Some(path) = LOG_FILE.get() else { return };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(path, path.with_extension("old.log"));
    }
    if let Ok(mut f) = std::fs::File::options().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {msg}", timefmt::iso_sec(timefmt::now()));
    }
}

// ------------------------------------------------------ what the page may call

type Reply = Result<Value, String>;

#[derive(Deserialize)]
struct PageTask {
    title: String,
    course: String,
    due: String,
    notes: String,
}

impl From<PageTask> for ops::TaskInput {
    fn from(t: PageTask) -> Self {
        ops::TaskInput { title: t.title, course: t.course, due: t.due, notes: t.notes }
    }
}

#[tauri::command(async)]
fn get_state(h: State<Handle>) -> Reply {
    h.call(|a| a.ui_state())
}

#[tauri::command(async)]
fn save_task(h: State<Handle>, id: Option<String>, task: PageTask) -> Reply {
    h.call(move |a| a.ui_save_task(id.as_deref(), task.into()))?
}

#[tauri::command(async)]
fn toggle_done(h: State<Handle>, id: String) -> Reply {
    h.call(move |a| a.ui_toggle(&id))
}

#[tauri::command(async)]
fn delete_task(h: State<Handle>, id: String) -> Reply {
    h.call(move |a| a.ui_delete(&id))
}

#[tauri::command(async)]
fn clear_completed(h: State<Handle>) -> Reply {
    h.call(|a| a.ui_clear_completed())
}

#[tauri::command(async)]
fn undo(h: State<Handle>) -> Reply {
    h.call(|a| a.ui_undo())
}

#[tauri::command(async)]
fn set_setting(h: State<Handle>, name: String, value: Value) -> Reply {
    h.call(move |a| a.ui_set_setting(&name, &value))
}

#[tauri::command(async)]
fn lms_connect(h: State<Handle>, url: String) -> Value {
    app::lms_connect(&h, &url)
}

#[tauri::command(async)]
fn lms_sync(h: State<Handle>) -> Value {
    app::lms_sync_now(&h)
}

#[tauri::command(async)]
fn lms_disconnect(h: State<Handle>) -> Reply {
    h.call(|a| a.ui_disconnect())
}

#[tauri::command]
fn open_in_lms(h: State<Handle>, id: String) {
    h.send(move |a| a.open_in_lms(&id));
}

#[tauri::command(async)]
fn open_lms_export_page() {
    win32::open(lms::EXPORT_PAGE);
}

#[tauri::command(async)]
fn open_lms_login() {
    win32::open(&format!("https://{}/my/", lms::HOST));
}

#[tauri::command]
fn hide(h: State<Handle>) {
    h.send(|a| a.hide());
}

#[tauri::command]
fn quit(h: State<Handle>) {
    h.send(|a| a.quit());
}

#[tauri::command]
fn set_size(h: State<Handle>, height: f64) {
    h.send(move |a| a.set_content_height(height));
}

#[tauri::command]
fn set_min_height(h: State<Handle>, height: f64) {
    h.send(move |a| a.set_min_height(height));
}

#[tauri::command]
fn note_click(h: State<Handle>) {
    let at = Instant::now();
    h.send(move |a| a.on_click(at));
}

// --------------------------------------------------------------------- start

fn fatal(msg: &str) -> ! {
    log(msg);
    win32::error_box(msg);
    std::process::exit(1);
}

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    let test_dir = std::env::var_os("TUGAS_DATA_DIR").map(PathBuf::from);
    let installed = test_dir.is_none() && !exe.components().any(|c| c.as_os_str() == "target");
    let data_dir = test_dir.unwrap_or_else(|| exe.with_file_name("data"));

    // A test run gets its own names, so it can run next to the real app.
    let suffix = if installed { String::new() } else { data_dir.to_string_lossy().replace(['\\', '/', ':'], "_") };
    let show_event = format!("Local\\TugasReminder_Show{suffix}");
    if !win32::only_copy(&format!("Local\\TugasReminder_SingleInstance{suffix}")) {
        if !win32::request_show(&show_event) {
            let _ = std::fs::write(data_dir.join("show.signal"), "show"); // the Python version looks for this
        }
        return;
    }

    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        fatal(&format!("Can't use the folder {}: {e}", data_dir.display()));
    }
    let _ = LOG_FILE.set(data_dir.join("error.log"));
    std::panic::set_hook(Box::new(|p| log(&format!("crash: {p}\n{}", std::backtrace::Backtrace::force_capture()))));
    let _ = std::fs::remove_file(data_dir.join("show.signal"));

    let store = store::Store::new(&data_dir);
    // Never start empty when the file can't be opened: saving would overwrite it.
    let data = store.load(&mut |m| log(&m)).unwrap_or_else(|e| fatal(&format!("{e}\n\nTry again in a minute.")));

    win32::set_app_id(notify::APP_ID);
    if let Err(e) = notify::register(&data_dir) {
        log(&format!("notifications: {e}"));
    }

    let (handle, jobs) = Handle::new();
    let port = std::env::var("TUGAS_API_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(api::PORT);
    if let Err(e) = api::start(port, handle.clone()) {
        log(&format!("the browser extension can't connect: {e}"));
    }
    let h = handle.clone();
    win32::on_show_request(&show_event, move || h.send(|a| a.show()));

    let h = handle.clone();
    let result = tauri::Builder::default()
        .manage(handle)
        .invoke_handler(tauri::generate_handler![
            get_state,
            save_task,
            toggle_done,
            delete_task,
            clear_completed,
            undo,
            set_setting,
            lms_connect,
            lms_sync,
            lms_disconnect,
            open_in_lms,
            open_lms_export_page,
            open_lms_login,
            hide,
            quit,
            set_size,
            set_min_height,
            note_click,
        ])
        .on_window_event(|w, e| {
            let h = w.state::<Handle>();
            match e {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    h.send(|a| a.close_to_tray());
                }
                WindowEvent::Moved(_) => h.send(|a| a.on_moved()),
                WindowEvent::ScaleFactorChanged { .. } => h.send(|a| a.on_scale_changed()),
                _ => {}
            }
        })
        .setup(move |app| {
            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Tugas Reminder")
                .inner_size(360.0, 420.0)
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .maximizable(false)
                .visible(false)
                .always_on_top(data.settings.topmost)
                .background_color(tauri::window::Color(10, 10, 10, 255))
                .data_directory(data_dir.join("webview"))
                .on_navigation(|url| url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost"))
                .build()?;
            let hwnd = win.hwnd()?.0 as isize;
            win32::round_corners(hwnd);
            let app = App::new(data, store, Paths { exe, data_dir, installed }, h, win, hwnd);
            std::thread::spawn(move || app.run(jobs));
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(e) = result {
        fatal(&format!("Tugas Reminder couldn't start: {e}"));
    }
}
