//! Storage for scheduled macro tasks. This module does not run tasks.
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::{path::Path, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskLimit {
    Free,
    Unlimited,
}

/// Resolve scheduled execution against the current entitlement, not the edition
/// that happened to be active when a task was created. An absent selection
/// deliberately enables nothing if several tasks exist.
pub fn can_run(
    limit: TaskLimit,
    task_id: &str,
    registered_ids: &[String],
    selected: Option<&str>,
) -> bool {
    if !registered_ids.iter().any(|id| id == task_id) {
        return false;
    }
    match limit {
        TaskLimit::Unlimited => true,
        TaskLimit::Free if registered_ids.len() == 1 => true,
        TaskLimit::Free => selected == Some(task_id),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Task {
    pub id: String,
    pub macro_id: String,
    pub interval_seconds: i64,
}

async fn open(path: &Path) -> Result<SqliteConnection, String> {
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5)),
    )
    .await
    .map_err(|_| "Cannot open task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule (id TEXT PRIMARY KEY NOT NULL, macro_id TEXT NOT NULL, interval_seconds INTEGER NOT NULL CHECK(interval_seconds >= 60))")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule_due (id TEXT PRIMARY KEY NOT NULL, next_at INTEGER NOT NULL)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule_selection (singleton INTEGER PRIMARY KEY CHECK(singleton=1), task_id TEXT NOT NULL)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule_binding (id TEXT PRIMARY KEY NOT NULL, approval_tag BLOB NOT NULL)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule_calendar (id TEXT PRIMARY KEY NOT NULL, specification TEXT NOT NULL)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule_business (id TEXT PRIMARY KEY NOT NULL, base_at INTEGER NOT NULL)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_schedule_business_interval (id TEXT PRIMARY KEY NOT NULL, zone TEXT NOT NULL)")
        .execute(&mut db).await.map_err(|_| "Cannot initialize task store")?;
    Ok(db)
}

/// Add a task atomically. The caller must obtain the limit from a trusted entitlement provider.
pub async fn add(
    path: &Path,
    task: &Task,
    limit: TaskLimit,
    approval_tag: &[u8],
) -> Result<(), String> {
    add_with_calendar(path, task, limit, approval_tag, None).await
}

pub async fn add_with_calendar(
    path: &Path,
    task: &Task,
    limit: TaskLimit,
    approval_tag: &[u8],
    calendar: Option<&crate::macro_calendar::CalendarSchedule>,
) -> Result<(), String> {
    add_with_business(path, task, limit, approval_tag, calendar, None, None).await
}

pub async fn add_with_business(
    path: &Path,
    task: &Task,
    limit: TaskLimit,
    approval_tag: &[u8],
    calendar: Option<&crate::macro_calendar::CalendarSchedule>,
    business: Option<&crate::business_calendar::BusinessCalendar>,
    interval_zone: Option<&str>,
) -> Result<(), String> {
    // The per-task OS lock uses the "task:" prefix and has a 256-byte limit.
    if task.id.trim().is_empty()
        || task.id.len() > 251
        || task.id.chars().any(char::is_control)
        || task.macro_id.trim().is_empty()
        || task.macro_id.len() > 256
        || task.interval_seconds < 60
        || approval_tag.len() != 32
    {
        return Err("Invalid task".into());
    }
    if business.is_some() && calendar.is_none() && interval_zone.is_none() {
        return Err("Business-day interval requires a time zone".into());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock task store")?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM macro_schedule")
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| "Cannot count tasks")?;
    if limit == TaskLimit::Free && count >= 1 {
        return Err("Free task limit reached".into());
    }
    sqlx::query("INSERT INTO macro_schedule(id, macro_id, interval_seconds) VALUES(?,?,?)")
        .bind(&task.id)
        .bind(&task.macro_id)
        .bind(task.interval_seconds)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot add task")?;
    sqlx::query("INSERT INTO macro_schedule_binding(id,approval_tag) VALUES(?,?)")
        .bind(&task.id)
        .bind(approval_tag)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot add task")?;
    if let Some(calendar) = calendar {
        let now = chrono::Utc::now().timestamp();
        let base = calendar
            .next_after(now)?
            .ok_or("Scheduled date is in the past")?;
        let next = match business {
            Some(rules) => calendar.roll_to_business_day(base, rules)?,
            None => base,
        };
        let specification = serde_json::to_string(calendar).map_err(|_| "Invalid schedule")?;
        sqlx::query("INSERT INTO macro_schedule_calendar(id,specification) VALUES(?,?)")
            .bind(&task.id)
            .bind(specification)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot add task")?;
        sqlx::query("INSERT INTO macro_schedule_due(id,next_at) VALUES(?,?)")
            .bind(&task.id)
            .bind(next)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot add task")?;
        if business.is_some() {
            sqlx::query("INSERT INTO macro_schedule_business(id,base_at) VALUES(?,?)")
                .bind(&task.id)
                .bind(base)
                .execute(&mut *tx)
                .await
                .map_err(|_| "Cannot add task")?;
        }
    } else if let (Some(rules), Some(zone)) = (business, interval_zone) {
        let base = chrono::Utc::now()
            .timestamp()
            .checked_add(task.interval_seconds)
            .ok_or("Invalid clock")?;
        let next = crate::macro_calendar::roll_instant_to_business_day(zone, base, rules)?;
        sqlx::query("INSERT INTO macro_schedule_business(id,base_at) VALUES(?,?)")
            .bind(&task.id)
            .bind(base)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot add task")?;
        sqlx::query("INSERT INTO macro_schedule_business_interval(id,zone) VALUES(?,?)")
            .bind(&task.id)
            .bind(zone)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot add task")?;
        sqlx::query("INSERT INTO macro_schedule_due(id,next_at) VALUES(?,?)")
            .bind(&task.id)
            .bind(next)
            .execute(&mut *tx)
            .await
            .map_err(|_| "Cannot add task")?;
    }
    tx.commit().await.map_err(|_| "Cannot save task".into())
}

pub async fn list(path: &Path) -> Result<Vec<Task>, String> {
    let mut db = open(path).await?;
    let rows = sqlx::query("SELECT id,macro_id,interval_seconds FROM macro_schedule ORDER BY id")
        .fetch_all(&mut db)
        .await
        .map_err(|_| "Cannot list tasks")?;
    rows.into_iter()
        .map(|r| {
            Ok(Task {
                id: r.try_get("id").map_err(|_| "Invalid task")?,
                macro_id: r.try_get("macro_id").map_err(|_| "Invalid task")?,
                interval_seconds: r.try_get("interval_seconds").map_err(|_| "Invalid task")?,
            })
        })
        .collect()
}

pub async fn calendars(
    path: &Path,
) -> Result<std::collections::BTreeMap<String, crate::macro_calendar::CalendarSchedule>, String> {
    let mut db = open(path).await?;
    let rows = sqlx::query("SELECT id,specification FROM macro_schedule_calendar")
        .fetch_all(&mut db)
        .await
        .map_err(|_| "Cannot read task schedules")?;
    rows.into_iter()
        .map(|row| {
            let id: String = row.try_get("id").map_err(|_| "Invalid task schedule")?;
            let specification: String = row
                .try_get("specification")
                .map_err(|_| "Invalid task schedule")?;
            Ok((
                id,
                serde_json::from_str(&specification).map_err(|_| "Invalid task schedule")?,
            ))
        })
        .collect()
}

#[derive(Debug, serde::Serialize)]
pub struct BusinessPlan {
    pub base_at: Option<i64>,
    pub next_at: Option<i64>,
    pub zone: String,
    pub available: bool,
    pub completed: bool,
}

/// Preview the next business occurrence against the latest calendar without
/// changing the scheduler's cursor. Failed calculations are not shown as dates.
pub async fn business_plans(
    path: &Path,
    business: Option<&crate::business_calendar::BusinessCalendar>,
) -> Result<std::collections::BTreeMap<String, BusinessPlan>, String> {
    let mut db = open(path).await?;
    let rows=sqlx::query("SELECT b.id,b.base_at,c.specification,i.zone FROM macro_schedule_business b LEFT JOIN macro_schedule_calendar c ON c.id=b.id LEFT JOIN macro_schedule_business_interval i ON i.id=b.id").fetch_all(&mut db).await.map_err(|_|"Cannot read business schedules")?;
    let mut plans = std::collections::BTreeMap::new();
    for row in rows {
        let id: String = row.try_get(0).map_err(|_| "Invalid business schedule")?;
        let base: i64 = row.try_get(1).map_err(|_| "Invalid business schedule")?;
        let spec: Option<String> = row.try_get(2).map_err(|_| "Invalid business schedule")?;
        let interval_zone: Option<String> =
            row.try_get(3).map_err(|_| "Invalid business schedule")?;
        let zone = match spec {
            Some(text) => {
                serde_json::from_str::<crate::macro_calendar::CalendarSchedule>(&text)
                    .map_err(|_| "Invalid business schedule")?
                    .zone
            }
            None => interval_zone.ok_or("Invalid business schedule")?,
        };
        let completed = base == i64::MAX;
        let next = if completed {
            None
        } else {
            business.and_then(|rules| {
                crate::macro_calendar::roll_instant_to_business_day(&zone, base, rules).ok()
            })
        };
        plans.insert(
            id,
            BusinessPlan {
                base_at: (!completed).then_some(base),
                next_at: next,
                zone,
                available: completed || next.is_some(),
                completed,
            },
        );
    }
    Ok(plans)
}

/// Removing a task does not touch the macro registration, file or history.
pub async fn remove(path: &Path, id: &str) -> Result<bool, String> {
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock task store")?;
    let result = sqlx::query("DELETE FROM macro_schedule WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    sqlx::query("DELETE FROM macro_schedule_due WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    sqlx::query("DELETE FROM macro_schedule_binding WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    sqlx::query("DELETE FROM macro_schedule_calendar WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    sqlx::query("DELETE FROM macro_schedule_business WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    sqlx::query("DELETE FROM macro_schedule_business_interval WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    sqlx::query("DELETE FROM macro_schedule_selection WHERE task_id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot remove task")?;
    tx.commit().await.map_err(|_| "Cannot remove task")?;
    Ok(result.rows_affected() == 1)
}

/// Choose the single enabled task when the entitlement falls back to Free.
pub async fn select_free(path: &Path, id: &str) -> Result<(), String> {
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock task store")?;
    let exists: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM macro_schedule WHERE id=?)")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| "Cannot read task")?;
    if exists != 1 {
        return Err("Task not found".into());
    }
    sqlx::query("INSERT INTO macro_schedule_selection(singleton,task_id) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET task_id=excluded.task_id")
        .bind(id).execute(&mut *tx).await.map_err(|_| "Cannot select task")?;
    tx.commit().await.map_err(|_| "Cannot select task".into())
}

pub async fn selected_free(path: &Path) -> Result<Option<String>, String> {
    let mut db = open(path).await?;
    sqlx::query_scalar("SELECT task_id FROM macro_schedule_selection WHERE singleton=1")
        .fetch_optional(&mut db)
        .await
        .map_err(|_| "Cannot read task selection".into())
}

/// Clear deadlines only when starting the sole scheduler; missed runs are skipped.
pub async fn reset_deadlines(path: &Path) -> Result<(), String> {
    let mut db = open(path).await?;
    sqlx::query("DELETE FROM macro_schedule_due WHERE id NOT IN (SELECT id FROM macro_schedule_calendar) AND id NOT IN (SELECT id FROM macro_schedule_business)").execute(&mut db).await.map_err(|_| "Cannot reset task clock")?;
    Ok(())
}

/// Claim a due task at most once across processes. On first observation, set
/// its deadline instead of running it immediately. A delayed poll produces one
/// claim, not a replay of all missed intervals. This does not execute a macro.
/// `missed` means the deadline passed beyond the polling grace period. The
/// caller must record the skip and must not execute the macro.
pub struct ClaimedTask {
    pub task: Task,
    pub approval_tag: Vec<u8>,
    pub missed: bool,
}

pub async fn claim_due(
    path: &Path,
    id: &str,
    now: i64,
    limit: TaskLimit,
) -> Result<Option<ClaimedTask>, String> {
    claim_due_with_business(path, id, now, limit, None).await
}

pub async fn claim_due_with_business(
    path: &Path,
    id: &str,
    now: i64,
    limit: TaskLimit,
    business: Option<&crate::business_calendar::BusinessCalendar>,
) -> Result<Option<ClaimedTask>, String> {
    if now < 0 {
        return Err("Invalid clock".into());
    }
    let mut db = open(path).await?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot lock task store")?;
    let row = sqlx::query("SELECT macro_id,interval_seconds FROM macro_schedule WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| "Cannot read task")?;
    let Some(row) = row else {
        return Ok(None);
    };
    let tag: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT approval_tag FROM macro_schedule_binding WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read task approval")?;
    let tag = tag
        .filter(|value| value.len() == 32)
        .ok_or("Task approval is unavailable")?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM macro_schedule")
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| "Cannot count tasks")?;
    let selected: Option<String> =
        sqlx::query_scalar("SELECT task_id FROM macro_schedule_selection WHERE singleton=1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read task selection")?;
    if limit == TaskLimit::Free && count > 1 && selected.as_deref() != Some(id) {
        return Ok(None);
    }
    let macro_id: String = row.try_get("macro_id").map_err(|_| "Invalid task")?;
    let interval: i64 = row
        .try_get("interval_seconds")
        .map_err(|_| "Invalid task")?;
    let specification: Option<String> =
        sqlx::query_scalar("SELECT specification FROM macro_schedule_calendar WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read task schedule")?;
    let base: Option<i64> =
        sqlx::query_scalar("SELECT base_at FROM macro_schedule_business WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read business schedule")?;
    let interval_zone: Option<String> =
        sqlx::query_scalar("SELECT zone FROM macro_schedule_business_interval WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read business schedule")?;
    let calendar = if let Some(specification) = specification {
        let calendar: crate::macro_calendar::CalendarSchedule =
            serde_json::from_str(&specification).map_err(|_| "Invalid task schedule")?;
        Some(calendar)
    } else {
        None
    };
    let mut existing: Option<i64> =
        sqlx::query_scalar("SELECT next_at FROM macro_schedule_due WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| "Cannot read task clock")?;
    if let Some(base) = base {
        let rules = business.ok_or("Business calendar is unavailable")?;
        let adjusted = if base == i64::MAX {
            i64::MAX
        } else if let Some(calendar) = calendar.as_ref() {
            calendar.roll_to_business_day(base, rules)?
        } else {
            crate::macro_calendar::roll_instant_to_business_day(
                interval_zone
                    .as_deref()
                    .ok_or("Invalid business schedule")?,
                base,
                rules,
            )?
        };
        if existing != Some(adjusted) {
            sqlx::query("INSERT INTO macro_schedule_due(id,next_at) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET next_at=excluded.next_at").bind(id).bind(adjusted).execute(&mut *tx).await.map_err(|_|"Cannot update task clock")?;
            existing = Some(adjusted);
        }
    }
    let due = existing.is_some_and(|at| at <= now);
    // A normal poll runs every five seconds. A substantially later observation
    // (for example after system sleep) is not a request to replay the task.
    let missed = existing.is_some_and(|at| now.saturating_sub(at) > 15 && at <= now);
    if existing.is_none() || due {
        let next = if let Some(calendar) = calendar.as_ref() {
            if base.is_some() {
                let rules = business.ok_or("Business calendar is unavailable")?;
                // Skip all base occurrences that coalesce into the just-fired
                // business-day instant. One task executes at most once there.
                let next_base = calendar
                    .next_after(now.max(existing.unwrap_or(now)))?
                    .unwrap_or(i64::MAX);
                sqlx::query("UPDATE macro_schedule_business SET base_at=? WHERE id=?")
                    .bind(next_base)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| "Cannot update business schedule")?;
                if next_base == i64::MAX {
                    i64::MAX
                } else {
                    calendar.roll_to_business_day(next_base, rules)?
                }
            } else {
                calendar.next_after(now)?.unwrap_or(i64::MAX)
            }
        } else if base.is_some() {
            let rules = business.ok_or("Business calendar is unavailable")?;
            let zone = interval_zone
                .as_deref()
                .ok_or("Invalid business schedule")?;
            let next_base = now.checked_add(interval).ok_or("Invalid clock")?;
            sqlx::query("UPDATE macro_schedule_business SET base_at=? WHERE id=?")
                .bind(next_base)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|_| "Cannot update business schedule")?;
            crate::macro_calendar::roll_instant_to_business_day(zone, next_base, rules)?
        } else {
            now.checked_add(interval).ok_or("Invalid clock")?
        };
        sqlx::query("INSERT INTO macro_schedule_due(id,next_at) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET next_at=excluded.next_at")
            .bind(id).bind(next).execute(&mut *tx).await.map_err(|_| "Cannot update task clock")?;
    }
    tx.commit().await.map_err(|_| "Cannot update task clock")?;
    Ok(due.then(|| ClaimedTask {
        task: Task {
            id: id.into(),
            macro_id,
            interval_seconds: interval,
        },
        approval_tag: tag,
        missed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(id: &str) -> Task {
        Task {
            id: id.into(),
            macro_id: "macro".into(),
            interval_seconds: 60,
        }
    }
    #[tokio::test]
    async fn free_limit_is_atomic_and_unlimited_tasks_survive_downgrade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        let first = task("a");
        let second = task("b");
        let (a, b) = tokio::join!(
            add(&path, &first, TaskLimit::Free, &[9; 32]),
            add(&path, &second, TaskLimit::Free, &[9; 32])
        );
        assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1);
        add(&path, &task("c"), TaskLimit::Unlimited, &[9; 32])
            .await
            .unwrap();
        assert_eq!(list(&path).await.unwrap().len(), 2);
        assert!(add(&path, &task("d"), TaskLimit::Free, &[9; 32])
            .await
            .is_err());
        let entries = list(&path).await.unwrap();
        for entry in entries {
            assert!(remove(&path, &entry.id).await.unwrap());
        }
        add(&path, &task("d"), TaskLimit::Free, &[9; 32])
            .await
            .unwrap();
    }

    #[test]
    fn downgraded_free_requires_selection_without_removing_tasks() {
        let ids = vec!["a".to_string(), "b".to_string()];
        assert!(!can_run(TaskLimit::Free, "a", &ids, None));
        assert!(can_run(TaskLimit::Free, "a", &ids, Some("a")));
        assert!(!can_run(TaskLimit::Free, "b", &ids, Some("a")));
        assert!(can_run(TaskLimit::Unlimited, "b", &ids, None));
        assert!(!can_run(TaskLimit::Unlimited, "c", &ids, None));
    }

    #[tokio::test]
    async fn claims_are_atomic_skip_missed_intervals_and_reset_on_removal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        add(&path, &task("a"), TaskLimit::Free, &[9; 32])
            .await
            .unwrap();
        assert!(claim_due(&path, "a", 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(claim_due(&path, "a", 159, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        let (a, b) = tokio::join!(
            claim_due(&path, "a", 160, TaskLimit::Free),
            claim_due(&path, "a", 160, TaskLimit::Free)
        );
        assert_eq!(a.unwrap().is_some() as u8 + b.unwrap().is_some() as u8, 1);
        assert!(
            claim_due(&path, "a", 1000, TaskLimit::Free)
                .await
                .unwrap()
                .unwrap()
                .missed
        );
        assert!(claim_due(&path, "a", 1000, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        remove(&path, "a").await.unwrap();
        add(&path, &task("a"), TaskLimit::Free, &[9; 32])
            .await
            .unwrap();
        assert!(claim_due(&path, "a", 2000, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn backward_clock_does_not_repeat_an_interval_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        add(&path, &task("a"), TaskLimit::Free, &[9; 32]).await.unwrap();
        assert!(claim_due(&path, "a", 100, TaskLimit::Free).await.unwrap().is_none());
        assert!(claim_due(&path, "a", 160, TaskLimit::Free).await.unwrap().is_some());
        for now in [100, 159, 160, 219] {
            assert!(claim_due(&path, "a", now, TaskLimit::Free).await.unwrap().is_none(), "repeated at {now}");
        }
        assert!(claim_due(&path, "a", 220, TaskLimit::Free).await.unwrap().is_some());
        assert!(claim_due(&path, "a", 160, TaskLimit::Free).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn free_selection_is_checked_with_claim_in_same_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        add(&path, &task("a"), TaskLimit::Unlimited, &[9; 32])
            .await
            .unwrap();
        add(&path, &task("b"), TaskLimit::Unlimited, &[9; 32])
            .await
            .unwrap();
        assert!(claim_due(&path, "a", 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        select_free(&path, "b").await.unwrap();
        assert!(claim_due(&path, "a", 200, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        select_free(&path, "a").await.unwrap();
        assert!(claim_due(&path, "a", 200, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(claim_due(&path, "a", 260, TaskLimit::Free)
            .await
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn task_names_must_fit_the_execution_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        assert!(add(
            &path,
            &task(&"a".repeat(252)),
            TaskLimit::Unlimited,
            &[9; 32]
        )
        .await
        .is_err());
        assert!(
            add(&path, &task("bad\nname"), TaskLimit::Unlimited, &[9; 32])
                .await
                .is_err()
        );
        add(
            &path,
            &task(&"a".repeat(251)),
            TaskLimit::Unlimited,
            &[9; 32],
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn late_deadlines_are_recorded_as_missed_instead_of_executed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        add(&path, &task("a"), TaskLimit::Free, &[9; 32])
            .await
            .unwrap();
        assert!(claim_due(&path, "a", 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(
            !claim_due(&path, "a", 175, TaskLimit::Free)
                .await
                .unwrap()
                .unwrap()
                .missed
        );
        assert!(
            claim_due(&path, "a", 251, TaskLimit::Free)
                .await
                .unwrap()
                .unwrap()
                .missed
        );
        assert!(claim_due(&path, "a", 251, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn scheduler_restart_preserves_tasks_and_skips_downtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        add(&path, &task("a"), TaskLimit::Unlimited, &[9; 32])
            .await
            .unwrap();
        add(&path, &task("b"), TaskLimit::Unlimited, &[8; 32])
            .await
            .unwrap();
        select_free(&path, "b").await.unwrap();
        assert!(claim_due(&path, "b", 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        reset_deadlines(&path).await.unwrap();
        assert_eq!(list(&path).await.unwrap().len(), 2);
        assert!(claim_due(&path, "a", 1000, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(claim_due(&path, "b", 1000, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(claim_due(&path, "b", 1059, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        let claim = claim_due(&path, "b", 1060, TaskLimit::Free)
            .await
            .unwrap()
            .unwrap();
        assert!(!claim.missed);
        assert_eq!(claim.approval_tag, vec![8; 32]);
    }

    #[tokio::test]
    async fn calendar_task_survives_restart_and_runs_at_most_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        let next = chrono::Utc::now() + chrono::Duration::days(1);
        let calendar = crate::macro_calendar::CalendarSchedule {
            frequency: crate::macro_calendar::Frequency::Once,
            start_date: next.format("%Y-%m-%d").to_string(),
            time: next.format("%H:%M").to_string(),
            zone: "UTC".into(),
        };
        let due = calendar
            .next_after(chrono::Utc::now().timestamp())
            .unwrap()
            .unwrap();
        add_with_calendar(
            &path,
            &task("a"),
            TaskLimit::Free,
            &[9; 32],
            Some(&calendar),
        )
        .await
        .unwrap();
        assert_eq!(calendars(&path).await.unwrap().get("a"), Some(&calendar));
        reset_deadlines(&path).await.unwrap();
        assert!(claim_due(&path, "a", due - 1, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        let (a, b) = tokio::join!(
            claim_due(&path, "a", due, TaskLimit::Free),
            claim_due(&path, "a", due, TaskLimit::Free)
        );
        assert_eq!(a.unwrap().is_some() as u8 + b.unwrap().is_some() as u8, 1);
        assert!(claim_due(&path, "a", due + 100, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(remove(&path, "a").await.unwrap());
        assert!(calendars(&path).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn missed_calendar_run_is_not_replayed_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        let tomorrow = chrono::Utc::now() + chrono::Duration::days(1);
        let calendar = crate::macro_calendar::CalendarSchedule {
            frequency: crate::macro_calendar::Frequency::Daily,
            start_date: tomorrow.format("%Y-%m-%d").to_string(),
            time: tomorrow.format("%H:%M").to_string(),
            zone: "UTC".into(),
        };
        let due = calendar
            .next_after(chrono::Utc::now().timestamp())
            .unwrap()
            .unwrap();
        add_with_calendar(
            &path,
            &task("a"),
            TaskLimit::Free,
            &[9; 32],
            Some(&calendar),
        )
        .await
        .unwrap();
        reset_deadlines(&path).await.unwrap();
        assert!(
            claim_due(&path, "a", due + 30, TaskLimit::Free)
                .await
                .unwrap()
                .unwrap()
                .missed
        );
        assert!(claim_due(&path, "a", due + 31, TaskLimit::Free)
            .await
            .unwrap()
            .is_none());
        assert!(
            !claim_due(&path, "a", due + 86400, TaskLimit::Free)
                .await
                .unwrap()
                .unwrap()
                .missed
        );
    }
    #[tokio::test]
    async fn business_rollover_deduplicates_and_respects_changed_rules() {
        use chrono::TimeZone;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        let future = chrono::Utc::now() + chrono::Duration::days(10);
        let schedule = crate::macro_calendar::CalendarSchedule {
            frequency: crate::macro_calendar::Frequency::Daily,
            start_date: future.format("%Y-%m-%d").to_string(),
            time: "09:00".into(),
            zone: "UTC".into(),
        };
        let mut business = crate::business_calendar::BusinessCalendar::default();
        add_with_business(
            &path,
            &task("a"),
            TaskLimit::Free,
            &[9; 32],
            Some(&schedule),
            Some(&business),
            None,
        )
        .await
        .unwrap();
        // Anchor the isolated fixture to a known Saturday; no machine clock changes.
        let sat = chrono::Utc
            .with_ymd_and_hms(2030, 1, 5, 9, 0, 0)
            .unwrap()
            .timestamp();
        let mut db = open(&path).await.unwrap();
        let spec = crate::macro_calendar::CalendarSchedule {
            frequency: crate::macro_calendar::Frequency::Daily,
            start_date: "2030-01-05".into(),
            time: "09:00".into(),
            zone: "UTC".into(),
        };
        sqlx::query("UPDATE macro_schedule_calendar SET specification=? WHERE id='a'")
            .bind(serde_json::to_string(&spec).unwrap())
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query("UPDATE macro_schedule_business SET base_at=? WHERE id='a'")
            .bind(sat)
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query("UPDATE macro_schedule_due SET next_at=? WHERE id='a'")
            .bind(sat)
            .execute(&mut db)
            .await
            .unwrap();
        drop(db);
        let preview = business_plans(&path, Some(&business)).await.unwrap();
        assert_eq!(preview["a"].base_at, Some(sat));
        assert_eq!(preview["a"].next_at, Some(sat + 2 * 86400));
        assert!(!business_plans(&path, None).await.unwrap()["a"].available);
        assert!(claim_due(&path, "a", sat, TaskLimit::Free).await.is_err());
        assert!(
            claim_due_with_business(&path, "a", sat, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_none()
        );
        let monday = sat + 2 * 86400;
        assert!(
            claim_due_with_business(&path, "a", monday, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            claim_due_with_business(&path, "a", monday, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_none()
        );
        assert!(claim_due_with_business(
            &path,
            "a",
            monday + 86400,
            TaskLimit::Free,
            Some(&business)
        )
        .await
        .unwrap()
        .is_some());
        // Existing queued events recalculate when individual rules change.
        business
            .manual_dates
            .insert(chrono::NaiveDate::from_ymd_opt(2030, 1, 9).unwrap(), false);
        assert!(claim_due_with_business(
            &path,
            "a",
            monday + 2 * 86400,
            TaskLimit::Free,
            Some(&business)
        )
        .await
        .unwrap()
        .is_none());
    }
    #[tokio::test]
    async fn business_interval_rolls_once_and_resumes_its_interval() {
        use chrono::TimeZone;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schedule.db");
        let business = crate::business_calendar::BusinessCalendar::default();
        add_with_business(
            &path,
            &task("i"),
            TaskLimit::Free,
            &[3; 32],
            None,
            Some(&business),
            Some("UTC"),
        )
        .await
        .unwrap();
        let sat = chrono::Utc
            .with_ymd_and_hms(2030, 1, 5, 9, 0, 37)
            .unwrap()
            .timestamp();
        let monday = sat + 2 * 86400;
        let mut db = open(&path).await.unwrap();
        sqlx::query("UPDATE macro_schedule_business SET base_at=? WHERE id='i'")
            .bind(sat)
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query("UPDATE macro_schedule_due SET next_at=? WHERE id='i'")
            .bind(sat)
            .execute(&mut db)
            .await
            .unwrap();
        drop(db);
        reset_deadlines(&path).await.unwrap();
        assert!(
            claim_due_with_business(&path, "i", sat, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            claim_due_with_business(&path, "i", monday, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            claim_due_with_business(&path, "i", monday, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            claim_due_with_business(&path, "i", monday + 60, TaskLimit::Free, Some(&business))
                .await
                .unwrap()
                .is_some()
        );
    }
}
