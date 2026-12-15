//! Calendar-based task calculation. All dates use the task's saved IANA zone.
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Utc};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Once,
    Daily,
    Weekly,
    Biweekly,
    Monthly,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CalendarSchedule {
    pub frequency: Frequency,
    /// ISO date, also the anchor for weekdays, alternate weeks and month days.
    pub start_date: String,
    /// Local wall-clock time in HH:MM format.
    pub time: String,
    pub zone: String,
}

impl CalendarSchedule {
    /// Shift one scheduled instant to the first business date at the same
    /// local wall-clock time. An invalid DST wall time is skipped to the next
    /// business date instead of silently changing the requested time.
    pub fn roll_to_business_day(
        &self,
        scheduled: i64,
        business: &crate::business_calendar::BusinessCalendar,
    ) -> Result<i64, String> {
        roll_instant_to_business_day(&self.zone, scheduled, business)
    }
}

/// Preserve the original instant's local time, including seconds, when shifted.
pub fn roll_instant_to_business_day(
    zone: &str,
    scheduled: i64,
    business: &crate::business_calendar::BusinessCalendar,
) -> Result<i64, String> {
    let instant = chrono::DateTime::<Utc>::from_timestamp(scheduled, 0)
        .ok_or("Invalid schedule timestamp")?;
    let local = crate::macro_clock::at(zone, instant).map_err(str::to_owned)?;
    let mut date =
        NaiveDate::parse_from_str(&local.today, "%Y-%m-%d").map_err(|_| "Invalid schedule date")?;
    if business.day(date) == crate::business_calendar::Day::Business {
        return Ok(scheduled);
    }
    let time = NaiveDateTime::parse_from_str(&local.now, "%Y-%m-%d %H:%M:%S")
        .map_err(|_| "Invalid schedule time")?
        .time();
    let (canonical, data) = jiff_tzdb::get(zone).ok_or("Invalid schedule time zone")?;
    if canonical != zone {
        return Err("Invalid schedule time zone".into());
    }
    let tz = jiff::tz::TimeZone::tzif(canonical, data).map_err(|_| "Invalid schedule time zone")?;
    for _ in 0..=366 {
        date = business.on_or_after(date).map_err(str::to_owned)?;
        let naive = NaiveDateTime::new(date, time);
        let civil: jiff::civil::DateTime = naive
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string()
            .parse()
            .map_err(|_| "Invalid schedule date")?;
        let zoned = civil
            .to_zoned_datetime(tz.clone())
            .map_err(|_| "Cannot calculate schedule")?;
        if zoned.datetime() == civil {
            let adjusted = zoned.timestamp().as_second();
            if adjusted >= scheduled {
                return Ok(adjusted);
            }
        }
        date = date.succ_opt().ok_or("Invalid schedule date")?;
    }
    Err("Cannot calculate next business day".into())
}

impl CalendarSchedule {
    /// Return the first occurrence strictly after `after`. Invalid or missing
    /// local times are skipped; an ambiguous repeated time uses the earlier
    /// occurrence only. Monthly schedules skip months without the anchor day.
    pub fn next_after(&self, after: i64) -> Result<Option<i64>, String> {
        let anchor = NaiveDate::parse_from_str(&self.start_date, "%Y-%m-%d")
            .map_err(|_| "Invalid schedule date")?;
        let time =
            NaiveTime::parse_from_str(&self.time, "%H:%M").map_err(|_| "Invalid schedule time")?;
        if self.start_date != anchor.format("%Y-%m-%d").to_string()
            || self.time != time.format("%H:%M").to_string()
        {
            return Err("Invalid schedule date or time".into());
        }
        let (canonical, data) = jiff_tzdb::get(&self.zone).ok_or("Invalid schedule time zone")?;
        if canonical != self.zone {
            return Err("Invalid schedule time zone".into());
        }
        let tz =
            jiff::tz::TimeZone::tzif(canonical, data).map_err(|_| "Invalid schedule time zone")?;
        let instant = chrono::DateTime::<Utc>::from_timestamp(after, 0)
            .ok_or("Invalid schedule timestamp")?;
        let local = crate::macro_clock::at(&self.zone, instant).map_err(str::to_string)?;
        let local_date = NaiveDate::parse_from_str(&local.today, "%Y-%m-%d")
            .map_err(|_| "Invalid schedule date")?;
        let mut date = if self.frequency == Frequency::Once {
            anchor
        } else {
            anchor.max(local_date.pred_opt().ok_or("Invalid schedule date")?)
        };
        for _ in 0..=400 {
            let days = date.signed_duration_since(anchor).num_days();
            let matches = days >= 0
                && match self.frequency {
                    Frequency::Once => days == 0,
                    Frequency::Daily => true,
                    Frequency::Weekly => days % 7 == 0,
                    Frequency::Biweekly => days % 14 == 0,
                    Frequency::Monthly => date.day() == anchor.day(),
                };
            if matches {
                let naive = NaiveDateTime::new(date, time);
                let civil: jiff::civil::DateTime = naive
                    .format("%Y-%m-%dT%H:%M:%S")
                    .to_string()
                    .parse()
                    .map_err(|_| "Invalid schedule date")?;
                let zoned = civil
                    .to_zoned_datetime(tz.clone())
                    .map_err(|_| "Cannot calculate schedule")?;
                if zoned.datetime() == civil {
                    let seconds = zoned.timestamp().as_second();
                    if seconds > after {
                        return Ok(Some(seconds));
                    }
                }
            }
            if self.frequency == Frequency::Once {
                return Ok(None);
            }
            date = date.succ_opt().ok_or("Invalid schedule date")?;
        }
        Err("Cannot calculate next schedule".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    fn timestamp(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
            .timestamp()
    }
    fn schedule(frequency: Frequency, date: &str, time: &str, zone: &str) -> CalendarSchedule {
        CalendarSchedule {
            frequency,
            start_date: date.into(),
            time: time.into(),
            zone: zone.into(),
        }
    }
    #[test]
    fn once_daily_weekly_and_biweekly_use_the_anchor_date() {
        let now = timestamp(2026, 11, 25, 23, 0);
        for (f, expected) in [
            (Frequency::Once, timestamp(2026, 11, 26, 0, 0)),
            (Frequency::Daily, timestamp(2026, 11, 26, 0, 0)),
            (Frequency::Weekly, timestamp(2026, 11, 26, 0, 0)),
            (Frequency::Biweekly, timestamp(2026, 11, 26, 0, 0)),
        ] {
            let s = schedule(f, "2026-11-26", "09:00", "Asia/Tokyo");
            assert_eq!(s.next_after(now).unwrap(), Some(expected));
        }
        let s = schedule(Frequency::Biweekly, "2026-11-26", "09:00", "Asia/Tokyo");
        assert_eq!(
            s.next_after(timestamp(2026, 11, 26, 0, 0)).unwrap(),
            Some(timestamp(2026, 12, 10, 0, 0))
        );
        assert_eq!(
            schedule(Frequency::Once, "2026-11-26", "09:00", "Asia/Tokyo")
                .next_after(timestamp(2026, 11, 26, 0, 0))
                .unwrap(),
            None
        );
    }
    #[test]
    fn month_end_and_dst_do_not_create_extra_executions() {
        let monthly = schedule(Frequency::Monthly, "2026-01-31", "09:00", "Asia/Tokyo");
        assert_eq!(
            monthly.next_after(timestamp(2026, 1, 31, 0, 0)).unwrap(),
            Some(timestamp(2026, 3, 31, 0, 0))
        );
        let spring = schedule(Frequency::Daily, "2026-03-07", "02:30", "America/New_York");
        assert_eq!(
            spring.next_after(timestamp(2026, 3, 7, 7, 30)).unwrap(),
            Some(timestamp(2026, 3, 9, 6, 30))
        );
        let fall = schedule(Frequency::Daily, "2026-10-31", "01:30", "America/New_York");
        assert_eq!(
            fall.next_after(timestamp(2026, 11, 1, 5, 30)).unwrap(),
            Some(timestamp(2026, 11, 2, 6, 30))
        );
    }
    #[test]
    fn invalid_inputs_are_rejected() {
        assert!(schedule(Frequency::Once, "2026-02-30", "09:00", "UTC")
            .next_after(0)
            .is_err());
        assert!(schedule(Frequency::Once, "2026-01-01", "25:00", "UTC")
            .next_after(0)
            .is_err());
        assert!(
            schedule(Frequency::Once, "2026-01-01", "09:00", "not-a-zone")
                .next_after(0)
                .is_err()
        );
    }
    #[test]
    fn rolls_weekend_and_public_holiday_to_the_next_business_day() {
        let s = schedule(Frequency::Daily, "2026-11-21", "09:00", "Asia/Tokyo");
        let mut b = crate::business_calendar::BusinessCalendar::default();
        b.public_holidays
            .insert(NaiveDate::from_ymd_opt(2026, 11, 23).unwrap());
        for day in [21, 22, 23, 24] {
            assert_eq!(
                s.roll_to_business_day(timestamp(2026, 11, day, 0, 0), &b)
                    .unwrap(),
                timestamp(2026, 11, 24, 0, 0)
            );
        }
        b.manual_dates
            .insert(NaiveDate::from_ymd_opt(2026, 11, 22).unwrap(), true);
        assert_eq!(
            s.roll_to_business_day(timestamp(2026, 11, 21, 0, 0), &b)
                .unwrap(),
            timestamp(2026, 11, 22, 0, 0)
        );
    }
    #[test]
    fn rolling_skips_nonexistent_dst_time() {
        let s = schedule(Frequency::Daily, "2026-03-07", "02:30", "America/New_York");
        let mut b = crate::business_calendar::BusinessCalendar::default();
        b.business_weekdays = [true; 7];
        b.manual_dates
            .insert(NaiveDate::from_ymd_opt(2026, 3, 7).unwrap(), false);
        assert_eq!(
            s.roll_to_business_day(timestamp(2026, 3, 7, 7, 30), &b)
                .unwrap(),
            timestamp(2026, 3, 9, 6, 30)
        );
    }
}
