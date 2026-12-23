//! Windows notifications, with buttons.

use std::path::Path;

use tauri_winrt_notification::{Duration, Sound, Toast};

pub const APP_ID: &str = "TugasReminder.Widget";

#[derive(Clone, Debug, Default)]
pub struct Note {
    pub title: String,
    pub lines: Vec<String>,
    /// (label, action). The action comes back in `on_action`.
    pub buttons: Vec<(&'static str, String)>,
    /// Stay on screen longer.
    pub long: bool,
}

/// Windows only shows notifications of an app it knows by name.
pub fn register(data_dir: &Path) -> std::io::Result<()> {
    let icon = data_dir.join("icon.png");
    std::fs::write(&icon, include_bytes!("../../browser-extension/icons/icon128.png"))?;
    let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
    key.set_value("DisplayName", &"Tugas Reminder")?;
    key.set_value("IconUri", &icon.as_os_str())
}

/// Shows it. `on_action` gets a button's action, or "" for a click elsewhere.
pub fn show(note: &Note, on_action: impl Fn(String) + Send + 'static) -> Result<(), String> {
    let mut t = Toast::new(APP_ID)
        .title(&shorten(&note.title, 120))
        .text1(&body(&note.lines))
        .sound(Some(Sound::Default))
        .duration(if note.long { Duration::Long } else { Duration::Short })
        .on_activated(move |action| {
            on_action(action.unwrap_or_default());
            Ok(())
        });
    for (label, action) in &note.buttons {
        t = t.add_button(label, action);
    }
    t.show().map_err(|e| format!("notification: {e}"))
}

pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let cut: String = s.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

/// A notification has room for 4 lines, so the last one counts the rest.
fn body(lines: &[String]) -> String {
    let show = if lines.len() > 4 { 3 } else { lines.len() };
    let mut v: Vec<String> = lines[..show].to_vec();
    if lines.len() > show {
        v.push(format!("+{} more", lines.len() - show));
    }
    v.join("\n")
}

/// One line per tugas. The title is what gets shortened, never the time left.
pub fn task_line(title: &str, time: &str) -> String {
    format!("{} · {time}", shorten(title, 48usize.saturating_sub(time.chars().count()).max(16)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_keep_the_time() {
        let s = task_line(&"Laporan Praktikum ".repeat(10), "2h 5m left");
        assert!(s.ends_with("… · 2h 5m left") && s.chars().count() <= 52, "{s}");
        assert_eq!(task_line("Quiz 😀", "1m left"), "Quiz 😀 · 1m left");
    }

    #[test]
    fn counts_what_does_not_fit() {
        let lines: Vec<String> = (1..=6).map(|i| i.to_string()).collect();
        assert_eq!(body(&lines), "1\n2\n3\n+3 more");
        assert_eq!(body(&lines[..4]), "1\n2\n3\n4");
        assert_eq!(body(&[]), "");
    }
}
