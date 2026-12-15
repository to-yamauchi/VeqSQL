//! Per-profile, per-macro OS locks shared by application processes.
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions, TryLockError},
    path::Path,
};

#[derive(Debug, PartialEq, Eq)]
pub enum LockError {
    Busy,
    Unavailable,
}

/// The returned file must stay alive for the entire run. Lock files are never
/// removed: the operating system releases locks when a process exits or crashes.
pub fn acquire(registry: &Path, macro_id: &str) -> Result<File, LockError> {
    if macro_id.is_empty() || macro_id.len() > 256 || macro_id.chars().any(char::is_control) {
        return Err(LockError::Unavailable);
    }
    let parent = registry.parent().ok_or(LockError::Unavailable)?;
    let parent = std::fs::canonicalize(parent).map_err(|_| LockError::Unavailable)?;
    let registry_name = registry.file_name().ok_or(LockError::Unavailable)?;
    // The lock directory already scopes the profile. Hash the registry's file
    // name rather than its full path so drive-letter and UNC aliases of the
    // same directory do not produce different lock names.
    let scope = registry_name.to_str().ok_or(LockError::Unavailable)?;
    #[cfg(windows)]
    let scope = scope.to_lowercase();
    #[cfg(not(windows))]
    let scope = scope.to_owned();
    let mut hash = Sha256::new();
    for value in [scope.as_bytes(), macro_id.as_bytes()] {
        hash.update((value.len() as u64).to_be_bytes());
        hash.update(value);
    }
    let dir = parent.join("macro-run-locks");
    std::fs::create_dir_all(&dir).map_err(|_| LockError::Unavailable)?;
    let path = dir.join(format!("{:x}.lock", hash.finalize()));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| LockError::Unavailable)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(LockError::Busy),
        Err(_) => Err(LockError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, Command, Stdio},
        sync::mpsc,
        time::Duration,
    };

    struct ChildCleanup(Child);
    impl Drop for ChildCleanup {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }

    #[test]
    fn subprocess_lock_holder() {
        let Some(registry) = std::env::var_os("VEQSQL_TEST_MACRO_LOCK_REGISTRY") else {
            return;
        };
        let _held =
            acquire(Path::new(&registry), "shared-macro").expect("child could not acquire lock");
        println!("VEQSQL_TEST_LOCK_READY");
        std::io::stdout().flush().unwrap();
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line, "release\n");
    }

    #[test]
    fn two_processes_cannot_hold_the_same_macro_lock() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        assert_two_processes_share_lock(&registry, &registry);
    }

    #[test]
    fn terminated_process_releases_macro_lock() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let mut child = ChildCleanup(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "macro_run_lock::tests::subprocess_lock_holder", "--nocapture"])
            .env("VEQSQL_TEST_MACRO_LOCK_REGISTRY", &registry)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap());
        let stdout = child.0.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.contains("VEQSQL_TEST_LOCK_READY") { let _ = sender.send(()); break; }
            }
        });
        receiver.recv_timeout(Duration::from_secs(30)).expect("child did not acquire lock");
        assert_eq!(acquire(&registry, "shared-macro").unwrap_err(), LockError::Busy);
        child.0.kill().unwrap();
        let status = child.0.wait().unwrap();
        assert!(!status.success());
        reader.join().unwrap();
        assert!(acquire(&registry, "shared-macro").is_ok());
    }

    fn assert_two_processes_share_lock(child_registry: &Path, parent_registry: &Path) {
        let mut child = ChildCleanup(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "macro_run_lock::tests::subprocess_lock_holder",
                    "--nocapture",
                ])
                .env("VEQSQL_TEST_MACRO_LOCK_REGISTRY", child_registry)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut reported = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !reported && line.contains("VEQSQL_TEST_LOCK_READY") {
                    let _ = sender.send(());
                    reported = true;
                }
            }
        });
        receiver
            .recv_timeout(Duration::from_secs(30))
            .expect("child did not acquire the lock");
        assert_eq!(
            acquire(parent_registry, "shared-macro").unwrap_err(),
            LockError::Busy
        );
        assert!(acquire(parent_registry, "another-macro").is_ok());
        child
            .0
            .stdin
            .take()
            .unwrap()
            .write_all(b"release\n")
            .unwrap();
        assert!(child.0.wait().unwrap().success());
        reader.join().unwrap();
        assert!(acquire(parent_registry, "shared-macro").is_ok());
    }

    #[test]
    #[ignore = "requires two explicitly provisioned aliases of the same disposable directory"]
    fn two_processes_share_the_lock_through_directory_aliases() {
        let first = std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_FIRST").expect("first alias required");
        let second =
            std::env::var_os("VEQSQL_TEST_LOCK_ALIAS_SECOND").expect("second alias required");
        let first = Path::new(&first);
        let second = Path::new(&second);
        assert!(first.is_dir() && second.is_dir());
        assert_two_processes_share_lock(
            &first.join("registry.sqlite"),
            &second.join("registry.sqlite"),
        );
    }
    #[test]
    fn two_holders_cannot_run_the_same_macro_but_release_allows_retry() {
        let dir = tempfile::tempdir().unwrap();
        let registry = dir.path().join("registry.sqlite");
        let first = acquire(&registry, "macro").unwrap();
        assert_eq!(acquire(&registry, "macro").unwrap_err(), LockError::Busy);
        let other = acquire(&registry, "another").unwrap();
        drop(first);
        assert!(acquire(&registry, "macro").is_ok());
        drop(other);
    }
}
