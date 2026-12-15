//! Local support identifier. This is not an authentication or licensing token.
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::{fs::OpenOptions, path::PathBuf};

const SERVICE: &str = "VeqSQL-support-identity-v1";
const ACCOUNT: &str = "device";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SupportIdentity {
    pub id: String,
    pub first_created_utc: String,
}

fn parse_record(value: &str) -> Result<SupportIdentity, String> {
    let (id, date) = value.split_once('|').ok_or("Invalid support identity")?;
    if id.len() != 36
        || !id.starts_with("VS1-")
        || !id[4..]
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
    {
        return Err("Invalid support identity".into());
    }
    DateTime::parse_from_rfc3339(date).map_err(|_| "Invalid support identity")?;
    Ok(SupportIdentity {
        id: id.into(),
        first_created_utc: date.into(),
    })
}

fn new_record() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot generate support identity")?;
    let id = bytes.iter().map(|b| format!("{b:02X}")).collect::<String>();
    Ok(format!("VS1-{id}|{}", Utc::now().to_rfc3339()))
}

/// The OS account's credential store survives ordinary application reinstalls.
/// Clearing that store, replacing the OS account or a different device will not.
pub fn load_or_create() -> Result<SupportIdentity, String> {
    let lock_path: PathBuf = std::env::temp_dir().join("veqsql-support-identity-v1.lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)
        .map_err(|_| "Cannot lock support identity")?;
    lock.lock().map_err(|_| "Cannot lock support identity")?;
    let entry =
        keyring::Entry::new(SERVICE, ACCOUNT).map_err(|_| "Cannot access credential store")?;
    get_or_create(&entry)
}

fn get_or_create(entry: &keyring::Entry) -> Result<SupportIdentity, String> {
    let value = match entry.get_password() {
        Ok(value) => value,
        Err(keyring::Error::NoEntry) => {
            let value = new_record()?;
            entry
                .set_password(&value)
                .map_err(|_| "Cannot save support identity")?;
            entry
                .get_password()
                .map_err(|_| "Cannot verify support identity")?
        }
        Err(_) => return Err("Cannot read support identity".into()),
    };
    parse_record(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_records_are_distinct_and_valid() {
        let first = new_record().unwrap();
        let second = new_record().unwrap();
        assert_ne!(first, second);
        assert_eq!(parse_record(&first).unwrap().id.len(), 36);
    }
    #[test]
    fn invalid_records_are_rejected() {
        for record in [
            "",
            "VS1-0000|2026-11-30",
            "VS1-00000000000000000000000000000000|bad",
            "VS1-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa|2026-11-30T00:00:00Z",
        ] {
            assert!(parse_record(record).is_err());
        }
    }

    #[test]
    #[ignore = "Requires an available native OS credential store"]
    fn native_store_reuses_identity_and_detects_corruption() {
        let service = format!(
            "VeqSQL-test-{}",
            new_record().unwrap().split('|').next().unwrap()
        );
        let first_entry = keyring::Entry::new(&service, "test").unwrap();
        let first = get_or_create(&first_entry).unwrap();
        let second_entry = keyring::Entry::new(&service, "test").unwrap();
        let second = get_or_create(&second_entry).unwrap();
        assert_eq!(first, second);
        second_entry.set_password("corrupt").unwrap();
        assert!(get_or_create(&second_entry).is_err());
        second_entry.delete_credential().unwrap();
    }
}
