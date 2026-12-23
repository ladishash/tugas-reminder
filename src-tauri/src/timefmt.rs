//! Dates, countdowns and reminder moments. Times are local, without a zone,
//! stored as "YYYY-MM-DDTHH:MM" like the Python version did.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};

/// When you get reminded: this many seconds before the deadline.
pub const THRESHOLDS: [(&str, i64); 5] = [
    ("3d", 3 * 86400),
    ("1d", 86400),
    ("3h", 3 * 3600),
    ("1h", 3600),
    ("due", 0),
];

pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

pub fn parse_iso(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S%.f"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        .or_else(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0))
}

pub fn iso_min(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%dT%H:%M").to_string()
}

pub fn iso_sec(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Unix time -> local time.
pub fn from_unix(ts: i64) -> Option<NaiveDateTime> {
    Some(DateTime::from_timestamp(ts, 0)?.with_timezone(&Local).naive_local())
}

/// Local time -> Unix time.
pub fn to_unix(d: NaiveDateTime) -> i64 {
    match d.and_local_timezone(Local).earliest() {
        Some(t) => t.timestamp(),
        None => d.and_utc().timestamp(), // a time skipped by a clock change
    }
}

fn human_delta(sec: i64) -> String {
    let s = sec.abs();
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{}m", m.max(1))
    }
}

pub fn countdown(due: NaiveDateTime, now: NaiveDateTime) -> String {
    let sec = (due - now).num_seconds();
    if due >= now {
        format!("{} left", human_delta(sec))
    } else {
        format!("overdue {}", human_delta(sec))
    }
}

pub fn fmt_due(due: NaiveDateTime, now: NaiveDateTime) -> String {
    use chrono::Datelike;
    let t = due.format("%H:%M");
    match (due.date() - now.date()).num_days() {
        0 => format!("Today {t}"),
        1 => format!("Tomorrow {t}"),
        -1 => format!("Yesterday {t}"),
        2..=6 => format!("{} {t}", due.format("%a")),
        _ if due.year() == now.year() => format!("{} {t}", due.format("%d %b")),
        _ => format!("{} {t}", due.format("%d %b %Y")),
    }
}

/// Every reminder moment that has been reached.
pub fn thresholds_hit(due: NaiveDateTime, now: NaiveDateTime) -> Vec<String> {
    let left = (due - now).num_milliseconds();
    THRESHOLDS
        .iter()
        .filter(|(_, sec)| left <= sec * 1000)
        .map(|(k, _)| k.to_string())
        .collect()
}

pub const ACCENT: &str = "#8b7bff";
pub const OVERDUE: &str = "#ff5c5c";
pub const URGENT: &str = "#ff9f43";
pub const SOON: &str = "#feca57";
pub const LATER: &str = "#2ed3a0";
pub const DONE: &str = "#5b6070";

pub fn urgency_color(due: NaiveDateTime, now: NaiveDateTime) -> &'static str {
    let sec = (due - now).num_seconds();
    if due < now {
        OVERDUE
    } else if sec < 86400 {
        URGENT
    } else if sec < 3 * 86400 {
        SOON
    } else {
        LATER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> NaiveDateTime {
        parse_iso(s).unwrap()
    }

    #[test]
    fn reads_every_format_the_python_version_wrote() {
        assert_eq!(iso_min(t("2026-12-23T07:20")), "2026-12-23T07:20");
        assert_eq!(iso_sec(t("2026-12-23T07:20:05")), "2026-12-23T07:20:05");
        assert_eq!(iso_sec(t("2026-12-23T07:20:05.123456")), "2026-12-23T07:20:05");
        assert_eq!(iso_min(t("2026-12-23")), "2026-12-23T00:00");
        assert!(parse_iso("").is_none());
        assert!(parse_iso("2026-13-40T99:00").is_none());
    }

    #[test]
    fn countdowns() {
        let now = t("2026-12-23T12:00");
        assert_eq!(countdown(t("2026-12-25T15:00"), now), "2d 3h left");
        assert_eq!(countdown(t("2026-12-23T14:05"), now), "2h 5m left");
        assert_eq!(countdown(t("2026-12-23T12:00:20"), now), "1m left");
        assert_eq!(countdown(t("2026-12-23T11:59:40"), now), "overdue 1m");
        assert_eq!(countdown(t("2026-12-22T11:00"), now), "overdue 1d 1h");
    }

    #[test]
    fn due_labels() {
        let now = t("2026-12-23T12:00"); // a Wednesday
        assert_eq!(fmt_due(t("2026-12-23T23:59"), now), "Today 23:59");
        assert_eq!(fmt_due(t("2026-12-24T00:00"), now), "Tomorrow 00:00");
        assert_eq!(fmt_due(t("2026-12-26T08:00"), now), "Sat 08:00");
        assert_eq!(fmt_due(t("2026-12-31T08:00"), now), "31 Dec 08:00");
        assert_eq!(fmt_due(t("2027-01-05T08:00"), now), "05 Jan 2027 08:00");
    }

    #[test]
    fn reminder_moments() {
        let now = t("2026-12-23T12:00");
        assert!(thresholds_hit(t("2026-12-26T12:01"), now).is_empty());
        assert_eq!(thresholds_hit(t("2026-12-26T12:00"), now), ["3d"]);
        assert_eq!(thresholds_hit(t("2026-12-23T13:00"), now), ["3d", "1d", "3h", "1h"]);
        assert_eq!(thresholds_hit(now, now).len(), 5);
    }

    #[test]
    fn unix_round_trip() {
        let d = t("2026-12-23T07:20");
        assert_eq!(from_unix(to_unix(d)), Some(d));
    }
}
