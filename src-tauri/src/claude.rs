//! Запуск Claude Code. Застосунок не читає облікових даних: вхід в акаунт
//! і запит до сервера лишаються всередині `claude`.

use std::{
    env,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use chrono::Utc;
use serde::Serialize;

use crate::usage::{parse_stream, ParseError, Snapshot};

const TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchError {
    NotInstalled,
    NotSignedIn,
    NoPlanData,
    Unavailable,
    TimedOut,
}

/// Програми з Finder не бачать PATH із терміналу, тому спершу перевіряємо
/// звичні місця встановлення.
fn locate() -> Option<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(path) = env::var_os("TOKENS_MONITOR_CLAUDE") {
        candidates.push(path.into());
    }
    if cfg!(windows) {
        candidates.extend(home.map(|h| h.join(".local/bin/claude.exe")));
        candidates.extend(
            env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("npm").join("claude.cmd")),
        );
    } else {
        candidates.extend(home.map(|h| h.join(".local/bin/claude")));
        candidates.push("/opt/homebrew/bin/claude".into());
        candidates.push("/usr/local/bin/claude".into());
    }
    if let Some(path) = env::var_os("PATH") {
        let name = if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        };
        candidates.extend(env::split_paths(&path).map(|dir| dir.join(name)));
    }
    candidates.into_iter().find(|path| path.is_file())
}

fn command(claude: &Path, workdir: &Path) -> Command {
    let mut command = Command::new(claude);
    command
        .current_dir(workdir)
        // Ключ API підмінив би вхід із підпискою, а ліміти є лише в неї.
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

struct Output {
    success: bool,
    stdout: String,
}

fn run(mut command: Command, timeout: Duration) -> Result<Output, FetchError> {
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| FetchError::Unavailable)?;
    let mut pipe = child.stdout.take().expect("stdout is piped");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(Output {
                    success: status.success(),
                    stdout: reader.join().unwrap_or_default(),
                })
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match result {
                    Ok(_) => FetchError::TimedOut,
                    Err(_) => FetchError::Unavailable,
                });
            }
        }
    }
}

pub fn fetch(workdir: &Path) -> Result<Snapshot, FetchError> {
    let claude = locate().ok_or(FetchError::NotInstalled)?;

    let mut usage = command(&claude, workdir);
    usage.args([
        "-p",
        "/usage",
        "--output-format",
        "stream-json",
        "--verbose",
        "--no-session-persistence",
        // Хуки та MCP-сервери користувача не мають запускатися щодві хвилини.
        "--strict-mcp-config",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ]);
    let output = run(usage, TIMEOUT)?;

    match parse_stream(&output.stdout, Utc::now()) {
        Ok(snapshot) => Ok(snapshot),
        Err(ParseError::LimitsUnavailable) => Err(FetchError::Unavailable),
        Err(ParseError::NoReport) => {
            let mut status = command(&claude, workdir);
            status.args(["auth", "status"]);
            let signed_in = run(status, TIMEOUT)?.success;
            Err(match (signed_in, output.success) {
                (false, _) => FetchError::NotSignedIn,
                (true, true) => FetchError::NoPlanData,
                (true, false) => FetchError::Unavailable,
            })
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn collects_output_and_status() {
        let output = run(shell("echo hi; exit 3"), TIMEOUT).unwrap();
        assert_eq!(output.stdout, "hi\n");
        assert!(!output.success);
    }

    #[test]
    fn stops_a_hung_process() {
        let started = Instant::now();
        let result = run(shell("exec sleep 30"), Duration::from_millis(200));
        assert_eq!(result.err(), Some(FetchError::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
