//! Bounded shell process runner. Never executes an unapproved macro itself.
use std::{
    io::{Read, Seek, SeekFrom},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_OUTPUT: u64 = 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[cfg(windows)]
fn terminate_tree(child: &mut Box<dyn process_wrap::std::ChildWrapper>) -> bool {
    // The command starts suspended and is assigned to the job before running.
    // kill() requests termination of the job and waits for it to become empty.
    child.kill().is_ok()
}

#[cfg(unix)]
fn terminate_tree(child: &mut std::process::Child) -> bool {
    // A completed shell cannot prove that its descendants stopped. Avoid
    // sending an OS command for a PID which is already known to have exited.
    if !matches!(child.try_wait(), Ok(None)) {
        return false;
    }
    let tree_stopped = {
        Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status().is_ok_and(|status| status.success())
    };
    let _ = child.kill();
    let waited = child.wait().is_ok();
    tree_stopped && waited
}

fn termination_error(confirmed: bool, reason: &'static str) -> &'static str {
    if confirmed { reason } else { "COMMAND_STOP_UNCONFIRMED" }
}

fn read_output(mut file: std::fs::File) -> Result<String, &'static str> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "COMMAND_FAILED")?;
    let mut data = Vec::new();
    file.take(MAX_OUTPUT + 1)
        .read_to_end(&mut data)
        .map_err(|_| "COMMAND_FAILED")?;
    if data.len() as u64 > MAX_OUTPUT {
        return Err("COMMAND_OUTPUT_LIMIT");
    }
    if let Ok(text) = std::str::from_utf8(&data) {
        return Ok(text.to_owned());
    }
    #[cfg(windows)]
    if let Some(text) =
        encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&data)
    {
        return Ok(text.into_owned());
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

pub(crate) fn run(
    command: &str,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<Output, &'static str> {
    if command.is_empty()
        || command.len() > 16_384
        || command.chars().any(|c| c == '\0' || c == '\r' || c == '\n')
    {
        return Err("COMMAND_INVALID");
    }
    if cancel.load(Ordering::Acquire) {
        return Err("CANCELLED");
    }
    let stdout = tempfile::tempfile().map_err(|_| "COMMAND_FAILED")?;
    let stderr = tempfile::tempfile().map_err(|_| "COMMAND_FAILED")?;
    #[cfg(windows)]
    let mut process = {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").ok_or("COMMAND_FAILED")?;
        let mut cmd = Command::new(
            std::path::PathBuf::from(root)
                .join("System32")
                .join("cmd.exe"),
        );
        // cmd.exe parses its command line itself; normal Windows argument
        // quoting escapes embedded quotes and breaks quoted file paths.
        cmd.args(["/D", "/S", "/C"])
            .raw_arg(format!("\"{command}\""))
            .creation_flags(0x0800_0000);
        cmd
    };
    #[cfg(unix)]
    let mut process = {
        use std::os::unix::process::CommandExt;
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", command]).process_group(0);
        cmd
    };
    process
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            stdout.try_clone().map_err(|_| "COMMAND_FAILED")?,
        ))
        .stderr(Stdio::from(
            stderr.try_clone().map_err(|_| "COMMAND_FAILED")?,
        ));
    #[cfg(windows)]
    let mut child = {
        use process_wrap::std::{CommandWrap, CreationFlags, JobObject};
        let mut wrapped = CommandWrap::from(process);
        wrapped.wrap(CreationFlags(windows::Win32::System::Threading::CREATE_NO_WINDOW)).wrap(JobObject);
        wrapped.spawn().map_err(|_| "COMMAND_FAILED")?
    };
    #[cfg(unix)]
    let mut child = process.spawn().map_err(|_| "COMMAND_FAILED")?;
    let start = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            return Err(termination_error(terminate_tree(&mut child), "CANCELLED"));
        }
        if start.elapsed() >= timeout {
            return Err(termination_error(terminate_tree(&mut child), "COMMAND_TIMEOUT"));
        }
        let lengths = stdout
            .metadata()
            .and_then(|out| stderr.metadata().map(|err| (out.len(), err.len())));
        let (out_len, err_len) = match lengths {
            Ok(lengths) => lengths,
            Err(_) => {
                return Err(termination_error(terminate_tree(&mut child), "COMMAND_FAILED"));
            }
        };
        if out_len > MAX_OUTPUT || err_len > MAX_OUTPUT {
            return Err(termination_error(terminate_tree(&mut child), "COMMAND_OUTPUT_LIMIT"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                return Err(termination_error(terminate_tree(&mut child), "COMMAND_FAILED"));
            }
        }
    };
    Ok(Output {
        code: status.code().unwrap_or(-1),
        stdout: read_output(stdout)?,
        stderr: read_output(stderr)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_tree_termination_is_reported_as_unconfirmed() {
        assert_eq!(termination_error(false, "CANCELLED"), "COMMAND_STOP_UNCONFIRMED");
        assert_eq!(termination_error(false, "COMMAND_TIMEOUT"), "COMMAND_STOP_UNCONFIRMED");
        assert_eq!(termination_error(true, "CANCELLED"), "CANCELLED");
    }
    #[test]
    fn captures_stdout_and_nonzero_exit() {
        let cancel = AtomicBool::new(false);
        let out = run("echo hello", &cancel, Duration::from_secs(5)).unwrap();
        assert_eq!(out.code, 0);
        assert_eq!(out.stdout.trim(), "hello");
        let unicode = run("echo 日本語", &cancel, Duration::from_secs(5)).unwrap();
        assert_eq!(unicode.stdout.trim(), "日本語");
        #[cfg(windows)]
        let fail = "exit /b 7";
        #[cfg(unix)]
        let fail = "exit 7";
        assert_eq!(run(fail, &cancel, Duration::from_secs(5)).unwrap().code, 7);
    }
    #[test]
    fn refuses_invalid_and_already_cancelled_commands() {
        assert!(matches!(
            run(
                "echo a\necho b",
                &AtomicBool::new(false),
                Duration::from_secs(1)
            ),
            Err("COMMAND_INVALID")
        ));
        assert!(matches!(
            run("echo a", &AtomicBool::new(true), Duration::from_secs(1)),
            Err("CANCELLED")
        ));
    }
    #[test]
    fn stops_long_running_command_at_timeout() {
        #[cfg(windows)]
        let command = "ping -n 8 127.0.0.1 >nul";
        #[cfg(unix)]
        let command = "sleep 8";
        let start = Instant::now();
        assert!(matches!(
            run(command, &AtomicBool::new(false), Duration::from_millis(300)),
            Err("COMMAND_TIMEOUT")
        ));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    #[cfg(windows)]
    #[test]
    fn waits_for_background_child_or_terminates_it_at_timeout() {
        // The shell exits immediately; its background child stays in the job.
        let command = "start \"\" /b ping -n 3 127.0.0.1 >nul";
        let started = Instant::now();
        let output = run(command, &AtomicBool::new(false), Duration::from_secs(8)).unwrap();
        assert_eq!(output.code, 0);
        assert!(started.elapsed() >= Duration::from_millis(1200), "returned while child was running");
        let started = Instant::now();
        assert!(matches!(run(command, &AtomicBool::new(false), Duration::from_millis(300)), Err("COMMAND_TIMEOUT")));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
    #[cfg(windows)]
    #[test]
    fn cancellation_after_shell_exits_stops_its_background_child() {
        let dir = tempfile::tempdir().unwrap();
        let started = dir.path().join("started.txt");
        let marker = dir.path().join("must-not-exist.txt");
        std::fs::write(dir.path().join("child.cmd"),
            "@echo started > started.txt\r\n@ping -n 4 127.0.0.1 >nul\r\n@echo bad > must-not-exist.txt\r\n").unwrap();
        let command = format!("cd /D \"{}\" & start \"\" /b cmd /D /C child.cmd", dir.path().display());
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker = std::thread::spawn(move || run(&command, &flag, Duration::from_secs(10)));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !started.exists() && Instant::now() < deadline { std::thread::sleep(Duration::from_millis(10)); }
        assert!(started.exists(), "background child did not start");
        assert!(!marker.exists(), "side effect occurred before cancellation");
        // Allow the shell that used `start /b` to exit while its child runs.
        std::thread::sleep(Duration::from_millis(250));
        cancel.store(true, Ordering::Release);
        assert!(matches!(worker.join().unwrap(), Err("CANCELLED")));
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!marker.exists(), "background child continued after cancellation");
    }
    #[test]
    fn cancellation_stops_shell_before_following_side_effect() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("must-not-exist.txt");
        let started = dir.path().join("started.txt");
        #[cfg(windows)]
        let command = format!("echo started > \"{}\" & ping -n 4 127.0.0.1 >nul & echo bad > \"{}\"", started.display(), marker.display());
        #[cfg(unix)]
        let command = format!("echo started > '{}'; sleep 3; echo bad > '{}'", started.display(), marker.display());
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let worker = std::thread::spawn(move || run(&command, &worker_cancel, Duration::from_secs(10)));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !started.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(started.exists(), "shell did not start before the deadline");
        assert!(!marker.exists(), "side effect occurred before the stop request");
        cancel.store(true, Ordering::Release);
        assert!(matches!(worker.join().unwrap(), Err("CANCELLED")));
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!marker.exists());
    }
    #[test]
    fn timeout_stops_shell_before_following_side_effect() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("timeout-must-not-exist.txt");
        #[cfg(windows)]
        let command = format!("ping -n 3 127.0.0.1 >nul & echo bad > \"{}\"", marker.display());
        #[cfg(unix)]
        let command = format!("sleep 2; echo bad > '{}'", marker.display());
        assert!(matches!(run(&command, &AtomicBool::new(false), Duration::from_millis(300)), Err("COMMAND_TIMEOUT")));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!marker.exists());
    }

    #[test]
    fn command_supports_quoted_output_paths_with_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("file with spaces.txt");
        let command = format!("echo written > \"{}\"", marker.display());
        let output = run(&command, &AtomicBool::new(false), Duration::from_secs(5)).unwrap();
        assert_eq!(output.code, 0, "{}", output.stderr);
        assert_eq!(std::fs::read_to_string(marker).unwrap().trim(), "written");
    }

    #[cfg(windows)]
    #[test]
    fn command_supports_quoted_executable_path() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("shell with spaces.exe");
        std::fs::copy(std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("cmd.exe"), &executable).unwrap();
        let command = format!("\"{}\" /D /C echo nested", executable.display());
        let output = run(&command, &AtomicBool::new(false), Duration::from_secs(5)).unwrap();
        assert_eq!(output.code, 0, "{}", output.stderr);
        assert_eq!(output.stdout.trim(), "nested");
    }

}
