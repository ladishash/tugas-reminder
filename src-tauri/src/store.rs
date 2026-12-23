//! Your tasks and settings: the same data.json the Python version used, so
//! either version can open it.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::timefmt;

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: String,
    pub created: String,
    pub title: String,
    pub course: String,
    pub due: String,
    pub done: bool,
    pub notes: String,
    /// Reminder moments you've already been told about.
    pub notified: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_at: Option<String>,
    /// "you", "lms" (submitted, you said so) or "lms_closed" (deadline passed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snooze_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lms_uid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lms_due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lms_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lms_link: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub lms_activity: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub lms_seen: bool,
    /// You unticked something the LMS had ticked: don't tick it again.
    #[serde(skip_serializing_if = "is_false")]
    pub lms_no_auto: bool,
    /// It left your LMS Timeline before the deadline: submitted, or something else.
    #[serde(skip_serializing_if = "is_false")]
    pub lms_gone: bool,
    /// Anything this version doesn't know is kept as it is.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Task {
    pub fn due_at(&self) -> chrono::NaiveDateTime {
        // Checked when loading and saving, so the fallback is never needed.
        timefmt::parse_iso(&self.due).unwrap_or_else(timefmt::now)
    }

    pub fn done_by_lms(&self) -> bool {
        self.done_by.as_deref().is_some_and(|b| b.starts_with("lms"))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where you put the widget, and its spot on the other monitor.
    pub home: Option<[i32; 2]>,
    pub alt: Option<[i32; 2]>,
    pub topmost: bool,
    /// focus | maximized | fullscreen | off
    pub relocate_mode: String,
    pub show_done: bool,
    pub collapsed: bool,
    pub autostart_initialized: bool,
    /// Your private Moodle calendar link.
    pub lms_url: Option<String>,
    pub lms_last_sync: Option<String>,
    pub lms_last_error: Option<String>,
    pub lms_prompted: bool,
    pub ext_last_sync: Option<String>,
    pub ext_state: Option<String>,
    pub ext_seen: Option<String>,
    pub close_hint_shown: bool,
    pub settings_version: u32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            home: None,
            alt: None,
            topmost: true,
            relocate_mode: "focus".into(),
            show_done: false,
            collapsed: false,
            autostart_initialized: false,
            lms_url: None,
            lms_last_sync: None,
            lms_last_error: None,
            lms_prompted: false,
            ext_last_sync: None,
            ext_state: None,
            ext_seen: None,
            close_hint_shown: false,
            settings_version: 2,
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub tasks: Vec<Task>,
    /// LMS items you deleted: never added again.
    pub lms_ignored: Vec<String>,
    pub settings: Settings,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Reads the file's contents field by field, so one odd value can't make the
/// whole list unreadable. Returns the data and what had to be skipped.
pub fn parse(text: &str) -> Result<(Data, Vec<String>), String> {
    let Value::Object(mut root) = serde_json::from_str(text).map_err(|e| e.to_string())? else {
        return Err("not a list of tasks".into());
    };
    let mut skipped = Vec::new();
    let mut data = Data::default();

    if let Some(Value::Array(tasks)) = root.remove("tasks") {
        for mut v in tasks {
            if let Value::Object(o) = &mut v {
                o.retain(|_, v| !v.is_null());
            }
            match serde_json::from_value::<Task>(v) {
                Ok(t) if !t.id.is_empty() && timefmt::parse_iso(&t.due).is_some() => data.tasks.push(t),
                Ok(t) => skipped.push(format!("task without a valid id or deadline: {}", t.title)),
                Err(e) => skipped.push(format!("task: {e}")),
            }
        }
    }
    if let Some(Value::Array(ids)) = root.remove("lms_ignored") {
        data.lms_ignored = ids.iter().filter_map(|v| Some(v.as_str()?.to_owned())).collect();
    }
    if let Some(Value::Object(saved)) = root.remove("settings") {
        let old = saved.get("settings_version").and_then(Value::as_u64).unwrap_or(1) < 2;
        let mut good = Map::new();
        for (k, v) in saved {
            let mut with = good.clone();
            with.insert(k.clone(), v);
            if serde_json::from_value::<Settings>(Value::Object(with.clone())).is_ok() {
                good = with;
            } else {
                skipped.push(format!("setting: {k}"));
            }
        }
        data.settings = serde_json::from_value(Value::Object(good)).unwrap_or_default();
        if old {
            data.settings.relocate_mode = "focus".into(); // the default since version 2
            data.settings.settings_version = 2;
        }
    }
    data.extra = root;
    Ok((data, skipped))
}

pub struct Store {
    pub file: PathBuf,
    backup: PathBuf,
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Store { file: dir.join("data.json"), backup: dir.join("data.backup.json") }
    }

    /// Loads your data. If the file is damaged it's set aside and the backup is
    /// used. Err = the file is there but can't be opened (so don't overwrite it).
    pub fn load(&self, log: &mut dyn FnMut(String)) -> Result<Data, String> {
        if !self.file.exists() && !self.backup.exists() {
            return Ok(Data::default());
        }
        if self.file.exists() {
            let bytes = read_retry(&self.file)?;
            match String::from_utf8(bytes).map_err(|e| e.to_string()).and_then(|t| parse(&t)) {
                Ok((data, skipped)) => {
                    if skipped.is_empty() {
                        let _ = fs::copy(&self.file, &self.backup);
                    } else {
                        // Keep the original, because saving drops what was skipped.
                        let _ = fs::copy(&self.file, self.aside("partly-unreadable"));
                        log(format!("data.json: skipped {}", skipped.join("; ")));
                    }
                    return Ok(data);
                }
                Err(e) => {
                    log(format!("data.json is damaged: {e}"));
                    fs::rename(&self.file, self.aside("corrupt")).map_err(|e| e.to_string())?;
                }
            }
        }
        if self.backup.exists() {
            let text = String::from_utf8(read_retry(&self.backup)?).unwrap_or_default();
            match parse(&text) {
                Ok((data, _)) => {
                    log("restored your tasks from data.backup.json".into());
                    return Ok(data);
                }
                Err(e) => log(format!("data.backup.json is damaged too: {e}")),
            }
        }
        Ok(Data::default())
    }

    fn aside(&self, why: &str) -> PathBuf {
        self.file.with_file_name(format!("data.{why}-{}.json", timefmt::now().format("%Y%m%d%H%M%S")))
    }

    pub fn save(&self, data: &Data) -> std::io::Result<()> {
        let text = serde_json::to_vec_pretty(data)?;
        write_safely(&self.file, &text)?;
        // Refresh the backup once a day while the app keeps running.
        let fresh = fs::metadata(&self.backup)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(86400)));
        if !fresh {
            write_safely(&self.backup, &text)?;
        }
        Ok(())
    }
}

/// Writes a new file, waits until it's really on the disk, then swaps it in.
/// Without the wait, a power cut can leave a file full of zeros.
fn write_safely(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    let mut tries = 0;
    loop {
        match fs::rename(&tmp, path) {
            Err(_) if tries < 5 => {
                tries += 1; // e.g. antivirus has it open for a moment
                std::thread::sleep(Duration::from_millis(40));
            }
            r => return r,
        }
    }
}

fn read_retry(path: &Path) -> Result<Vec<u8>, String> {
    let mut last = String::new();
    for _ in 0..10 {
        match fs::read(path) {
            Ok(b) => return Ok(b),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(format!("Couldn't open {}: {last}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tugas-test-{name}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> Data {
        let mut d = Data::default();
        d.tasks.push(Task {
            id: "a".repeat(32),
            title: "Laporan – é 😀".into(),
            due: "2026-12-30T23:59".into(),
            ..Default::default()
        });
        d.settings.home = Some([-1200, 40]);
        d
    }

    #[test]
    fn saves_and_loads() {
        let s = Store::new(&dir("roundtrip"));
        s.save(&sample()).unwrap();
        s.save(&sample()).unwrap();
        assert_eq!(s.load(&mut |m| panic!("{m}")).unwrap(), sample());
    }

    #[test]
    fn a_file_of_zeros_is_restored_from_the_backup() {
        let d = dir("zeros");
        let s = Store::new(&d);
        s.save(&sample()).unwrap();
        fs::write(&s.file, vec![0u8; 8283]).unwrap();
        let mut log = Vec::new();
        assert_eq!(s.load(&mut |m| log.push(m)).unwrap(), sample());
        assert_eq!(log.len(), 2);
        assert!(fs::read_dir(&d).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("corrupt")));
    }

    #[test]
    fn a_missing_file_is_restored_from_the_backup() {
        let s = Store::new(&dir("missing"));
        s.save(&sample()).unwrap();
        fs::remove_file(&s.file).unwrap();
        assert_eq!(s.load(&mut |_| {}).unwrap(), sample());
    }

    #[test]
    fn one_bad_value_does_not_lose_the_rest() {
        let (d, skipped) = parse(
            r#"{"tasks":[{"id":"1","title":"ok","due":"2026-12-30T10:00","course":null,"later":5},
                         {"id":"2","title":"bad","due":"soon"},{"id":3}],
                "settings":{"topmost":"yes","collapsed":true,"lms_url":"http://x","new_thing":1},
                "other":true}"#,
        )
        .unwrap();
        assert_eq!(d.tasks.len(), 1);
        assert_eq!(d.tasks[0].extra["later"], 5);
        assert_eq!(skipped.len(), 3);
        assert!(d.settings.topmost && d.settings.collapsed);
        assert_eq!(d.settings.lms_url.as_deref(), Some("http://x"));
        let again = serde_json::to_value(&d).unwrap();
        assert_eq!(again["settings"]["new_thing"], 1);
        assert_eq!(again["other"], true);
    }

    #[test]
    fn rejects_things_that_are_not_a_task_list() {
        assert!(parse("").is_err());
        assert!(parse("[]").is_err());
        assert!(parse("\0\0\0").is_err());
    }
}
