//! Reads deadlines from the LMS (Moodle) calendar link.

use std::sync::LazyLock;
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;

use crate::timefmt;

pub const HOST: &str = "lms.telkomuniversity.ac.id";
pub const EXPORT_PAGE: &str = "https://lms.telkomuniversity.ac.id/calendar/export.php";
pub const SYNC_EVERY: Duration = Duration::from_secs(30 * 60);

/// "Quiz X opens" is not a deadline.
static OPENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(opens|dibuka|mulai)\s*$").unwrap());
/// "... is due" / "... closes" = the deadline of an activity.
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(\(|-|:)?\s*\b(is due|closes|due|ditutup|batas waktu|tenggat)\)?\s*$").unwrap()
});
static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub uid: String,
    pub title: String,
    pub course: String,
    pub due: NaiveDateTime,
    pub notes: String,
    pub activity: bool,
}

/// The name without "is due" and the like.
pub fn strip_suffix(s: &str) -> String {
    let t = SUFFIX.replace(s, "").trim().to_owned();
    if t.is_empty() { s.trim().to_owned() } else { t }
}

/// UIDs look like "12345@lms.host", where 12345 is the event. Both the calendar
/// link and the browser extension use it, so it tells which items are the same.
pub fn event_key(uid: &str) -> &str {
    match uid.split_once('@') {
        Some((id, _)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => id,
        _ => uid,
    }
}

/// Downloads the calendar. Errors never contain the link, because it's private.
pub fn fetch(url: &str) -> Result<String, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(25)))
        .user_agent("TugasReminder/2.0")
        .tls_config(
            TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build(),
        )
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(c) => format!("the LMS answered with error {c}"),
        ureq::Error::Timeout(_) => "the LMS took too long to answer".into(),
        ureq::Error::HostNotFound => "can't reach the LMS".into(),
        ureq::Error::Io(e) => format!("connection problem ({})", e.kind()),
        _ => "connection problem".to_owned(),
    })?;
    let bytes = r
        .body_mut()
        .with_config()
        .limit(20_000_000)
        .read_to_vec()
        .map_err(|_| "the connection broke off".to_owned())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if !text.contains("BEGIN:VCALENDAR") {
        let said: String = text.trim().lines().next().unwrap_or("nothing").chars().take(80).collect();
        return Err(format!("Not a calendar link (LMS said: {said})"));
    }
    Ok(text)
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out.trim().to_owned()
}

fn datetime(val: &str, params: &[String]) -> Option<NaiveDateTime> {
    let val = val.trim();
    if val.len() == 8 || params.iter().any(|p| p.eq_ignore_ascii_case("VALUE=DATE")) {
        return NaiveDate::parse_from_str(val.get(..8)?, "%Y%m%d").ok()?.and_hms_opt(23, 59, 0);
    }
    let t = NaiveDateTime::parse_from_str(val.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
    if val.ends_with('Z') {
        return timefmt::from_unix(t.and_utc().timestamp()); // -> your local time
    }
    Some(t)
}

#[derive(Default)]
struct Event {
    summary: String,
    start: Option<(String, Vec<String>)>,
    categories: String,
    uid: String,
    description: String,
}

pub fn parse_ics(text: &str) -> Vec<Item> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        match (raw.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest), // folded line
            _ => lines.push(raw.to_owned()),
        }
    }

    let mut out = Vec::new();
    let mut cur: Option<Event> = None;
    for ln in &lines {
        match ln.trim() {
            "BEGIN:VEVENT" => cur = Some(Event::default()),
            "END:VEVENT" => out.extend(cur.take().and_then(to_item)),
            _ => {
                let (Some(ev), Some((head, val))) = (cur.as_mut(), ln.split_once(':')) else { continue };
                let mut parts = head.split(';');
                match parts.next().unwrap_or("").to_ascii_uppercase().as_str() {
                    "SUMMARY" => ev.summary = unescape(val),
                    "DTSTART" => ev.start = Some((val.to_owned(), parts.map(str::to_owned).collect())),
                    "CATEGORIES" => ev.categories = unescape(val),
                    "UID" => ev.uid = val.trim().to_owned(),
                    "DESCRIPTION" => ev.description = unescape(val),
                    _ => {}
                }
            }
        }
    }
    out
}

fn to_item(ev: Event) -> Option<Item> {
    if ev.summary.is_empty() || OPENS.is_match(&ev.summary) {
        return None;
    }
    let (val, params) = ev.start?;
    let due = datetime(&val, &params)?;
    let notes = TAGS.replace_all(&ev.description, " ");
    let notes = notes.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
    Some(Item {
        uid: if ev.uid.is_empty() { format!("{}|{}", ev.summary, timefmt::iso_sec(due)) } else { ev.uid },
        title: strip_suffix(&ev.summary),
        course: ev.categories,
        due,
        notes,
        activity: SUFFIX.is_match(&ev.summary),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:101@lms.telkomuniversity.ac.id\r\n\
SUMMARY:Laporan 3\\, bagian A is due\r\nDESCRIPTION:<p>Upload \\nPDF</p> path C:\\\\new\r\nCATEGORIES:DASAR-DASAR \r\n MIKRO\r\n\
DTSTART:20261230T165900Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:102@lms.telkomuniversity.ac.id\r\nSUMMARY:Kuis 1 opens\r\n\
DTSTART:20261230T010000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nSUMMARY:Libur\r\nDTSTART;VALUE=DATE:20261231\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nSUMMARY:Rusak\r\nDTSTART:kapan\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_a_moodle_calendar() {
        let v = parse_ics(ICS);
        assert_eq!(v.len(), 2, "{v:?}");
        assert_eq!(v[0].title, "Laporan 3, bagian A");
        assert_eq!(v[0].course, "DASAR-DASAR MIKRO");
        assert_eq!(v[0].notes, "Upload PDF path C:\\new");
        assert!(v[0].activity);
        let utc = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap().and_hms_opt(16, 59, 0).unwrap().and_utc().timestamp();
        assert_eq!(timefmt::to_unix(v[0].due), utc);
        assert_eq!(timefmt::iso_min(v[1].due), "2026-12-31T23:59");
        assert!(!v[1].activity && v[1].uid.starts_with("Libur|"));
    }

    #[test]
    fn strips_only_the_deadline_words() {
        assert_eq!(strip_suffix("Tugas 2 is due"), "Tugas 2");
        assert_eq!(strip_suffix("Kuis 1 (closes)"), "Kuis 1");
        assert_eq!(strip_suffix("Tugas batas waktu"), "Tugas");
        assert_eq!(strip_suffix("Residue"), "Residue");
        assert_eq!(strip_suffix("due"), "due");
    }

    #[test]
    fn same_event_from_both_sources() {
        assert_eq!(event_key("101@lms.telkomuniversity.ac.id"), "101");
        assert_eq!(event_key("Libur|2026-12-31T23:59:00"), "Libur|2026-12-31T23:59:00");
        assert_eq!(event_key("me@home"), "me@home");
    }

    #[test]
    fn survives_junk() {
        for s in ["", "BEGIN:VEVENT", "END:VEVENT", " \n\t", "BEGIN:VEVENT\nDTSTART:é\nSUMMARY:x\\\nEND:VEVENT"] {
            assert!(parse_ics(s).is_empty());
        }
    }
}
