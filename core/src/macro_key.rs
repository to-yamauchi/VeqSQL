//! Operating-system protected HMAC key for macro approvals.
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

const SERVICE: &str = "veqsql-macro-approval";
const MAX_SCOPE_FILE: u64 = 64 * 1024;
// The lock and credential must have the same scope. A global credential with
// per-profile locks lets two fresh profiles race and replace each other's key.
fn account(registry_path: &Path) -> Result<String, String> {
    let parent = registry_path
        .parent()
        .ok_or("Invalid macro registry path")?;
    let parent = std::fs::canonicalize(parent).map_err(|_| "Cannot access macro registry")?;
    let name = registry_path
        .file_name()
        .ok_or("Invalid macro registry path")?;
    let path = parent.join(name);
    let path = path.to_str().ok_or("Invalid macro registry path")?;
    let digest = Sha256::digest(path.as_bytes());
    Ok(format!("approval-key-v1-{digest:x}"))
}

// The existing lock file also stores non-secret credential account IDs. It is
// reached through the same directory aliases as the registry and is locked
// before reading or writing. Key material remains only in the OS key store.
fn scope_name(registry: &Path) -> Result<String, String> {
    let name = registry
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && n.len() <= 255)
        .ok_or("Invalid macro registry path")?;
    #[cfg(windows)]
    let name = name.to_lowercase();
    #[cfg(not(windows))]
    let name = name.to_owned();
    if name.len() > 255 {
        return Err("Invalid macro registry path".into());
    }
    Ok(name)
}

fn read_scopes(file: &mut File) -> Result<BTreeMap<String, String>, String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "Cannot read macro approval key scope")?;
    let mut bytes = Vec::new();
    file.take(MAX_SCOPE_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read macro approval key scope")?;
    if bytes.len() as u64 > MAX_SCOPE_FILE {
        return Err("Invalid macro approval key scope".into());
    }
    if bytes.is_empty() {
        return Ok(BTreeMap::new());
    }
    let scopes: BTreeMap<String, String> =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid macro approval key scope")?;
    if scopes.len() > 256
        || scopes.iter().any(|(name, id)| {
            name.is_empty()
                || name.len() > 255
                || !id.strip_prefix("approval-key-v1-").is_some_and(|h| {
                    h.len() == 64
                        && h.bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
        })
    {
        return Err("Invalid macro approval key scope".into());
    }
    Ok(scopes)
}

fn save_scopes(file: &mut File, scopes: &BTreeMap<String, String>) -> Result<(), String> {
    let bytes = serde_json::to_vec(scopes).map_err(|_| "Cannot save macro approval key scope")?;
    if bytes.len() as u64 > MAX_SCOPE_FILE {
        return Err("Cannot save macro approval key scope".into());
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "Cannot save macro approval key scope")?;
    file.set_len(0)
        .map_err(|_| "Cannot save macro approval key scope")?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot save macro approval key scope".to_owned())
}

trait KeyStore {
    fn read(&self) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, key: &[u8]) -> Result<(), String>;
}

impl KeyStore for keyring::Entry {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        match self.get_secret() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Cannot access macro approval key".into()),
        }
    }
    fn write(&self, key: &[u8]) -> Result<(), String> {
        self.set_secret(key)
            .map_err(|_| "Cannot save macro approval key".into())
    }
}

fn initialize(store: &impl KeyStore, has_approvals: bool) -> Result<[u8; 32], String> {
    match store.read()? {
        Some(bytes) => bytes
            .try_into()
            .map_err(|_| "Invalid macro approval key".into()),
        None if has_approvals => {
            Err("Macro approval key is unavailable; existing approvals cannot be used".into())
        }
        None => {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|_| "Cannot generate macro approval key")?;
            store.write(&key)?;
            if store.read()?.as_deref() != Some(&key) {
                return Err("Cannot verify macro approval key".into());
            }
            Ok(key)
        }
    }
}

/// Retrieve an existing key. Executions never create or replace a missing key.
pub fn load(registry_path: &Path) -> Result<[u8; 32], String> {
    let path = registry_path.with_extension("approval-key.lock");
    match OpenOptions::new().read(true).write(true).open(path) {
        Ok(mut lock) => {
            lock.try_lock()
                .map_err(|_| "Cannot lock macro approval key")?;
            let mut scopes = read_scopes(&mut lock)?;
            let name = scope_name(registry_path)?;
            let scope = match scopes.get(&name) {
                Some(id) => id.clone(),
                None => account(registry_path)?,
            };
            let entry = keyring::Entry::new(SERVICE, &scope)
                .map_err(|_| "Cannot access macro approval key")?;
            let key: [u8; 32] = entry
                .get_secret()
                .map_err(|_| "Macro approval key is unavailable")?
                .try_into()
                .map_err(|_| "Invalid macro approval key")?;
            // A successful legacy lookup is sufficient to record its existing
            // identifier. Never create or replace a credential during a run.
            if !scopes.contains_key(&name) {
                if scopes.len() >= 256 {
                    return Err("Invalid macro approval key scope".into());
                }
                scopes.insert(name, scope);
                save_scopes(&mut lock, &scopes)?;
            }
            Ok(key)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let entry = keyring::Entry::new(SERVICE, &account(registry_path)?)
                .map_err(|_| "Cannot access macro approval key")?;
            entry
                .get_secret()
                .map_err(|_| "Macro approval key is unavailable")?
                .try_into()
                .map_err(|_| "Invalid macro approval key".into())
        }
        Err(_) => Err("Cannot access macro approval key scope".into()),
    }
}

/// Create the key only before the first approval, with an interprocess lock.
/// All writers creating approvals must use the returned key and this registry.
pub async fn load_or_initialize(registry_path: &Path) -> Result<[u8; 32], String> {
    let parent = registry_path
        .parent()
        .ok_or("Invalid macro registry path")?;
    std::fs::create_dir_all(parent).map_err(|_| "Cannot prepare macro registry")?;
    let registry_path = registry_path.to_owned();
    let runtime = tokio::runtime::Handle::current();
    // Lock acquisition can block indefinitely on another process. Keep it off
    // the async executor so the lock holder can complete its SQLite query.
    tokio::task::spawn_blocking(move || {
        let mut lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(registry_path.with_extension("approval-key.lock"))
            .map_err(|_| "Cannot lock macro approval key")?;
        lock.lock().map_err(|_| "Cannot lock macro approval key")?;
        let mut scopes = read_scopes(&mut lock)?;
        let name = scope_name(&registry_path)?;
        if !scopes.contains_key(&name) && scopes.len() >= 256 {
            return Err("Invalid macro approval key scope".into());
        }
        let scope = match scopes.get(&name) {
            Some(id) => id.clone(),
            None => account(&registry_path)?,
        };
        let entry =
            keyring::Entry::new(SERVICE, &scope).map_err(|_| "Cannot access macro approval key")?;
        let has_approvals =
            runtime.block_on(crate::macro_registry::has_approvals(&registry_path))?;
        let key = initialize(&entry, has_approvals)?;
        if !scopes.contains_key(&name) {
            scopes.insert(name, scope);
            save_scopes(&mut lock, &scopes)?;
        }
        Ok(key)
    })
    .await
    .map_err(|_| "Cannot initialize macro approval key".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[cfg(windows)]
    #[test]
    #[ignore = "requires an explicitly built Windows app and the Windows credential store"]
    fn cmd_executes_approved_macro_with_real_credential_store() {
        let executable = std::env::var_os("VEQSQL_CLI_TEST_EXECUTABLE").expect("test executable");
        let wrapper = std::env::var_os("VEQSQL_CLI_TEST_WRAPPER").expect("test wrapper");
        let temp = tempfile::tempdir().unwrap();
        let install = temp.path().join("install");
        let appdata = temp.path().join("appdata");
        let profile = appdata.join("jp.local.safesql");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::copy(executable, install.join("VeqSQL.exe")).unwrap();
        std::fs::copy(wrapper, install.join("VeqSQL-Cmd.cmd")).unwrap();
        std::fs::write(profile.join("profile.lock"), "").unwrap();
        let registry = profile.join("macro-registry.sqlite3");
        let entry = keyring::Entry::new(SERVICE, &account(&registry).unwrap()).unwrap();
        struct CredentialCleanup(keyring::Entry);
        impl Drop for CredentialCleanup {
            fn drop(&mut self) { let _ = self.0.delete_credential(); }
        }
        assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
        let _cleanup = CredentialCleanup(entry);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let key = load_or_initialize(&registry).await.unwrap();
            let db = profile.join("source.sqlite");
            std::fs::File::create(&db).unwrap();
            let config: crate::ConnConfig = serde_json::from_value(serde_json::json!({
                "id":"db", "name":"db", "kind":"sqlite", "database":db.to_str().unwrap()
            })).unwrap();
            crate::config::save_configs(&profile.join("connections.json"), &[config.clone()]).unwrap();
            let file = profile.join("macro.vqm");
            std::fs::write(&file, "veqsql-macro 1\nmacro \"m\"\nuse connection \"db\"\nrun query \"q\"\n").unwrap();
            let queries = profile.join("macro-queries.sqlite3");
            crate::macro_queries::create(&queries, "q", "SELECT 42").await.unwrap();
            let prepared = crate::macro_execution::prepare_guarded_approval_for_zone(&file, "m", &registry, &queries, &[config.clone()], "UTC").await.unwrap();
            crate::macro_execution::confirm_approval_for_zone(prepared, &registry, &queries, &key, &[config], "UTC").await.unwrap();
        });
        let status = std::process::Command::new("cmd.exe").args(["/c", "call"])
            .arg(install.join("VeqSQL-Cmd.cmd")).arg("m").env("APPDATA", &appdata)
            .current_dir(&install).status().unwrap();
        assert_eq!(status.code(), Some(0));
        rt.block_on(async {
            let history = crate::macro_history::recent(&profile.join("macro-history.sqlite3")).await.unwrap();
            assert_eq!(history.len(), 1);
        });
    }

    #[cfg(windows)]
    #[test]
    fn process_initializer_helper() {
        let Some(path) = std::env::var_os("VEQSQL_TEST_CHILD_REGISTRY") else {
            return;
        };
        println!("VEQSQL_CHILD_READY");
        std::io::stdout().flush().unwrap();
        let mut signal = String::new();
        std::io::stdin().read_line(&mut signal).unwrap();
        assert_eq!(signal, "start\n");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let key = runtime
            .block_on(load_or_initialize(std::path::Path::new(&path)))
            .unwrap();
        // Captured by the parent only, never emitted to the test log.
        println!("VEQSQL_CHILD_FINGERPRINT:{:x}", Sha256::digest(key));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires two explicitly provisioned aliases and the Windows credential store"]
    fn independent_processes_share_the_initial_key_through_aliases() {
        use std::{
            io::{BufRead, BufReader},
            process::{Child, Command, Stdio},
            sync::mpsc,
            time::Duration,
        };
        struct Cleanup(Vec<keyring::Entry>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for e in &self.0 {
                    let _ = e.delete_credential();
                }
            }
        }
        struct ChildCleanup(Child);
        impl Drop for ChildCleanup {
            fn drop(&mut self) {
                if self.0.try_wait().ok().flatten().is_none() {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
        }
        let first = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_FIRST").unwrap();
        let second = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_SECOND").unwrap();
        let paths = [
            std::path::Path::new(&first).join("process-credential-test.sqlite"),
            std::path::Path::new(&second).join("process-credential-test.sqlite"),
        ];
        let entries: Vec<_> = paths
            .iter()
            .map(|p| keyring::Entry::new(SERVICE, &account(p).unwrap()).unwrap())
            .collect();
        for entry in &entries {
            assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
        }
        let _cleanup = Cleanup(entries);
        let mut children = Vec::new();
        let mut receivers = Vec::new();
        let mut readers = Vec::new();
        for path in &paths {
            let mut child = ChildCleanup(
                Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "macro_key::tests::process_initializer_helper",
                        "--nocapture",
                    ])
                    .env("VEQSQL_TEST_CHILD_REGISTRY", path)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            let stdout = child.0.stdout.take().unwrap();
            let (tx, rx) = mpsc::channel();
            readers.push(std::thread::spawn(move || {
                let mut fingerprint = None;
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if line.contains("VEQSQL_CHILD_READY") {
                        let _ = tx.send(());
                    }
                    if let Some((_, value)) = line.split_once("VEQSQL_CHILD_FINGERPRINT:") {
                        fingerprint = Some(value.trim().to_owned());
                    }
                }
                fingerprint
            }));
            receivers.push(rx);
            children.push(child);
        }
        for receiver in receivers {
            receiver
                .recv_timeout(Duration::from_secs(30))
                .expect("child did not become ready");
        }
        for child in &mut children {
            child.0.stdin.take().unwrap().write_all(b"start\n").unwrap();
        }
        for child in &mut children {
            assert!(child.0.wait().unwrap().success());
        }
        let fingerprints: Vec<_> = readers
            .into_iter()
            .map(|reader| reader.join().unwrap().expect("missing child fingerprint"))
            .collect();
        assert!(
            fingerprints[0] == fingerprints[1],
            "independent processes received different keys"
        );
        let key = load(&paths[0]).unwrap();
        assert_eq!(key, load(&paths[1]).unwrap());
        let bytes = std::fs::read(paths[0].with_extension("approval-key.lock")).unwrap();
        assert!(
            !bytes.windows(32).any(|chunk| chunk == key),
            "key material was written to disk"
        );
        for entry in &_cleanup.0 {
            match entry.get_secret() {
                Ok(_) => entry.delete_credential().unwrap(),
                Err(keyring::Error::NoEntry) => {}
                Err(_) => panic!("cannot inspect the test credential"),
            }
            assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
        }
    }

    #[derive(Default)]
    struct MemoryStore(RefCell<Option<Vec<u8>>>);
    impl KeyStore for MemoryStore {
        fn read(&self) -> Result<Option<Vec<u8>>, String> {
            Ok(self.0.borrow().clone())
        }
        fn write(&self, key: &[u8]) -> Result<(), String> {
            *self.0.borrow_mut() = Some(key.to_vec());
            Ok(())
        }
    }
    #[test]
    fn missing_key_with_existing_approvals_is_not_replaced() {
        let store = MemoryStore::default();
        assert!(initialize(&store, true).is_err());
        assert!(store.read().unwrap().is_none());
        let key = initialize(&store, false).unwrap();
        assert_eq!(initialize(&store, true).unwrap(), key);
        *store.0.borrow_mut() = Some(vec![1]);
        assert!(initialize(&store, false).is_err());
    }

    #[test]
    fn credentials_are_scoped_to_the_registry() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("one.sqlite");
        let second = dir.path().join("two.sqlite");
        assert_eq!(account(&first).unwrap(), account(&first).unwrap());
        assert_ne!(account(&first).unwrap(), account(&second).unwrap());
    }

    #[test]
    #[ignore = "requires two explicitly provisioned aliases of the same disposable directory"]
    fn credential_scope_is_equal_through_directory_aliases() {
        let first = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_FIRST").expect("first alias required");
        let second =
            std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_SECOND").expect("second alias required");
        let first = std::path::Path::new(&first).join("registry.sqlite");
        let second = std::path::Path::new(&second).join("registry.sqlite");
        let expected = account(&first).unwrap();
        let mut first_lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(first.with_extension("approval-key.lock"))
            .unwrap();
        first_lock.lock().unwrap();
        let mut scopes = read_scopes(&mut first_lock).unwrap();
        scopes.insert(scope_name(&first).unwrap(), expected.clone());
        save_scopes(&mut first_lock, &scopes).unwrap();
        drop(first_lock);
        let mut second_lock = OpenOptions::new()
            .read(true)
            .write(true)
            .open(second.with_extension("approval-key.lock"))
            .unwrap();
        second_lock.try_lock_shared().unwrap();
        assert_eq!(
            read_scopes(&mut second_lock)
                .unwrap()
                .get(&scope_name(&second).unwrap()),
            Some(&expected)
        );
    }

    #[test]
    fn invalid_or_oversized_scope_metadata_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scope.lock");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .unwrap();
        for bytes in [
            b"not-json".as_slice(),
            b"{\"registry\":\"malicious\"}".as_slice(),
        ] {
            file.set_len(0).unwrap();
            file.seek(SeekFrom::Start(0)).unwrap();
            file.write_all(bytes).unwrap();
            assert!(read_scopes(&mut file).is_err());
        }
        file.set_len(MAX_SCOPE_FILE + 1).unwrap();
        assert!(read_scopes(&mut file).is_err());
    }

    #[test]
    fn corrupt_scope_fails_closed_without_legacy_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        std::fs::write(registry.with_extension("approval-key.lock"), "{invalid").unwrap();
        assert!(load(&registry)
            .unwrap_err()
            .contains("Invalid macro approval key scope"));
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires two explicitly provisioned aliases and the Windows credential store"]
    async fn aliased_concurrent_initialization_uses_one_os_key() {
        let first = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_FIRST").unwrap();
        let second = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_SECOND").unwrap();
        let first = std::path::Path::new(&first).join("alias-credential-test.sqlite");
        let second = std::path::Path::new(&second).join("alias-credential-test.sqlite");
        struct Cleanup(Vec<keyring::Entry>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for e in &self.0 {
                    let _ = e.delete_credential();
                }
            }
        }
        let accounts = [account(&first).unwrap(), account(&second).unwrap()];
        let entries: Vec<_> = accounts
            .iter()
            .map(|id| keyring::Entry::new(SERVICE, id).unwrap())
            .collect();
        for entry in &entries {
            assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
        }
        let _cleanup = Cleanup(entries);
        let (a, b) = tokio::join!(load_or_initialize(&first), load_or_initialize(&second));
        let a = a.unwrap();
        assert_eq!(a, b.unwrap());
        assert_eq!(load(&first).unwrap(), a);
        assert_eq!(load(&second).unwrap(), a);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires two explicitly provisioned aliases and the Windows credential store"]
    async fn legacy_approval_key_is_preserved_when_scope_is_recorded() {
        let first = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_FIRST").unwrap();
        let second = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_SECOND").unwrap();
        let first = std::path::Path::new(&first).join("legacy-credential-test.sqlite");
        let second = std::path::Path::new(&second).join("legacy-credential-test.sqlite");
        struct Cleanup(keyring::Entry);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.delete_credential();
            }
        }
        let entry = keyring::Entry::new(SERVICE, &account(&first).unwrap()).unwrap();
        assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
        let cleanup = Cleanup(entry);
        let key = [11u8; 32];
        cleanup.0.set_secret(&key).unwrap();
        crate::macro_registry::save(
            &first,
            &crate::macro_registry::Registration {
                id: "m".into(),
                path: "test.vqm".into(),
                tag: vec![9; 32],
            },
        )
        .await
        .unwrap();
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(first.with_extension("approval-key.lock"))
            .unwrap();
        if account(&first).unwrap() == account(&second).unwrap() {
            // Canonicalized aliases already name the same legacy credential.
            assert_eq!(load(&second).unwrap(), key);
        } else {
            assert!(load(&second).is_err(), "legacy key must not be guessed or replaced");
        }
        assert_eq!(load(&first).unwrap(), key);
        assert_eq!(load(&second).unwrap(), key);
        cleanup.0.delete_credential().unwrap();
        assert!(load_or_initialize(&second).await.is_err());
    }

    // Explicit opt-in: writes one uniquely scoped test credential and removes it.
    #[cfg(target_os = "windows")]
    #[tokio::test]
    #[ignore = "requires access to the Windows credential store"]
    async fn windows_credential_store_round_trip_and_missing_key_fail_closed() {
        struct Cleanup(keyring::Entry);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.delete_credential();
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("approval.sqlite");
        let entry = keyring::Entry::new(SERVICE, &account(&registry).unwrap()).unwrap();
        let cleanup = Cleanup(entry);
        assert!(matches!(
            cleanup.0.get_secret(),
            Err(keyring::Error::NoEntry)
        ));
        let (first, second) =
            tokio::join!(load_or_initialize(&registry), load_or_initialize(&registry));
        let first = first.unwrap();
        assert_eq!(first, second.unwrap());
        assert_eq!(load(&registry).unwrap(), first);
        let source = dir.path().join("test.vqm");
        let queries = dir.path().join("queries.sqlite");
        std::fs::write(
            &source,
            "veqsql-macro 1\nmacro \"m\"\nuse connection \"db\"\nrun query \"q\"\n",
        )
        .unwrap();
        crate::macro_queries::create(&queries, "q", "SELECT 1")
            .await
            .unwrap();
        let connection: crate::ConnConfig = serde_json::from_value(serde_json::json!({
            "id":"db-id", "name":"db", "kind":"sqlite", "database":":memory:"
        }))
        .unwrap();
        let prepared =
            crate::macro_execution::prepare_approval(&source, "m", &queries, &[connection.clone()])
                .await
                .unwrap();
        crate::macro_execution::confirm_approval(
            prepared,
            &registry,
            &queries,
            &first,
            &[connection.clone()],
        )
        .await
        .unwrap();
        assert!(crate::macro_execution::resolve_verified(
            &registry,
            &queries,
            "m",
            &load(&registry).unwrap(),
            &[connection.clone()]
        )
        .await
        .is_ok());
        crate::macro_queries::update_if_unchanged(&queries, "q", "SELECT 1", "SELECT 2")
            .await
            .unwrap();
        assert!(crate::macro_execution::resolve_verified(
            &registry,
            &queries,
            "m",
            &load(&registry).unwrap(),
            &[connection]
        )
        .await
        .is_err());
        cleanup.0.delete_credential().unwrap();
        assert!(load_or_initialize(&registry).await.is_err());
        assert!(matches!(
            cleanup.0.get_secret(),
            Err(keyring::Error::NoEntry)
        ));
    }
}
