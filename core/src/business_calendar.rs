//! Business-day rules. Remote holiday data and manual decisions remain separate.
use chrono::{Datelike, NaiveDate};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BusinessCalendar {
    /// Monday=0 through Sunday=6.
    pub business_weekdays: [bool; 7],
    /// Key is `weekday * 5 + week-of-month - 1`.
    pub week_overrides: BTreeMap<u8, bool>,
    /// Public holidays obtained from the configured source.
    pub public_holidays: BTreeSet<NaiveDate>,
    /// Explicit business/holiday decisions, independently maintained.
    pub manual_dates: BTreeMap<NaiveDate, bool>,
    /// When true, the manual decision owns an overlapping holiday.
    pub manual_owns_overlap: BTreeSet<NaiveDate>,
}

impl Default for BusinessCalendar {
    fn default() -> Self {
        Self {
            business_weekdays: [true, true, true, true, true, false, false],
            week_overrides: BTreeMap::new(),
            public_holidays: BTreeSet::new(),
            manual_dates: BTreeMap::new(),
            manual_owns_overlap: BTreeSet::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Day {
    Business,
    Holiday,
    Overlap,
}

/// Time zones are not countries. Infer only unambiguous, explicitly listed
/// zones and otherwise leave holiday selection to the user.
pub fn country_for_zone(zone: &str) -> Option<&'static str> {
    match zone {
        "Asia/Tokyo" => Some("JP"),
        "Europe/Berlin" => Some("DE"),
        "Europe/Paris" => Some("FR"),
        "Europe/Rome" => Some("IT"),
        "Europe/Madrid" => Some("ES"),
        "Europe/Lisbon" => Some("PT"),
        "Europe/Warsaw" => Some("PL"),
        "Europe/Vienna" => Some("AT"),
        "Europe/Prague" => Some("CZ"),
        "Europe/Amsterdam" => Some("NL"),
        "Europe/Brussels" => Some("BE"),
        "Europe/Zurich" => Some("CH"),
        "Europe/Stockholm" => Some("SE"),
        "Europe/Dublin" => Some("IE"),
        _ => None,
    }
}

pub fn system_country() -> Option<&'static str> {
    let zone = jiff::tz::TimeZone::try_system().ok()?;
    country_for_zone(zone.iana_name()?)
}

impl BusinessCalendar {
    pub fn day(&self, date: NaiveDate) -> Day {
        let public = self.public_holidays.contains(&date);
        if let Some(&business) = self.manual_dates.get(&date) {
            if public && !self.manual_owns_overlap.contains(&date) {
                return Day::Overlap;
            }
            if business {
                return Day::Business;
            }
            return Day::Holiday;
        }
        if public {
            return Day::Holiday;
        }
        let weekday = date.weekday().num_days_from_monday() as usize;
        let week = ((date.day() - 1) / 7) as u8;
        if self
            .week_overrides
            .get(&(weekday as u8 * 5 + week))
            .copied()
            .unwrap_or(self.business_weekdays[weekday])
        {
            Day::Business
        } else {
            Day::Holiday
        }
    }

    /// Return the date itself if business, otherwise the next business day.
    /// An unresolved overlapping holiday is safe to treat as a holiday.
    pub fn on_or_after(&self, mut date: NaiveDate) -> Result<NaiveDate, &'static str> {
        for _ in 0..=366 {
            if self.day(date) == Day::Business {
                return Ok(date);
            }
            date = date.succ_opt().ok_or("Invalid business date")?;
        }
        Err("No business day within one year")
    }
}

/// Independently persisted calendar sources. Replacing downloaded holidays
/// never deletes a user's manual settings or weekly rules.
async fn open(path: &Path) -> Result<SqliteConnection, String> {
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(std::time::Duration::from_secs(5)),
    )
    .await
    .map_err(|_| "Cannot open business calendar")?;
    for sql in [
        "CREATE TABLE IF NOT EXISTS business_rules (singleton INTEGER PRIMARY KEY CHECK(singleton=1), weekdays TEXT NOT NULL, week_overrides TEXT NOT NULL)",
        "CREATE TABLE IF NOT EXISTS business_manual_dates (day TEXT PRIMARY KEY, is_business INTEGER NOT NULL CHECK(is_business IN(0,1)), owns_overlap INTEGER NOT NULL CHECK(owns_overlap IN(0,1)))",
        "CREATE TABLE IF NOT EXISTS business_public_holidays (day TEXT PRIMARY KEY, name TEXT NOT NULL)",
        "CREATE TABLE IF NOT EXISTS business_holiday_source (singleton INTEGER PRIMARY KEY CHECK(singleton=1), country TEXT NOT NULL, updated_at TEXT NOT NULL)",
        "CREATE TABLE IF NOT EXISTS business_holiday_preferences (singleton INTEGER PRIMARY KEY CHECK(singleton=1), country TEXT NOT NULL)",
    ] { sqlx::query(sql).execute(&mut db).await.map_err(|_|"Cannot initialize business calendar")?; }
    Ok(db)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Holiday {
    pub date: NaiveDate,
    pub name: String,
}

/// Parse the Japanese Cabinet Office's Shift-JIS CSV. Reject partial or
/// unexpected formats before the previously saved calendar can be replaced.
pub fn parse_japanese_holidays(bytes: &[u8]) -> Result<Vec<Holiday>, String> {
    if bytes.is_empty() || bytes.len() > 1_000_000 {
        return Err("Invalid holiday download size".into());
    }
    let (text, _, errors) = encoding_rs::SHIFT_JIS.decode(bytes);
    if errors {
        return Err("Invalid holiday encoding".into());
    }
    let mut lines = text.lines();
    let header = lines
        .next()
        .ok_or("Invalid holiday header")?
        .trim_start_matches('\u{feff}')
        .trim();
    if header != "国民の祝日・休日月日,国民の祝日・休日名称" {
        return Err("Invalid holiday header".into());
    }
    let mut holidays = Vec::new();
    let mut seen = BTreeSet::new();
    let mut years = BTreeMap::<i32, usize>::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (date, name) = line.split_once(',').ok_or("Invalid holiday row")?;
        if name.contains(',')
            || name.contains('"')
            || name.trim() != name
            || name.is_empty()
            || name.len() > 1024
        {
            return Err("Invalid holiday row".into());
        }
        let date =
            NaiveDate::parse_from_str(date, "%Y/%m/%d").map_err(|_| "Invalid holiday date")?;
        if !seen.insert(date) {
            return Err("Duplicate holiday date".into());
        }
        *years.entry(date.year()).or_default() += 1;
        holidays.push(Holiday {
            date,
            name: name.into(),
        });
    }
    let (&first, _) = years.first_key_value().ok_or("Empty holiday data")?;
    let (&last, &last_count) = years.last_key_value().ok_or("Empty holiday data")?;
    if first != 1955
        || last_count < 10
        || last - first > 500
        || (first..=last).any(|year| !years.contains_key(&year))
    {
        return Err("Incomplete holiday data".into());
    }
    Ok(holidays)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    pub calendar: BusinessCalendar,
    pub holidays: Vec<Holiday>,
    pub country: Option<String>,
    pub updated_at: Option<String>,
    pub selected_country: Option<String>,
}

pub async fn load(path: &Path) -> Result<Snapshot, String> {
    let mut db = open(path).await?;
    let mut tx = db
        .begin()
        .await
        .map_err(|_| "Cannot read business calendar")?;
    let mut calendar = BusinessCalendar::default();
    if let Some(row) =
        sqlx::query("SELECT weekdays,week_overrides FROM business_rules WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read business calendar")?
    {
        let weekdays: String = row.try_get(0).map_err(|_| "Invalid business rules")?;
        let overrides: String = row.try_get(1).map_err(|_| "Invalid business rules")?;
        calendar.business_weekdays =
            serde_json::from_str(&weekdays).map_err(|_| "Invalid business rules")?;
        calendar.week_overrides =
            serde_json::from_str(&overrides).map_err(|_| "Invalid business rules")?;
        if calendar.week_overrides.keys().any(|key| *key >= 35) {
            return Err("Invalid business rules".into());
        }
    }
    for row in sqlx::query("SELECT day,is_business,owns_overlap FROM business_manual_dates")
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| "Cannot read manual dates")?
    {
        let day: String = row.try_get(0).map_err(|_| "Invalid manual date")?;
        let date =
            NaiveDate::parse_from_str(&day, "%Y-%m-%d").map_err(|_| "Invalid manual date")?;
        let business: i64 = row.try_get(1).map_err(|_| "Invalid manual date")?;
        let owner: i64 = row.try_get(2).map_err(|_| "Invalid manual date")?;
        calendar.manual_dates.insert(date, business == 1);
        if owner == 1 {
            calendar.manual_owns_overlap.insert(date);
        }
    }
    let mut holidays = Vec::new();
    for row in sqlx::query("SELECT day,name FROM business_public_holidays ORDER BY day")
        .fetch_all(&mut *tx)
        .await
        .map_err(|_| "Cannot read holidays")?
    {
        let day: String = row.try_get(0).map_err(|_| "Invalid holiday")?;
        let date = NaiveDate::parse_from_str(&day, "%Y-%m-%d").map_err(|_| "Invalid holiday")?;
        let name: String = row.try_get(1).map_err(|_| "Invalid holiday")?;
        calendar.public_holidays.insert(date);
        holidays.push(Holiday { date, name });
    }
    let source =
        sqlx::query("SELECT country,updated_at FROM business_holiday_source WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read holiday source")?;
    let (country, updated_at) = match source {
        Some(row) => (
            Some(row.try_get(0).map_err(|_| "Invalid holiday source")?),
            Some(row.try_get(1).map_err(|_| "Invalid holiday source")?),
        ),
        None => (None, None),
    };
    let selected_country =
        sqlx::query_scalar("SELECT country FROM business_holiday_preferences WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read holiday preferences")?;
    tx.commit()
        .await
        .map_err(|_| "Cannot read business calendar")?;
    Ok(Snapshot {
        calendar,
        holidays,
        country,
        updated_at,
        selected_country,
    })
}

/// Choose a country independently of downloaded data. Empty means manual-only.
/// When changing country, clear only the old feed, never user rules or dates.
pub async fn select_country(path: &Path, country: &str, only_if_unset: bool) -> Result<(), String> {
    if !country.is_empty()
        && (country.len() != 2 || !country.bytes().all(|x| x.is_ascii_uppercase()))
    {
        return Err("Invalid country".into());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock business calendar")?;
    let previous: Option<String> =
        sqlx::query_scalar("SELECT country FROM business_holiday_preferences WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read holiday preferences")?;
    if only_if_unset && previous.is_some() {
        return Ok(());
    }
    let source: Option<String> =
        sqlx::query_scalar("SELECT country FROM business_holiday_source WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read holiday source")?;
    if source
        .as_deref()
        .is_some_and(|existing| existing != country)
    {
        sqlx::query("DELETE FROM business_public_holidays")
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot clear holidays")?;
        sqlx::query("DELETE FROM business_holiday_source")
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot clear holidays")?;
    }
    sqlx::query("INSERT INTO business_holiday_preferences(singleton,country) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET country=excluded.country").bind(country).execute(&mut *tx).await.map_err(|_|"Cannot save holiday preferences")?;
    tx.commit()
        .await
        .map_err(|_| "Cannot save holiday preferences".into())
}

pub async fn save_rules(
    path: &Path,
    weekdays: [bool; 7],
    overrides: &BTreeMap<u8, bool>,
) -> Result<(), String> {
    if overrides.keys().any(|key| *key >= 35) {
        return Err("Invalid business rules".into());
    }
    let mut db = open(path).await?;
    sqlx::query("INSERT INTO business_rules(singleton,weekdays,week_overrides) VALUES(1,?,?) ON CONFLICT(singleton) DO UPDATE SET weekdays=excluded.weekdays,week_overrides=excluded.week_overrides")
        .bind(serde_json::to_string(&weekdays).map_err(|_|"Invalid business rules")?).bind(serde_json::to_string(overrides).map_err(|_|"Invalid business rules")?)
        .execute(&mut db).await.map_err(|_|"Cannot save business rules")?;
    Ok(())
}

/// Returns an overlap error before writing, unless the user chose its owner.
pub async fn save_manual(
    path: &Path,
    date: NaiveDate,
    business: bool,
    owner: Option<&str>,
) -> Result<(), String> {
    if !matches!(owner, None | Some("manual") | Some("public")) {
        return Err("Invalid overlap choice".into());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock business calendar")?;
    let day = date.format("%Y-%m-%d").to_string();
    let public: i64 =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM business_public_holidays WHERE day=?)")
            .bind(&day)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| "Cannot read holidays")?;
    if public == 1 && owner.is_none() {
        return Err("Holiday overlap requires a choice".into());
    }
    if public == 1 && owner == Some("public") {
        sqlx::query("DELETE FROM business_manual_dates WHERE day=?")
            .bind(&day)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot save manual date")?;
    } else {
        sqlx::query("INSERT INTO business_manual_dates(day,is_business,owns_overlap) VALUES(?,?,?) ON CONFLICT(day) DO UPDATE SET is_business=excluded.is_business,owns_overlap=excluded.owns_overlap")
            .bind(&day).bind(business as i64).bind((owner==Some("manual")) as i64).execute(&mut *tx).await.map_err(|_|"Cannot save manual date")?;
    }
    tx.commit()
        .await
        .map_err(|_| "Cannot save manual date".into())
}

pub async fn remove_manual(path: &Path, date: NaiveDate) -> Result<(), String> {
    let mut db = open(path).await?;
    sqlx::query("DELETE FROM business_manual_dates WHERE day=?")
        .bind(date.format("%Y-%m-%d").to_string())
        .execute(&mut db)
        .await
        .map_err(|_| "Cannot remove manual date")?;
    Ok(())
}

pub async fn save_manual_iso(
    path: &Path,
    date: &str,
    business: bool,
    owner: Option<&str>,
) -> Result<(), String> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| "Invalid manual date")?;
    if parsed.format("%Y-%m-%d").to_string() != date {
        return Err("Invalid manual date".into());
    }
    save_manual(path, parsed, business, owner).await
}

pub async fn remove_manual_iso(path: &Path, date: &str) -> Result<(), String> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| "Invalid manual date")?;
    if parsed.format("%Y-%m-%d").to_string() != date {
        return Err("Invalid manual date".into());
    }
    remove_manual(path, parsed).await
}

/// Replace a complete, validated source atomically; failures leave the old data.
pub async fn replace_holidays(
    path: &Path,
    country: &str,
    holidays: &[Holiday],
    updated_at: &str,
) -> Result<(), String> {
    if country.len() != 2
        || !country.bytes().all(|x| x.is_ascii_uppercase())
        || holidays.is_empty()
        || holidays.len() > 10_000
        || updated_at.len() > 64
        || updated_at.is_empty()
    {
        return Err("Invalid holiday source".into());
    }
    let mut dates = BTreeSet::new();
    if holidays
        .iter()
        .any(|h| h.name.trim().is_empty() || h.name.len() > 1024 || !dates.insert(h.date))
    {
        return Err("Invalid holiday data".into());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock business calendar")?;
    let selected: Option<String> =
        sqlx::query_scalar("SELECT country FROM business_holiday_preferences WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read holiday preferences")?;
    if selected.as_deref().is_some_and(|value| value != country) {
        return Err("Holiday country changed during download".into());
    }
    sqlx::query("DELETE FROM business_public_holidays")
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot save holidays")?;
    for h in holidays {
        sqlx::query("INSERT INTO business_public_holidays(day,name) VALUES(?,?)")
            .bind(h.date.format("%Y-%m-%d").to_string())
            .bind(&h.name)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot save holidays")?;
    }
    sqlx::query("INSERT INTO business_holiday_source(singleton,country,updated_at) VALUES(1,?,?) ON CONFLICT(singleton) DO UPDATE SET country=excluded.country,updated_at=excluded.updated_at")
        .bind(country).bind(updated_at).execute(&mut *tx).await.map_err(|_|"Cannot save holiday source")?;
    tx.commit().await.map_err(|_| "Cannot save holidays".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    #[test]
    fn country_detection_never_guesses_ambiguous_zones() {
        assert_eq!(country_for_zone("Asia/Tokyo"), Some("JP"));
        assert_eq!(country_for_zone("Europe/Berlin"), Some("DE"));
        assert_eq!(country_for_zone("UTC"), None);
        assert_eq!(country_for_zone("America/New_York"), None);
        println!(
            "system zone: {:?}, inferred country: {:?}",
            jiff::tz::TimeZone::try_system()
                .ok()
                .and_then(|z| z.iana_name().map(str::to_owned)),
            system_country()
        );
    }
    #[tokio::test]
    async fn changing_country_clears_only_old_feed_and_rejects_late_download() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calendar.db");
        let holiday = Holiday {
            date: d("2027-01-01"),
            name: "New year".into(),
        };
        select_country(&path, "JP", true).await.unwrap();
        replace_holidays(&path, "JP", std::slice::from_ref(&holiday), "123")
            .await
            .unwrap();
        save_manual(&path, d("2027-01-04"), false, None)
            .await
            .unwrap();
        let mut weekdays = BusinessCalendar::default().business_weekdays;
        weekdays[5] = true;
        save_rules(&path, weekdays, &BTreeMap::new()).await.unwrap();
        select_country(&path, "DE", false).await.unwrap();
        select_country(&path, "JP", true).await.unwrap();
        let result = load(&path).await.unwrap();
        assert_eq!(result.selected_country.as_deref(), Some("DE"));
        assert!(result.holidays.is_empty());
        assert_eq!(
            result.calendar.manual_dates.get(&d("2027-01-04")),
            Some(&false)
        );
        assert!(result.calendar.business_weekdays[5]);
        assert!(replace_holidays(&path, "JP", &[holiday], "124")
            .await
            .is_err());
    }
    #[tokio::test]
    async fn business_override_requires_an_explicit_holiday_owner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calendar.db");
        let date = d("2027-01-01");
        let holiday = Holiday {
            date,
            name: "New year".into(),
        };
        replace_holidays(&path, "JP", std::slice::from_ref(&holiday), "123")
            .await
            .unwrap();
        assert!(save_manual(&path, date, true, None).await.is_err());
        save_manual(&path, date, true, Some("manual"))
            .await
            .unwrap();
        assert_eq!(load(&path).await.unwrap().calendar.day(date), Day::Business);
        save_manual(&path, date, true, Some("public"))
            .await
            .unwrap();
        let state = load(&path).await.unwrap();
        assert_eq!(state.calendar.day(date), Day::Holiday);
        assert!(!state.calendar.manual_dates.contains_key(&date));
        // A newly downloaded holiday must not silently override a previously
        // registered business day until its owner has been chosen.
        let later = d("2027-01-04");
        save_manual(&path, later, true, None).await.unwrap();
        replace_holidays(
            &path,
            "JP",
            &[
                holiday,
                Holiday {
                    date: later,
                    name: "Special".into(),
                },
            ],
            "124",
        )
        .await
        .unwrap();
        assert_eq!(load(&path).await.unwrap().calendar.day(later), Day::Overlap);
    }
    #[test]
    fn defaults_and_nth_week_rules_are_independent() {
        let mut c = BusinessCalendar::default();
        assert_eq!(c.day(d("2026-11-28")), Day::Holiday);
        c.week_overrides.insert(5 * 5, true); // first Saturday
        assert_eq!(c.day(d("2026-12-05")), Day::Business);
        assert_eq!(c.day(d("2026-12-12")), Day::Holiday);
        c.business_weekdays = [true; 7];
        assert_eq!(c.day(d("2026-12-12")), Day::Business);
    }
    #[test]
    fn overrides_and_overlap_remain_separate() {
        let mut c = BusinessCalendar::default();
        let day = d("2027-01-01");
        c.public_holidays.insert(day);
        c.manual_dates.insert(day, false);
        assert_eq!(c.day(day), Day::Overlap);
        c.manual_owns_overlap.insert(day);
        assert_eq!(c.day(day), Day::Holiday);
        c.manual_dates.insert(day, true);
        assert_eq!(c.day(day), Day::Business);
        assert!(c.public_holidays.contains(&day));
    }
    #[test]
    fn skip_weekend_and_holiday_and_detect_no_business_day() {
        let mut c = BusinessCalendar::default();
        c.public_holidays.insert(d("2026-11-23"));
        assert_eq!(c.on_or_after(d("2026-11-21")).unwrap(), d("2026-11-24"));
        c.business_weekdays = [false; 7];
        assert!(c.on_or_after(d("2026-11-21")).is_err());
    }
    #[tokio::test]
    async fn persistence_keeps_manual_and_public_sources_independent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calendar.db");
        let day = d("2027-01-01");
        let holiday = Holiday {
            date: day,
            name: "元日".into(),
        };
        save_rules(
            &path,
            [true, true, true, true, true, false, false],
            &BTreeMap::from([(25, true)]),
        )
        .await
        .unwrap();
        save_manual(&path, day, false, None).await.unwrap();
        replace_holidays(
            &path,
            "JP",
            std::slice::from_ref(&holiday),
            "2026-11-27T00:00:00Z",
        )
        .await
        .unwrap();
        let first = load(&path).await.unwrap();
        assert_eq!(first.calendar.day(day), Day::Overlap);
        assert!(save_manual(&path, day, false, None).await.is_err());
        save_manual(&path, day, false, Some("manual"))
            .await
            .unwrap();
        assert_eq!(load(&path).await.unwrap().calendar.day(day), Day::Holiday);
        assert!(
            replace_holidays(&path, "JP", &[holiday.clone(), holiday.clone()], "now")
                .await
                .is_err()
        );
        let after = load(&path).await.unwrap();
        assert_eq!(after.holidays, vec![holiday]);
        assert_eq!(after.calendar.week_overrides.get(&25), Some(&true));
        save_manual(&path, day, true, Some("manual")).await.unwrap();
        assert_eq!(load(&path).await.unwrap().calendar.day(day), Day::Business);
        remove_manual(&path, day).await.unwrap();
        assert_eq!(load(&path).await.unwrap().calendar.day(day), Day::Holiday);
    }
    #[test]
    fn japan_feed_rejects_corruption_and_incomplete_last_year() {
        let header = "国民の祝日・休日月日,国民の祝日・休日名称\n";
        let good = format!(
            "{header}{}",
            (1..=10)
                .map(|day| format!("1955/1/{day},休日{day}\n"))
                .collect::<String>()
        );
        let (encoded, _, _) = encoding_rs::SHIFT_JIS.encode(&good);
        assert_eq!(parse_japanese_holidays(&encoded).unwrap().len(), 10);
        let partial = format!("{good}1956/1/1,元日\n");
        let (encoded, _, _) = encoding_rs::SHIFT_JIS.encode(&partial);
        assert!(parse_japanese_holidays(&encoded).is_err());
        assert!(parse_japanese_holidays(b"<html>error</html>").is_err());
        let duplicate = format!("{good}1955/1/1,元日\n");
        let (encoded, _, _) = encoding_rs::SHIFT_JIS.encode(&duplicate);
        assert!(parse_japanese_holidays(&encoded).is_err());
    }
    #[test]
    fn japan_feed_can_parse_a_downloaded_official_sample() {
        let Ok(path) = std::env::var("VEQSQL_TEST_JAPANESE_HOLIDAYS") else {
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        let holidays = parse_japanese_holidays(&bytes).unwrap();
        assert!(holidays.iter().any(|h| h.date == d("2026-11-23")));
    }
}
