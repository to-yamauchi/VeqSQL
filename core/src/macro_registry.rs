//! Persistence for macro approvals. Stored records must be authenticated before use.
use crate::macro_approval::{verify_tag, ApprovalInput};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection},
    Connection, Row,
};
use std::io::Read;
use std::{path::Path, time::Duration};

const MAX_MACRO_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    pub id: String,
    pub path: String,
    pub tag: Vec<u8>,
}

/// An untrusted in-memory snapshot. Its parsed content may be used only to
/// resolve dependencies; it cannot become executable until authenticated.
pub struct MacroSnapshot {
    entry: Registration,
    generation: i64,
    legacy_allowed: bool,
    bytes: Vec<u8>,
    definition: crate::macro_language::MacroDefinition,
}

pub struct VerifiedMacro {
    pub bytes: Vec<u8>,
    pub definition: crate::macro_language::MacroDefinition,
}

impl MacroSnapshot {
    pub fn definition(&self) -> &crate::macro_language::MacroDefinition {
        &self.definition
    }
    pub fn path(&self) -> &str {
        &self.entry.path
    }
    pub fn approval_tag(&self) -> &[u8] {
        &self.entry.tag
    }

    /// Verify the query-bound approval format without falling back to any
    /// legacy tag: otherwise a newly bound query could inherit old authority.
    pub fn verify_bound_for_zone(
        self, key: &[u8], connection_id: &str, connection_config: &[u8],
        queries: &[(&str, &[u8])], zone: &str,
        bindings: &[crate::macro_approval::QueryConnectionBinding<'_>],
    ) -> Result<VerifiedMacro, String> {
        if queries.len() != self.definition.queries.len() || queries.iter()
            .zip(&self.definition.queries).any(|((name, _), expected)| *name != expected) {
            return Err("Macro dependencies do not match its instructions".into());
        }
        let input = ApprovalInput { registration_id: &self.entry.id, macro_path: &self.entry.path,
            macro_bytes: &self.bytes, connection_id, connection_config, queries };
        let clock = crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH).map_err(str::to_owned)?;
        if !crate::macro_approval::verify_bound_generation_tag(key, &input, zone,
            clock.rules_version, self.generation, bindings, &self.entry.tag) {
            return Err("Macro or its dependencies changed; approve it again".into());
        }
        Ok(VerifiedMacro { bytes: self.bytes, definition: self.definition })
    }

    pub fn verify(
        self,
        key: &[u8],
        connection_id: &str,
        connection_config: &[u8],
        queries: &[(&str, &[u8])],
    ) -> Result<VerifiedMacro, String> {
        self.verify_for_zone(key, connection_id, connection_config, queries, "UTC")
    }

    /// A legacy approval can authorize UTC only. Clock-aware approvals must
    /// match both the requested IANA zone and the current rule-data version.
    pub fn verify_for_zone(
        self,
        key: &[u8],
        connection_id: &str,
        connection_config: &[u8],
        queries: &[(&str, &[u8])],
        zone: &str,
    ) -> Result<VerifiedMacro, String> {
        if queries.len() != self.definition.queries.len()
            || queries
                .iter()
                .zip(&self.definition.queries)
                .any(|((name, _), expected)| *name != expected)
        {
            return Err("Macro dependencies do not match its instructions".into());
        }
        let input = ApprovalInput {
            registration_id: &self.entry.id,
            macro_path: &self.entry.path,
            macro_bytes: &self.bytes,
            connection_id,
            connection_config,
            queries,
        };
        let clock =
            crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH).map_err(str::to_owned)?;
        let valid = crate::macro_approval::verify_generation_tag(
            key,
            &input,
            zone,
            clock.rules_version,
            self.generation,
            &self.entry.tag,
        ) || (self.legacy_allowed
            && (crate::macro_approval::verify_clock_tag(
                key,
                &input,
                zone,
                clock.rules_version,
                &self.entry.tag,
            ) || (zone == "UTC" && verify_tag(key, &input, &self.entry.tag))));
        if !valid {
            return Err("Macro or its dependencies changed; approve it again".into());
        }
        Ok(VerifiedMacro {
            bytes: self.bytes,
            definition: self.definition,
        })
    }
}

/// Load and parse exactly once. The result is untrusted until `verify` succeeds.
pub async fn read_snapshot(registry_path: &Path, id: &str) -> Result<MacroSnapshot, String> {
    let mut db = open(registry_path)
        .await
        .map_err(|_| "Cannot open macro registry")?;
    let row=sqlx::query("SELECT r.path,r.tag,coalesce(g.generation,0) AS generation,typeof(coalesce(g.generation,0)) AS generation_type, EXISTS(SELECT 1 FROM macro_revoked_legacy v WHERE v.id=r.id) AS revoked FROM macro_registration r LEFT JOIN macro_approval_generation g ON g.id=r.id WHERE r.id=?")
        .bind(id).fetch_optional(&mut db).await.map_err(|_|"Cannot read macro registration")?.ok_or("Macro is not approved")?;
    let entry = Registration {
        id: id.into(),
        path: row
            .try_get("path")
            .map_err(|_| "Invalid macro registration")?,
        tag: row
            .try_get("tag")
            .map_err(|_| "Invalid macro registration")?,
    };
    let generation: i64 = row
        .try_get("generation")
        .map_err(|_| "Invalid macro registration")?;
    let kind: String = row
        .try_get("generation_type")
        .map_err(|_| "Invalid macro registration")?;
    let revoked: i64 = row
        .try_get("revoked")
        .map_err(|_| "Invalid macro registration")?;
    if entry.id.is_empty()
        || entry.path.is_empty()
        || entry.tag.len() != 32
        || kind != "integer"
        || generation < 0
        || !(0..=1).contains(&revoked)
    {
        return Err("Invalid macro registration".into());
    }
    let file = std::fs::File::open(&entry.path).map_err(|_| "Cannot read macro file")?;
    let mut bytes = Vec::new();
    file.take(MAX_MACRO_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read macro file")?;
    if bytes.len() as u64 > MAX_MACRO_BYTES {
        return Err("Macro file is too large".into());
    }
    let text = crate::macro_language::decode_source(&bytes)?;
    let definition = crate::macro_language::parse(&text)
        .map_err(|error| format!("Invalid macro syntax on line {}: {}", error.line, error.message))?;
    Ok(MacroSnapshot {
        entry,
        generation,
        legacy_allowed: revoked == 0,
        bytes,
        definition,
    })
}

async fn open(path: &Path) -> Result<SqliteConnection, sqlx::Error> {
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(5)),
    )
    .await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_registration (id TEXT PRIMARY KEY, path TEXT NOT NULL, tag BLOB NOT NULL)")
        .execute(&mut db).await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_approval_generation (id TEXT PRIMARY KEY, generation INTEGER NOT NULL CHECK(generation >= 0))")
        .execute(&mut db).await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS macro_revoked_legacy (id TEXT PRIMARY KEY NOT NULL)")
        .execute(&mut db)
        .await?;
    Ok(db)
}

pub(crate) async fn has_approvals(path: &Path) -> Result<bool, String> {
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM macro_registration)")
        .fetch_one(&mut db)
        .await
        .map_err(|_| "Cannot read macro registry".to_owned())
}

/// Replace an approval only after a complete, valid tag is supplied.
#[cfg(test)]
pub(crate) async fn save(path: &Path, entry: &Registration) -> Result<(), String> {
    if entry.id.is_empty()
        || entry.id.len() > 256
        || entry.path.is_empty()
        || entry.path.len() > 32768
        || entry.tag.len() != 32
    {
        return Err("Invalid macro registration".into());
    }
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    sqlx::query("INSERT INTO macro_registration (id, path, tag) VALUES (?, ?, ?) ON CONFLICT(id) DO UPDATE SET path=excluded.path, tag=excluded.tag")
        .bind(&entry.id).bind(&entry.path).bind(&entry.tag).execute(&mut db).await
        .map_err(|_| "Cannot save macro registration")?;
    Ok(())
}

/// A caller must re-read the file and verify its tag with current dependencies.
pub async fn load(path: &Path, id: &str) -> Result<Option<Registration>, String> {
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let row = sqlx::query("SELECT id, path, tag FROM macro_registration WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut db)
        .await
        .map_err(|_| "Cannot read macro registration")?;
    row.map(|row| {
        let entry = Registration {
            id: row
                .try_get("id")
                .map_err(|_| "Invalid macro registration")?,
            path: row
                .try_get("path")
                .map_err(|_| "Invalid macro registration")?,
            tag: row
                .try_get("tag")
                .map_err(|_| "Invalid macro registration")?,
        };
        if entry.id.is_empty() || entry.path.is_empty() || entry.tag.len() != 32 {
            return Err("Invalid macro registration".into());
        }
        Ok(entry)
    })
    .transpose()
    .map_err(str::to_owned)
}

/// Paths already chosen and registered by the user; listing does not approve them.
pub async fn registered_paths(path: &Path) -> Result<Vec<String>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT path FROM macro_registration ORDER BY path LIMIT 10001",
    )
    .fetch_all(&mut db)
    .await
    .map_err(|_| "Cannot read macro registry")?;
    if paths.len() > 10000 {
        return Err("Too many macro files".into());
    }
    Ok(paths)
}

/// Remove only the exact registration the caller reviewed. This primitive is
/// not a complete user-facing revocation workflow: callers must also exclude
/// concurrent execution and invalidate pending approval confirmations.
pub(crate) async fn revoke_if_unchanged(
    path: &Path,
    expected: &Registration,
    expected_generation: i64,
) -> Result<(), String> {
    if !path.is_file()
        || expected.id.is_empty()
        || expected.path.is_empty()
        || expected.tag.len() != 32
    {
        return Err("Macro approval is unavailable".into());
    }
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot revoke macro approval")?;
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT generation,typeof(generation) FROM macro_approval_generation WHERE id=?",
    )
    .bind(&expected.id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| "Cannot read macro approval generation")?;
    let generation = match row {
        None => 0,
        Some((value, kind)) if value >= 0 && kind == "integer" => value,
        _ => return Err("Macro approval generation is unavailable".into()),
    };
    if generation != expected_generation {
        return Err("Macro approval changed; review it again".into());
    }
    let result = sqlx::query("DELETE FROM macro_registration WHERE id=? AND path=? AND tag=?")
        .bind(&expected.id)
        .bind(&expected.path)
        .bind(&expected.tag)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot revoke macro approval")?;
    if result.rows_affected() != 1 {
        return Err("Macro approval changed; review it again".into());
    }
    let bumped=sqlx::query("INSERT INTO macro_approval_generation(id,generation) VALUES(?,1) ON CONFLICT(id) DO UPDATE SET generation=generation+1 WHERE typeof(generation)='integer' AND generation>=0 AND generation<9223372036854775807")
        .bind(&expected.id).execute(&mut *tx).await.map_err(|_|"Cannot revoke macro approval")?;
    if bumped.rows_affected() != 1 {
        return Err("Macro approval generation is unavailable".into());
    }
    sqlx::query("INSERT INTO macro_revoked_legacy(id) VALUES(?) ON CONFLICT(id) DO NOTHING")
        .bind(&expected.id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot revoke macro approval")?;
    tx.commit()
        .await
        .map_err(|_| "Cannot revoke macro approval".to_owned())
}

pub struct RevocationSnapshot {
    registration: Registration,
    generation: i64,
    registry: std::path::PathBuf,
}
impl RevocationSnapshot {
    pub fn name(&self) -> &str {
        &self.registration.id
    }
}

#[derive(serde::Serialize)]
pub struct ApprovalPage {
    pub names: Vec<String>,
    pub next: Option<String>,
}

pub async fn approvals_for_file(
    path: &Path,
    selected_path: &Path,
    after: Option<&str>,
) -> Result<ApprovalPage, String> {
    if !path.is_file() || !selected_path.is_absolute() {
        return Err("Macro approval is unavailable".into());
    }
    if after.is_some_and(|id| id.is_empty() || id.len() > 256 || id.chars().any(char::is_control)) {
        return Err("Invalid macro registration".into());
    }
    let selected = selected_path
        .to_str()
        .ok_or("Macro approval is unavailable")?;
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let mut ids:Vec<String>=sqlx::query_scalar("SELECT id FROM macro_registration WHERE path=? AND (? IS NULL OR id>?) ORDER BY id LIMIT 17").bind(selected).bind(after).bind(after)
        .fetch_all(&mut db).await.map_err(|_|"Cannot read macro registry")?;
    if ids.is_empty() && after.is_none() {
        return Err("Macro is not approved".into());
    }
    if ids
        .iter()
        .any(|id| id.is_empty() || id.len() > 256 || id.chars().any(char::is_control))
    {
        return Err("Invalid macro registration".into());
    }
    let has_more = ids.len() > 16;
    if has_more {
        ids.pop();
    }
    let next = if has_more { ids.last().cloned() } else { None };
    Ok(ApprovalPage { names: ids, next })
}

/// Resolve by the selected file, without trusting or parsing its current text.
/// Multiple approvals for the same path are ambiguous and must not be guessed.
pub async fn prepare_revocation_for_file(
    path: &Path,
    selected_path: &Path,
) -> Result<RevocationSnapshot, String> {
    let page = approvals_for_file(path, selected_path, None).await?;
    if page.names.len() != 1 || page.next.is_some() {
        return Err("Multiple approvals use this file".into());
    }
    prepare_revocation(path, &page.names[0], selected_path).await
}

/// Capture both the exact registration and its generation in one read snapshot.
pub async fn prepare_revocation(
    path: &Path,
    id: &str,
    selected_path: &Path,
) -> Result<RevocationSnapshot, String> {
    if !path.is_file() || id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
        return Err("Macro approval is unavailable".into());
    }
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let mut tx = db.begin().await.map_err(|_| "Cannot read macro registry")?;
    let row = sqlx::query("SELECT path,tag FROM macro_registration WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| "Cannot read macro registry")?
        .ok_or("Macro is not approved")?;
    let registration = Registration {
        id: id.into(),
        path: row
            .try_get("path")
            .map_err(|_| "Invalid macro registration")?,
        tag: row
            .try_get("tag")
            .map_err(|_| "Invalid macro registration")?,
    };
    if registration.tag.len() != 32 || Path::new(&registration.path) != selected_path {
        return Err("The selected file is not the registered macro".into());
    }
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT generation,typeof(generation) FROM macro_approval_generation WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| "Cannot read macro approval generation")?;
    let generation = match row {
        None => 0,
        Some((value, kind)) if value >= 0 && kind == "integer" => value,
        _ => return Err("Macro approval generation is unavailable".into()),
    };
    tx.commit()
        .await
        .map_err(|_| "Cannot read macro registry")?;
    Ok(RevocationSnapshot {
        registration,
        generation,
        registry: path.to_owned(),
    })
}

/// Exclude an active macro for the whole conditional revocation transaction.
pub async fn confirm_revocation(path: &Path, snapshot: RevocationSnapshot) -> Result<(), String> {
    if snapshot.registry != path {
        return Err("Macro approval changed; review it again".into());
    }
    let lock_path = path.to_owned();
    let id = snapshot.registration.id.clone();
    let lock = tokio::task::spawn_blocking(move || crate::macro_run_lock::acquire(&lock_path, &id))
        .await
        .map_err(|_| "Cannot check macro execution lock")?;
    let _held = match lock {
        Ok(lock) => lock,
        Err(crate::macro_run_lock::LockError::Busy) => {
            return Err("Macro is already running".into())
        }
        Err(_) => return Err("Cannot check macro execution lock".into()),
    };
    revoke_if_unchanged(path, &snapshot.registration, snapshot.generation).await
}

/// Capture before presenting a review. A missing generation starts at zero.
pub(crate) async fn approval_generation(path: &Path, id: &str) -> Result<i64, String> {
    if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
        return Err("Invalid macro registration".into());
    }
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT generation,typeof(generation) FROM macro_approval_generation WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&mut db)
    .await
    .map_err(|_| "Cannot read macro approval generation")?;
    match row {
        None => Ok(0),
        Some((value, kind)) if value >= 0 && kind == "integer" => Ok(value),
        _ => Err("Macro approval generation is unavailable".into()),
    }
}

/// The generation check and registration update share one write transaction.
pub(crate) async fn save_if_generation(
    path: &Path,
    entry: &Registration,
    expected_generation: i64,
) -> Result<(), String> {
    if entry.id.is_empty()
        || entry.id.len() > 256
        || entry.path.is_empty()
        || entry.path.len() > 32768
        || entry.tag.len() != 32
        || expected_generation < 0
    {
        return Err("Invalid macro registration".into());
    }
    let mut db = open(path).await.map_err(|_| "Cannot open macro registry")?;
    let mut tx = db
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "Cannot save macro registration")?;
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT generation,typeof(generation) FROM macro_approval_generation WHERE id=?",
    )
    .bind(&entry.id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| "Cannot read macro approval generation")?;
    let actual = match row {
        None => 0,
        Some((value, kind)) if value >= 0 && kind == "integer" => value,
        _ => return Err("Macro approval generation is unavailable".into()),
    };
    if actual != expected_generation || actual == i64::MAX {
        return Err("Macro approval changed; review it again".into());
    }
    sqlx::query("INSERT INTO macro_approval_generation(id,generation) VALUES(?,1) ON CONFLICT(id) DO UPDATE SET generation=generation+1")
        .bind(&entry.id).execute(&mut *tx).await.map_err(|_|"Cannot save macro registration")?;
    // Once this id uses a generation-aware approval, an older process must
    // not replace it with a legacy tag that ignores that generation.
    sqlx::query("INSERT INTO macro_revoked_legacy(id) VALUES(?) ON CONFLICT(id) DO NOTHING")
        .bind(&entry.id)
        .execute(&mut *tx)
        .await
        .map_err(|_| "Cannot save macro registration")?;
    sqlx::query("INSERT INTO macro_registration (id,path,tag) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET path=excluded.path,tag=excluded.tag")
        .bind(&entry.id).bind(&entry.path).bind(&entry.tag).execute(&mut *tx).await.map_err(|_|"Cannot save macro registration")?;
    tx.commit()
        .await
        .map_err(|_| "Cannot save macro registration".to_owned())
}

/// Read once and return the authenticated bytes to the caller for parsing and
/// execution. Reopening the path after verification would allow substitution.
#[cfg(test)]
pub async fn read_verified(
    registry_path: &Path,
    id: &str,
    key: &[u8],
    connection_id: &str,
    connection_config: &[u8],
    queries: &[(&str, &[u8])],
) -> Result<Vec<u8>, String> {
    let entry = load(registry_path, id)
        .await?
        .ok_or("Macro is not approved")?;
    let file = std::fs::File::open(&entry.path).map_err(|_| "Cannot read macro file")?;
    let mut bytes = Vec::new();
    file.take(MAX_MACRO_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read macro file")?;
    if bytes.len() as u64 > MAX_MACRO_BYTES {
        return Err("Macro file is too large".into());
    }
    let input = ApprovalInput {
        registration_id: &entry.id,
        macro_path: &entry.path,
        macro_bytes: &bytes,
        connection_id,
        connection_config,
        queries,
    };
    if !verify_tag(key, &input, &entry.tag) {
        return Err("Macro or its dependencies changed; approve it again".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn invalid_update_cannot_replace_a_saved_approval() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("macros.sqlite");
        let entry = Registration {
            id: "在庫".into(),
            path: "C:/業務/macro.txt".into(),
            tag: vec![1; 32],
        };
        save(&path, &entry).await.unwrap();
        let bad = Registration {
            tag: vec![2],
            ..entry.clone()
        };
        assert!(save(&path, &bad).await.is_err());
        assert_eq!(load(&path, &entry.id).await.unwrap(), Some(entry));
        assert_eq!(load(&path, "missing").await.unwrap(), None);
    }

    #[tokio::test]
    async fn revocation_only_removes_the_exact_reviewed_registration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let first = Registration {
            id: "m".into(),
            path: "C:/one.vqm".into(),
            tag: vec![1; 32],
        };
        let other = Registration {
            id: "other".into(),
            path: "C:/other.vqm".into(),
            tag: vec![3; 32],
        };
        save(&path, &first).await.unwrap();
        save(&path, &other).await.unwrap();
        let changed = Registration {
            path: "C:/two.vqm".into(),
            tag: vec![2; 32],
            ..first.clone()
        };
        save(&path, &changed).await.unwrap();
        assert!(revoke_if_unchanged(&path, &first, 0).await.is_err());
        assert_eq!(load(&path, "m").await.unwrap(), Some(changed.clone()));
        let wrong_tag = Registration {
            tag: vec![9; 32],
            ..changed.clone()
        };
        assert!(revoke_if_unchanged(&path, &wrong_tag, 0).await.is_err());
        revoke_if_unchanged(&path, &changed, 0).await.unwrap();
        assert_eq!(load(&path, "m").await.unwrap(), None);
        assert_eq!(load(&path, "other").await.unwrap(), Some(other));
        assert!(revoke_if_unchanged(&path, &changed, 1).await.is_err());
        assert!(
            revoke_if_unchanged(&dir.path().join("missing.sqlite"), &changed, 0)
                .await
                .is_err()
        );
        assert!(!dir.path().join("missing.sqlite").exists());
    }

    #[tokio::test]
    async fn revocation_invalidates_old_generation_and_fresh_review_can_register() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let entry = Registration {
            id: "m".into(),
            path: "C:/one.vqm".into(),
            tag: vec![1; 32],
        };
        let old = approval_generation(&path, "m").await.unwrap();
        assert_eq!(old, 0);
        save_if_generation(&path, &entry, old).await.unwrap();
        let pending = approval_generation(&path, "m").await.unwrap();
        revoke_if_unchanged(&path, &entry, pending).await.unwrap();
        assert_eq!(approval_generation(&path, "m").await.unwrap(), 2);
        assert!(save_if_generation(&path, &entry, pending).await.is_err());
        assert_eq!(load(&path, "m").await.unwrap(), None);
        let fresh = approval_generation(&path, "m").await.unwrap();
        save_if_generation(&path, &entry, fresh).await.unwrap();
        assert_eq!(load(&path, "m").await.unwrap(), Some(entry));
    }

    // Characterizes the compatibility risk, not a supported approval path:
    // an already-running older release can still issue its old UPSERT after a
    // current release revokes the registration. Keep this test until the
    // migration and old-process boundary are addressed together.
    #[tokio::test]
    async fn legacy_upsert_can_recreate_a_revoked_registry_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let entry = Registration {
            id: "m".into(),
            path: "C:/one.vqm".into(),
            tag: vec![1; 32],
        };
        save_if_generation(&path, &entry, 0).await.unwrap();
        let mut legacy = open(&path).await.unwrap();
        let generation = approval_generation(&path, &entry.id).await.unwrap();
        revoke_if_unchanged(&path, &entry, generation)
            .await
            .unwrap();
        assert_eq!(load(&path, &entry.id).await.unwrap(), None);
        sqlx::query("INSERT INTO macro_registration (id,path,tag) VALUES (?,?,?) ON CONFLICT(id) DO UPDATE SET path=excluded.path,tag=excluded.tag")
            .bind(&entry.id).bind(&entry.path).bind(&entry.tag)
            .execute(&mut legacy).await.unwrap();
        assert_eq!(load(&path, &entry.id).await.unwrap(), Some(entry));
        assert_eq!(
            approval_generation(&path, "m").await.unwrap(),
            generation + 1
        );
    }

    #[tokio::test]
    async fn generation_exhaustion_rolls_back_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let entry = Registration {
            id: "m".into(),
            path: "C:/one.vqm".into(),
            tag: vec![1; 32],
        };
        save(&path, &entry).await.unwrap();
        let mut db = open(&path).await.unwrap();
        sqlx::query("INSERT INTO macro_approval_generation VALUES(?,?)")
            .bind("m")
            .bind(i64::MAX)
            .execute(&mut db)
            .await
            .unwrap();
        drop(db);
        assert!(revoke_if_unchanged(&path, &entry, i64::MAX).await.is_err());
        assert_eq!(load(&path, "m").await.unwrap(), Some(entry));
    }

    #[tokio::test]
    async fn guarded_revocation_rejects_running_and_identical_reapproval() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let file = dir.path().join("macro.vqm");
        let entry = Registration {
            id: "m".into(),
            path: file.to_str().unwrap().into(),
            tag: vec![1; 32],
        };
        save_if_generation(&path, &entry, 0).await.unwrap();
        assert!(
            prepare_revocation(&path, "m", &dir.path().join("other.vqm"))
                .await
                .is_err()
        );
        let review = prepare_revocation(&path, "m", &file).await.unwrap();
        let held = crate::macro_run_lock::acquire(&path, "m").unwrap();
        assert_eq!(
            confirm_revocation(&path, review).await.unwrap_err(),
            "Macro is already running"
        );
        assert_eq!(load(&path, "m").await.unwrap(), Some(entry.clone()));
        drop(held);
        let stale = prepare_revocation(&path, "m", &file).await.unwrap();
        let first = prepare_revocation(&path, "m", &file).await.unwrap();
        confirm_revocation(&path, first).await.unwrap();
        let fresh_generation = approval_generation(&path, "m").await.unwrap();
        save_if_generation(&path, &entry, fresh_generation)
            .await
            .unwrap();
        assert!(
            confirm_revocation(&path, stale).await.is_err(),
            "an old review removed an identical new approval"
        );
        assert_eq!(load(&path, "m").await.unwrap(), Some(entry));
    }

    #[tokio::test]
    async fn revocation_by_path_does_not_parse_file_and_rejects_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let file = dir.path().join("macro.vqm");
        let entry = Registration {
            id: "original".into(),
            path: file.to_str().unwrap().into(),
            tag: vec![1; 32],
        };
        save_if_generation(&registry, &entry, 0).await.unwrap();
        std::fs::write(&file, "invalid changed source").unwrap();
        let snapshot = prepare_revocation_for_file(&registry, &file).await.unwrap();
        assert_eq!(snapshot.name(), "original");
        let second = Registration {
            id: "different".into(),
            ..entry.clone()
        };
        save_if_generation(&registry, &second, 0).await.unwrap();
        assert_eq!(
            approvals_for_file(&registry, &file, None)
                .await
                .unwrap()
                .names,
            vec!["different", "original"]
        );
        assert!(
            matches!(prepare_revocation_for_file(&registry,&file).await,Err(e) if e=="Multiple approvals use this file")
        );
        confirm_revocation(&registry, snapshot).await.unwrap();
        assert_eq!(load(&registry, "different").await.unwrap(), Some(second));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "invalid changed source"
        );
    }

    #[tokio::test]
    async fn approval_listing_pages_without_losing_names() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let file = dir.path().join("m.vqm");
        for i in 0..35 {
            let entry = Registration {
                id: format!("macro-{i:02}"),
                path: file.to_str().unwrap().into(),
                tag: vec![1; 32],
            };
            save_if_generation(&registry, &entry, 0).await.unwrap();
        }
        let mut after = None;
        let mut names = Vec::new();
        loop {
            let page = approvals_for_file(&registry, &file, after.as_deref())
                .await
                .unwrap();
            names.extend(page.names);
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        assert_eq!(
            names,
            (0..35).map(|i| format!("macro-{i:02}")).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn revocation_rejects_lock_held_by_another_process() {
        use std::{
            io::{BufRead, BufReader, Write},
            process::{Child, Command, Stdio},
            sync::mpsc,
            time::Duration,
        };
        struct Cleanup(Child);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if self.0.try_wait().ok().flatten().is_none() {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("registry.sqlite");
        let file = dir.path().join("macro.vqm");
        let entry = Registration {
            id: "shared-macro".into(),
            path: file.to_str().unwrap().into(),
            tag: vec![1; 32],
        };
        save_if_generation(&path, &entry, 0).await.unwrap();
        let review = prepare_revocation(&path, "shared-macro", &file)
            .await
            .unwrap();
        let mut child = Cleanup(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "macro_run_lock::tests::subprocess_lock_holder",
                    "--nocapture",
                ])
                .env("VEQSQL_TEST_MACRO_LOCK_REGISTRY", &path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut sent = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !sent && line.contains("VEQSQL_TEST_LOCK_READY") {
                    let _ = sender.send(());
                    sent = true;
                }
            }
        });
        receiver
            .recv_timeout(Duration::from_secs(30))
            .expect("child did not acquire the lock");
        assert_eq!(
            confirm_revocation(&path, review).await.unwrap_err(),
            "Macro is already running"
        );
        assert_eq!(load(&path, "shared-macro").await.unwrap(), Some(entry));
        child
            .0
            .stdin
            .take()
            .unwrap()
            .write_all(b"release\n")
            .unwrap();
        assert!(child.0.wait().unwrap().success());
        reader.join().unwrap();
        let retry = prepare_revocation(&path, "shared-macro", &file)
            .await
            .unwrap();
        confirm_revocation(&path, retry).await.unwrap();
        assert!(load(&path, "shared-macro").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn verified_bytes_are_an_immutable_snapshot_and_changes_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("macros.sqlite");
        let source = dir.path().join("macro.txt");
        let source_path = source.to_str().unwrap();
        let key = [7; 32];
        let queries: &[(&str, &[u8])] = &[("query", b"SELECT 1")];
        std::fs::write(&source, b"approved").unwrap();
        let input = ApprovalInput {
            registration_id: "id",
            macro_path: source_path,
            macro_bytes: b"approved",
            connection_id: "db",
            connection_config: b"config",
            queries,
        };
        let tag = crate::macro_approval::create_tag(&key, &input).unwrap();
        save(
            &path,
            &Registration {
                id: "id".into(),
                path: source_path.into(),
                tag: tag.to_vec(),
            },
        )
        .await
        .unwrap();
        let verified = read_verified(&path, "id", &key, "db", b"config", queries)
            .await
            .unwrap();
        std::fs::write(&source, b"changed").unwrap();
        assert_eq!(verified, b"approved");
        assert!(read_verified(&path, "id", &key, "db", b"config", queries)
            .await
            .is_err());
        std::fs::write(&source, b"approved").unwrap();
        assert!(read_verified(&path, "id", &key, "db", b"changed", queries)
            .await
            .is_err());
        assert!(
            read_verified(&path, "missing", &key, "db", b"config", queries)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn snapshot_resolves_only_its_own_dependencies_and_uses_the_same_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("macros.sqlite");
        let source = dir.path().join("macro.txt");
        let source_path = source.to_str().unwrap();
        let bytes = b"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n";
        let queries: &[(&str, &[u8])] = &[("q", b"SELECT 1")];
        let key = [8; 32];
        std::fs::write(&source, bytes).unwrap();
        let input = ApprovalInput {
            registration_id: "id",
            macro_path: source_path,
            macro_bytes: bytes,
            connection_id: "db-id",
            connection_config: b"config",
            queries,
        };
        let tag = crate::macro_approval::create_tag(&key, &input).unwrap();
        save(
            &path,
            &Registration {
                id: "id".into(),
                path: source_path.into(),
                tag: tag.to_vec(),
            },
        )
        .await
        .unwrap();
        let snapshot = read_snapshot(&path, "id").await.unwrap();
        assert_eq!(snapshot.definition().queries, ["q"]);
        std::fs::write(&source, b"changed after read").unwrap();
        let verified = snapshot.verify(&key, "db-id", b"config", queries).unwrap();
        assert_eq!(verified.bytes, bytes);
        std::fs::write(&source, bytes).unwrap();
        let snapshot = read_snapshot(&path, "id").await.unwrap();
        assert!(snapshot
            .verify(&key, "db-id", b"config", &[("other", b"SELECT 1")])
            .is_err());
        assert!(read_snapshot(&path, "missing").await.is_err());
    }

    #[tokio::test]
    async fn utf8_bom_is_parsed_but_remains_part_of_authenticated_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("macros.sqlite");
        let source = dir.path().join("macro.vqm");
        let plain = b"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n";
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend_from_slice(plain);
        let path = source.to_str().unwrap();
        let key = [3; 32];
        let queries: &[(&str, &[u8])] = &[("q", b"SELECT 1")];
        std::fs::write(&source, &bytes).unwrap();
        let input = ApprovalInput {
            registration_id: "id",
            macro_path: path,
            macro_bytes: &bytes,
            connection_id: "db",
            connection_config: b"config",
            queries,
        };
        let tag = crate::macro_approval::create_tag(&key, &input).unwrap();
        save(
            &registry,
            &Registration {
                id: "id".into(),
                path: path.into(),
                tag: tag.to_vec(),
            },
        )
        .await
        .unwrap();
        let snapshot = read_snapshot(&registry, "id").await.unwrap();
        assert_eq!(snapshot.definition().name, "m");
        assert_eq!(
            snapshot
                .verify(&key, "db", b"config", queries)
                .unwrap()
                .bytes,
            bytes
        );
        std::fs::write(&source, plain).unwrap();
        assert!(read_snapshot(&registry, "id")
            .await
            .unwrap()
            .verify(&key, "db", b"config", queries)
            .is_err());
    }
}


#[cfg(test)]
mod bound_registry_tests {
    use super::*;
    #[test]
    fn bound_snapshot_rejects_legacy_tags_and_changed_bindings() {
        let bytes = b"veqsql-macro 2\nmacro \"m\"\nuse connection \"db\"\nrows = query \"q\"\n";
        let queries = [("q", b"SELECT 1".as_slice())];
        let input = ApprovalInput { registration_id: "m", macro_path: "m.vqm", macro_bytes: bytes,
            connection_id: "db", connection_config: b"default", queries: &queries };
        let version = crate::macro_clock::at("UTC", chrono::DateTime::UNIX_EPOCH).unwrap().rules_version;
        let bindings = [crate::macro_approval::QueryConnectionBinding { query_name: "q", connection_id: "db2", connection_config: b"config" }];
        let make_snapshot = |tag: Vec<u8>| MacroSnapshot { entry: Registration { id: "m".into(), path: "m.vqm".into(), tag },
            generation: 1, legacy_allowed: true, bytes: bytes.to_vec(),
            definition: crate::macro_language::parse(std::str::from_utf8(bytes).unwrap()).unwrap() };
        let key = [5;32];
        let old = crate::macro_approval::create_generation_tag(&key, &input, "UTC", version, 1).unwrap();
        assert!(make_snapshot(old.to_vec()).verify_bound_for_zone(&key,"db",b"default",&queries,"UTC",&bindings).is_err());
        let tag = crate::macro_approval::create_bound_generation_tag(&key,&input,"UTC",version,1,&bindings).unwrap();
        assert!(make_snapshot(tag.to_vec()).verify_bound_for_zone(&key,"db",b"default",&queries,"UTC",&bindings).is_ok());
        let changed = [crate::macro_approval::QueryConnectionBinding { query_name: "q", connection_id: "db3", connection_config: b"config" }];
        assert!(make_snapshot(tag.to_vec()).verify_bound_for_zone(&key,"db",b"default",&queries,"UTC",&changed).is_err());
        assert!(make_snapshot(tag.to_vec()).verify_for_zone(&key,"db",b"default",&queries,"UTC").is_err());
    }
}
