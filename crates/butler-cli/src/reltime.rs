//! Relative time in fixed English words, for the text after a date (SPEC-004 FR-29). Alfred has its own
//! (translated) version of the same steps in `ui/app.js`: keep both in line.

/// "just now", "1 minute ago", "2 hours ago", "1 day ago", "3 months ago", "1 year ago". `None` for a time later than
/// `now` (a clock that is behind shows nothing). Both are Unix seconds, so a change of daylight saving changes nothing.
/// A month is 30 days and a year 365 days.
pub fn relative(t: i64, now: i64) -> Option<String> {
    let s = now.checked_sub(t)?;
    let (n, unit) = match s {
        i64::MIN..=-1 => return None,
        0..=59 => return Some("just now".into()),
        60..=3_599 => (s / 60, "minute"),
        3_600..=86_399 => (s / 3_600, "hour"),
        86_400..=2_591_999 => (s / 86_400, "day"),
        2_592_000..=31_535_999 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    Some(format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" }))
}

/// Seconds since 1970 by this computer's clock.
pub fn now() -> i64 {
    // Only a build with the `test-hooks` feature (never the released program) can have its clock set.
    #[cfg(feature = "test-hooks")]
    if let Some(t) = std::env::var("BUTLER_TEST_NOW")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return t;
    }
    jiff::Timestamp::now().as_second()
}

#[cfg(test)]
mod tests {
    use super::relative;
    #[test]
    fn limits() {
        let r = |s: i64| relative(1_000_000 - s, 1_000_000);
        assert_eq!(r(0).as_deref(), Some("just now"));
        assert_eq!(r(59).as_deref(), Some("just now"));
        assert_eq!(r(60).as_deref(), Some("1 minute ago"));
        assert_eq!(r(119).as_deref(), Some("1 minute ago"));
        assert_eq!(r(120).as_deref(), Some("2 minutes ago"));
        assert_eq!(r(3_599).as_deref(), Some("59 minutes ago"));
        assert_eq!(r(3_600).as_deref(), Some("1 hour ago"));
        assert_eq!(r(23 * 3_600).as_deref(), Some("23 hours ago"));
        assert_eq!(r(86_399).as_deref(), Some("23 hours ago"));
        assert_eq!(r(86_400).as_deref(), Some("1 day ago"));
        assert_eq!(r(29 * 86_400).as_deref(), Some("29 days ago"));
        assert_eq!(r(30 * 86_400).as_deref(), Some("1 month ago"));
        assert_eq!(r(364 * 86_400).as_deref(), Some("12 months ago"));
        assert_eq!(r(365 * 86_400).as_deref(), Some("1 year ago"));
        assert_eq!(r(800 * 86_400).as_deref(), Some("2 years ago"));
    }
    #[test]
    fn future_has_none() {
        assert_eq!(relative(1_000_001, 1_000_000), None);
        assert_eq!(relative(i64::MAX, i64::MIN), None);
    }
    #[test]
    fn daylight_saving_does_not_matter() {
        // 23 h 00 min of real time across a clock change is still "23 hours ago": only seconds count.
        assert_eq!(relative(0, 23 * 3_600).as_deref(), Some("23 hours ago"));
    }
}
