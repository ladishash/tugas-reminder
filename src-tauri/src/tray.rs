//! The tray icon and its menu.

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

use crate::app::{Handle, MODES};
use crate::icon;
use crate::store::Settings;

const MODE_LABELS: [&str; 4] = [
    "Follow focus: main when active, 2nd monitor otherwise",
    "Move off main when an app is maximized/fullscreen",
    "Only for fullscreen (games, videos)",
    "Never",
];

pub struct Tray {
    icon: TrayIcon<Wry>,
    lms: MenuItem<Wry>,
    sync: MenuItem<Wry>,
    topmost: CheckMenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    modes: Vec<CheckMenuItem<Wry>>,
    /// What's shown now, so it's only redrawn when it changes.
    drawn: Option<(usize, &'static str)>,
    tooltip: String,
}

impl Tray {
    /// Must run on the main thread.
    pub fn build(app: &AppHandle, h: Handle) -> tauri::Result<Self> {
        let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
        let check = |id: &str, text: &str| CheckMenuItem::with_id(app, id, text, true, false, None::<&str>);
        let line = || PredefinedMenuItem::separator(app);

        let (lms, sync) = (item("lms", "Connect LMS…")?, item("sync", "Sync LMS now")?);
        let (topmost, autostart) = (check("topmost", "Always on top")?, check("autostart", "Start with Windows")?);
        let modes = (MODES.iter().zip(MODE_LABELS))
            .map(|(id, text)| check(&format!("mode:{id}"), text))
            .collect::<tauri::Result<Vec<_>>>()?;
        let mode_items: Vec<&dyn IsMenuItem<Wry>> = modes.iter().map(|m| m as _).collect();
        let menu = Menu::with_items(
            app,
            &[
                &item("toggle", "Show / hide widget")?,
                &item("add", "Add tugas…")?,
                &line()?,
                &lms,
                &sync,
                &line()?,
                &topmost,
                &Submenu::with_items(app, "Monitor switching", true, &mode_items)?,
                &autostart,
                &item("reset", "Reset widget position")?,
                &item("clear", "Clear completed tugas")?,
                &item("folder", "Open data folder")?,
                &line()?,
                &item("quit", "Quit")?,
            ],
        )?;

        let clicks = h.clone();
        let icon = TrayIconBuilder::with_id("main")
            .icon(Image::new_owned(icon::draw(0, crate::timefmt::ACCENT), icon::SIZE, icon::SIZE))
            .tooltip("Tugas Reminder")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(move |_, e| {
                let id = e.id().as_ref().to_owned();
                h.send(move |a| a.on_menu(&id));
            })
            .on_tray_icon_event(move |_, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    clicks.send(|a| a.toggle_visible());
                }
            })
            .build(app)?;
        Ok(Tray { icon, lms, sync, topmost, autostart, modes, drawn: None, tooltip: String::new() })
    }

    pub fn update(&mut self, pending: usize, color: &'static str, tooltip: &str, s: &Settings, autostart: bool) {
        if self.drawn != Some((pending, color)) {
            let image = Image::new_owned(icon::draw(pending, color), icon::SIZE, icon::SIZE);
            if self.icon.set_icon(Some(image)).is_ok() {
                self.drawn = Some((pending, color));
            }
        }
        if self.tooltip != tooltip && self.icon.set_tooltip(Some(tooltip)).is_ok() {
            self.tooltip = tooltip.to_owned();
        }
        // Windows flips a check mark when you click it, so always set them all.
        let connected = s.lms_url.is_some();
        let _ = self.lms.set_text(if connected { "LMS settings…" } else { "Connect LMS…" });
        let _ = self.sync.set_enabled(connected);
        let _ = self.topmost.set_checked(s.topmost);
        let _ = self.autostart.set_checked(autostart);
        for (item, id) in self.modes.iter().zip(MODES) {
            let _ = item.set_checked(s.relocate_mode == id);
        }
    }
}
