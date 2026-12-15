//! IANA time-zone conversion for future macro execution settings.
//!
//! A caller supplies one already captured UTC instant. This module does not
//! read system-local settings or authorize changing a macro's time zone.
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroClock {
    pub zone: String,
    pub rules_version: &'static str,
    pub today: String,
    pub now: String,
    pub offset_seconds: i32,
}

/// Reject unknown or noncanonical names instead of silently falling back.
pub fn at(zone: &str, instant: DateTime<Utc>) -> Result<MacroClock, &'static str> {
    if zone.is_empty() || zone.len() > 128 || zone.trim() != zone || !zone.is_ascii() {
        return Err("Invalid macro time zone");
    }
    let (canonical, data) = jiff_tzdb::get(zone).ok_or("Invalid macro time zone")?;
    if canonical != zone {
        return Err("Invalid macro time zone");
    }
    let tz =
        jiff::tz::TimeZone::tzif(canonical, data).map_err(|_| "Invalid macro time-zone data")?;
    let local = jiff::Timestamp::from_second(instant.timestamp())
        .map_err(|_| "Invalid macro timestamp")?
        .to_zoned_datetime(tz);
    let value = local.datetime();
    let today = format!(
        "{:04}-{:02}-{:02}",
        value.year(),
        value.month(),
        value.day()
    );
    let now = format!(
        "{today} {:02}:{:02}:{:02}",
        value.hour(),
        value.minute(),
        value.second()
    );
    Ok(MacroClock {
        zone: zone.to_owned(),
        rules_version: jiff_tzdb::VERSION,
        today,
        now,
        offset_seconds: local.offset().seconds(),
    })
}

pub fn available_zones() -> Vec<&'static str> {
    jiff_tzdb::available().collect()
}

pub fn rules_version() -> &'static str {
    jiff_tzdb::VERSION
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn date_boundaries_and_dst_use_the_supplied_instant() {
        let utc = Utc.with_ymd_and_hms(2026, 1, 1, 0, 30, 0).unwrap();
        let tokyo = at("Asia/Tokyo", utc).unwrap();
        let new_york = at("America/New_York", utc).unwrap();
        assert_eq!(
            (
                tokyo.today.as_str(),
                tokyo.now.as_str(),
                tokyo.offset_seconds
            ),
            ("2026-01-01", "2026-01-01 09:30:00", 32400)
        );
        assert_eq!(
            (
                new_york.today.as_str(),
                new_york.now.as_str(),
                new_york.offset_seconds
            ),
            ("2025-12-31", "2025-12-31 19:30:00", -18000)
        );
        let before = at(
            "America/New_York",
            Utc.with_ymd_and_hms(2026, 3, 8, 6, 59, 0).unwrap(),
        )
        .unwrap();
        let after = at(
            "America/New_York",
            Utc.with_ymd_and_hms(2026, 3, 8, 7, 0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (before.now.as_str(), before.offset_seconds),
            ("2026-03-08 01:59:00", -18000)
        );
        assert_eq!(
            (after.now.as_str(), after.offset_seconds),
            ("2026-03-08 03:00:00", -14400)
        );
        let first = at(
            "America/New_York",
            Utc.with_ymd_and_hms(2026, 11, 1, 5, 30, 0).unwrap(),
        )
        .unwrap();
        let second = at(
            "America/New_York",
            Utc.with_ymd_and_hms(2026, 11, 1, 6, 30, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(first.now, second.now);
        assert_ne!(first.offset_seconds, second.offset_seconds);
        let kiritimati = at(
            "Pacific/Kiritimati",
            Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (kiritimati.today.as_str(), kiritimati.offset_seconds),
            ("2026-01-02", 50400)
        );
        // tzdb 2026f: Cuba does not fall back on 2026-11-01.
        let havana = at(
            "America/Havana",
            Utc.with_ymd_and_hms(2026, 11, 1, 6, 30, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (havana.now.as_str(), havana.offset_seconds),
            ("2026-11-01 02:30:00", -14400)
        );
    }
    #[test]
    fn bad_zones_are_rejected_and_utc_is_available() {
        for zone in ["", " UTC", "utc", "Not/AZone", "日本", "UTC\n"] {
            assert!(at(zone, Utc::now()).is_err(), "{zone:?}");
        }
        assert!(available_zones().contains(&"UTC"));
        assert!(!at("UTC", Utc::now()).unwrap().rules_version.is_empty());
    }
}
