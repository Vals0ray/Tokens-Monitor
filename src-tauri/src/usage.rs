//! Parses the `/usage` report. Claude Code marks its format as experimental,
//! so everything that depends on it lives here.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Limit {
    pub kind: String,
    /// The model or surface the limit applies to, unless it is a general one.
    pub scope: Option<String>,
    pub percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
    pub severity: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub limits: Vec<Limit>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, PartialEq)]
pub enum ParseError {
    /// Claude Code answered without a plan report: no subscription sign-in or
    /// an outdated version.
    NoReport,
    /// The report is there, but the server returned no limits this time.
    LimitsUnavailable,
}

#[derive(Deserialize)]
struct RawLimit {
    kind: String,
    percent: f64,
    resets_at: Option<DateTime<Utc>>,
    severity: Option<String>,
    scope: Option<RawScope>,
}

#[derive(Deserialize)]
struct RawScope {
    model: Option<RawName>,
    surface: Option<RawName>,
}

#[derive(Deserialize)]
struct RawName {
    display_name: String,
}

impl From<RawLimit> for Limit {
    fn from(raw: RawLimit) -> Self {
        Limit {
            kind: raw.kind,
            scope: raw
                .scope
                .and_then(|s| s.model.or(s.surface))
                .map(|n| n.display_name),
            percent: raw.percent,
            resets_at: raw.resets_at,
            severity: raw.severity.unwrap_or_else(|| "normal".into()),
        }
    }
}

/// Reads the output of `claude -p "/usage" --output-format stream-json`.
pub fn parse_stream(output: &str, now: DateTime<Utc>) -> Result<Snapshot, ParseError> {
    let report = output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|mut message| match message.get_mut("usage_report") {
            Some(report) if !report.is_null() => Some(report.take()),
            _ => None,
        })
        .ok_or(ParseError::NoReport)?;

    let rows = report
        .pointer("/rate_limits/limits")
        .and_then(Value::as_array)
        .ok_or(ParseError::LimitsUnavailable)?;

    // An unfamiliar row must not hide the other limits.
    let limits: Vec<Limit> = rows
        .iter()
        .filter_map(|row| RawLimit::deserialize(row).ok())
        .map(Limit::from)
        .collect();

    if limits.is_empty() {
        return Err(ParseError::LimitsUnavailable);
    }
    Ok(Snapshot {
        limits,
        fetched_at: now,
    })
}

impl Limit {
    fn expired(&self, now: DateTime<Utc>) -> bool {
        self.resets_at.is_some_and(|t| t <= now)
    }
}

impl Snapshot {
    /// Limits for the menu bar: the session, then the general weekly one.
    fn headline(&self) -> impl Iterator<Item = &Limit> {
        ["session", "weekly_all"]
            .into_iter()
            .filter_map(|kind| self.limits.iter().find(|l| l.kind == kind))
    }

    /// Percentages of the headline limits; `None` once a window has expired.
    pub fn current(&self, now: DateTime<Utc>) -> impl Iterator<Item = Option<f64>> + '_ {
        self.headline()
            .map(move |limit| (!limit.expired(now)).then_some(limit.percent))
    }

    pub fn title(&self, now: DateTime<Utc>) -> String {
        let parts: Vec<String> = self
            .current(now)
            .map(|percent| percent.map_or("—".into(), |p| format!("{p:.0}%")))
            .collect();
        if parts.is_empty() {
            "—".into()
        } else {
            parts.join(" · ")
        }
    }

    /// The fullest of the current menu bar limits.
    pub fn fullest(&self, now: DateTime<Utc>) -> Option<&Limit> {
        self.headline()
            .filter(|l| !l.expired(now))
            .max_by(|a, b| a.percent.total_cmp(&b.percent))
    }

    pub fn next_reset(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.limits
            .iter()
            .filter_map(|l| l.resets_at)
            .filter(|t| *t > now)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Written from the SDKUsageReport description in the Agent SDK docs.
    const REPORT: &str = r#"{"type":"system","subtype":"init"}
{"type":"assistant","message":{"content":[]},"usage_report":{"session":{},"rate_limits":{"limits":[{"kind":"session","group":"session","percent":42.4,"resets_at":"2026-12-23T22:00:00Z","severity":"normal","is_active":true},{"kind":"weekly_all","group":"weekly","percent":81,"resets_at":"2026-12-28T09:00:00+00:00","scope":null,"severity":"warning","is_active":false},{"kind":"weekly_scoped","group":"weekly","percent":7,"resets_at":null,"scope":{"model":{"display_name":"Fable"},"surface":null},"severity":"normal","is_active":false}]}}}
{"type":"result","is_error":false}"#;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn snapshot() -> Snapshot {
        parse_stream(REPORT, at("2026-12-23T20:00:00Z")).unwrap()
    }

    #[test]
    fn reads_all_rows() {
        let s = snapshot();
        assert_eq!(s.limits.len(), 3);
        assert_eq!(s.limits[2].scope.as_deref(), Some("Fable"));
        assert_eq!(s.limits[1].severity, "warning");
    }

    #[test]
    fn title_shows_session_then_week() {
        assert_eq!(snapshot().title(at("2026-12-23T20:00:00Z")), "42% · 81%");
    }

    #[test]
    fn expired_window_is_not_shown_as_current() {
        let now = at("2026-12-23T22:00:01Z");
        let s = snapshot();
        assert_eq!(s.title(now), "— · 81%");
        assert_eq!(s.next_reset(now), Some(at("2026-12-28T09:00:00Z")));
    }

    #[test]
    fn plan_without_session_limit_shows_week_only() {
        let mut s = snapshot();
        s.limits.remove(0);
        assert_eq!(s.title(at("2026-12-23T20:00:00Z")), "81%");
    }

    #[test]
    fn fullest_limit_drives_the_icon() {
        let s = snapshot();
        let fullest = s.fullest(at("2026-12-23T20:00:00Z")).unwrap();
        assert_eq!(fullest.kind, "weekly_all");
    }

    #[test]
    fn missing_report_and_missing_limits_differ() {
        let now = Utc::now();
        assert_eq!(
            parse_stream(r#"{"type":"assistant"}"#, now),
            Err(ParseError::NoReport)
        );
        assert_eq!(
            parse_stream(r#"{"usage_report":{"rate_limits":null}}"#, now),
            Err(ParseError::LimitsUnavailable)
        );
    }

    #[test]
    fn unknown_row_does_not_hide_the_rest() {
        let out = r#"{"usage_report":{"rate_limits":{"limits":[{"kind":"new"},{"kind":"session","percent":5,"resets_at":null}]}}}"#;
        assert_eq!(parse_stream(out, Utc::now()).unwrap().limits.len(), 1);
    }
}
