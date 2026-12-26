//! The sessions that used the most over the last 7 days. Claude Code reports
//! them by hashed id, and Claude Desktop's own session files hold the titles.
//!
//! The `get_usage` request is not a documented interface, so any surprise here
//! means "no list", never an error for the whole app.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const SHOWN: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionShare {
    pub title: Option<String>,
    /// Share of all usage from this computer, 0-100.
    pub percent: f64,
}

#[derive(Deserialize)]
struct RawSession {
    session_id: Option<String>,
    /// Pairs of a time bucket and the usage weight in it.
    usage: Vec<(f64, f64)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesktopSession {
    cli_session_id: Option<String>,
    title: Option<String>,
}

pub fn heaviest(response: &Value, titles: &HashMap<String, String>) -> Vec<SessionShare> {
    let rows = response
        .pointer("/behaviors/session_usage/sessions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut sessions: Vec<(Option<String>, f64)> = rows
        .iter()
        .filter_map(|row| RawSession::deserialize(row).ok())
        .map(|raw| (raw.session_id, raw.usage.iter().map(|(_, w)| w).sum()))
        .collect();

    let total: f64 = sessions.iter().map(|(_, weight)| weight).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    sessions.sort_by(|a, b| b.1.total_cmp(&a.1));
    sessions
        .into_iter()
        // Usage without an id belongs to no single session.
        .filter_map(|(id, weight)| Some((id?, weight)))
        .take(SHOWN)
        .map(|(id, weight)| SessionShare {
            title: titles.get(&id).cloned(),
            percent: weight / total * 100.0,
        })
        .collect()
}

/// Session titles by the hashed id that Claude Code reports.
pub fn titles(roots: &[PathBuf]) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for root in roots {
        collect(root, 4, &mut found);
    }
    found
}

fn collect(dir: &Path, depth: u8, found: &mut HashMap<String, String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect(&path, depth - 1, found);
            }
        } else if is_session_file(&path) {
            let session = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<DesktopSession>(&bytes).ok());
            if let Some(DesktopSession {
                cli_session_id: Some(id),
                title: Some(title),
            }) = session
            {
                found.insert(hashed(&id), title);
            }
        }
    }
}

fn is_session_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("local_") && name.ends_with(".json"))
}

fn hashed(id: &str) -> String {
    let digest = Sha256::digest(id.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256_{hex}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response() -> Value {
        json!({"behaviors": {"session_usage": {"bucket_ms": 300000, "sessions": [
            {"session_id": hashed("small"), "usage": [[1, 50]]},
            {"session_id": null, "usage": [[1, 250]]},
            {"session_id": hashed("big"), "usage": [[1, 300], [2, 300]]},
            {"session_id": hashed("mid"), "usage": [[2, 75]]},
            {"session_id": hashed("tiny"), "usage": [[2, 25]]},
            {"unexpected": true}
        ]}}})
    }

    #[test]
    fn lists_the_heaviest_sessions_first() {
        let titles = HashMap::from([(hashed("big"), "Build the app".to_string())]);
        let shares = heaviest(&response(), &titles);
        let percents: Vec<f64> = shares.iter().map(|s| s.percent).collect();
        assert_eq!(percents, [60.0, 7.5, 5.0]);
        assert_eq!(shares[0].title.as_deref(), Some("Build the app"));
        assert_eq!(shares[1].title, None);
    }

    #[test]
    fn missing_data_gives_an_empty_list() {
        for value in [json!({}), json!({"behaviors": null})] {
            assert_eq!(heaviest(&value, &HashMap::new()), []);
        }
    }

    #[test]
    fn reads_titles_from_nested_session_files() {
        let root = std::env::temp_dir().join(format!("tokens-monitor-s-{}", std::process::id()));
        let dir = root.join("account/project");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("local_1.json"),
            r#"{"cliSessionId":"abc","title":"My task","other":[1]}"#,
        )
        .unwrap();
        fs::write(dir.join("local_2.json"), "not json").unwrap();
        fs::write(
            dir.join("notes.json"),
            r#"{"cliSessionId":"x","title":"No"}"#,
        )
        .unwrap();
        let found = titles(std::slice::from_ref(&root));
        fs::remove_dir_all(&root).unwrap();
        // The hash of "abc" is the published SHA-256 test vector.
        let key = "sha256_ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(found, HashMap::from([(key.into(), "My task".into())]));
    }
}
