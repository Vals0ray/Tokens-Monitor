//! Runs Claude Code. The app never reads credentials: the sign-in and the
//! server request stay inside `claude`.

use std::{
    env, fs,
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
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchError {
    NotInstalled,
    NotSignedIn,
    NoPlanData,
    Unavailable,
    TimedOut,
}

/// The copy that ships with Claude Desktop. Its path contains the version and
/// changes with updates, so we look it up before every run.
fn bundled(root: &Path) -> Option<PathBuf> {
    fn find(dir: &Path, depth: u8) -> Option<PathBuf> {
        let direct = if cfg!(windows) {
            dir.join("claude.exe")
        } else {
            dir.join("claude.app/Contents/MacOS/claude")
        };
        if direct.is_file() {
            return Some(direct);
        }
        if depth == 0 {
            return None;
        }
        subdirs(dir).find_map(|sub| find(&sub, depth - 1))
    }

    let mut versions: Vec<(Vec<u32>, PathBuf)> = subdirs(root)
        .filter_map(|dir| Some((version(dir.file_name()?.to_str()?)?, dir)))
        .collect();
    versions.sort();
    versions.iter().rev().find_map(|(_, dir)| find(dir, 2))
}

fn subdirs(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
}

fn version(name: &str) -> Option<Vec<u32>> {
    name.split('.').map(|part| part.parse().ok()).collect()
}

fn desktop_roots(home: Option<&Path>) -> Vec<PathBuf> {
    if !cfg!(windows) {
        return home
            .map(|h| h.join("Library/Application Support/Claude/claude-code"))
            .into_iter()
            .collect();
    }
    let mut roots = Vec::new();
    if let Some(dir) = env::var_os("APPDATA") {
        roots.push(PathBuf::from(dir).join("Claude").join("claude-code"));
    }
    // The MSIX-packaged app keeps its data in a separate folder.
    if let Some(dir) = env::var_os("LOCALAPPDATA") {
        let packages = PathBuf::from(dir).join("Packages");
        roots.extend(
            subdirs(&packages)
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("Claude_"))
                })
                .map(|p| p.join("LocalCache/Roaming/Claude/claude-code")),
        );
    }
    roots
}

/// A standalone Claude Code comes first because it may already be signed in.
/// Apps launched from Finder do not see the terminal PATH, so we also check
/// the usual install locations.
fn locate() -> Option<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(path) = env::var_os("TOKENS_MONITOR_CLAUDE") {
        candidates.push(path.into());
    }
    if cfg!(windows) {
        candidates.extend(home.as_ref().map(|h| h.join(".local/bin/claude.exe")));
        candidates.extend(
            env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("npm").join("claude.cmd")),
        );
    } else {
        candidates.extend(home.as_ref().map(|h| h.join(".local/bin/claude")));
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
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .or_else(|| {
            desktop_roots(home.as_deref())
                .iter()
                .find_map(|root| bundled(root))
        })
}

fn command(claude: &Path, workdir: &Path) -> Command {
    let mut command = Command::new(claude);
    command
        .current_dir(workdir)
        // An API key would replace the subscription sign-in, and only that has limits.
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

/// Opens Anthropic's sign-in page in the browser and waits for the person to
/// finish. Claude Code itself stores the sign-in.
pub fn sign_in(workdir: &Path) -> bool {
    let Some(claude) = locate() else {
        return false;
    };
    let mut login = command(&claude, workdir);
    login.args(["auth", "login", "--claudeai"]);
    run(login, SIGN_IN_TIMEOUT).is_ok_and(|output| output.success)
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
        // The user's hooks and MCP servers must not start every two minutes.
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
    fn picks_the_newest_bundled_copy() {
        let root = env::temp_dir().join(format!("tokens-monitor-{}", std::process::id()));
        for dir in ["2.1.99/a1", "2.1.355/b2", "2.1.400"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for dir in ["2.1.99/a1", "2.1.355/b2"] {
            let bin = root.join(dir).join("claude.app/Contents/MacOS");
            fs::create_dir_all(&bin).unwrap();
            fs::write(bin.join("claude"), "").unwrap();
        }
        let found = bundled(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            found,
            Some(root.join("2.1.355/b2/claude.app/Contents/MacOS/claude"))
        );
    }

    #[test]
    fn stops_a_hung_process() {
        let started = Instant::now();
        let result = run(shell("exec sleep 30"), Duration::from_millis(200));
        assert_eq!(result.err(), Some(FetchError::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
