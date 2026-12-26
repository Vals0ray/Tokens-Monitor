//! Background polling: interval, backoff after errors and last known data.

use std::{
    sync::{
        mpsc::{Receiver, RecvTimeoutError},
        Mutex,
    },
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::{claude::FetchError, sessions::SessionShare, usage::Snapshot};

const INTERVAL: Duration = Duration::from_secs(120);
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);
const MIN_GAP: Duration = Duration::from_secs(10);
/// A small margin so the server has time to start the new limit window.
const RESET_GRACE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default, Serialize)]
pub struct State {
    /// Last successful data; kept after an error.
    pub snapshot: Option<Snapshot>,
    pub error: Option<FetchError>,
    /// Refreshed on its own, slower schedule.
    pub sessions: Vec<SessionShare>,
}

impl State {
    fn apply(&mut self, result: Result<Snapshot, FetchError>) {
        match result {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn title(&self, now: DateTime<Utc>) -> String {
        match (&self.snapshot, self.error) {
            (Some(snapshot), None) => snapshot.title(now),
            (Some(snapshot), Some(_)) => format!("{} ⚠", snapshot.title(now)),
            (None, Some(_)) => "⚠".into(),
            (None, None) => "…".into(),
        }
    }
}

fn next_delay(failures: u32, snapshot: Option<&Snapshot>, now: DateTime<Utc>) -> Duration {
    if failures > 0 {
        return (INTERVAL * 2u32.pow(failures.min(8))).min(MAX_BACKOFF);
    }
    snapshot
        .and_then(|s| s.next_reset(now))
        .and_then(|reset| (reset - now).to_std().ok())
        .map_or(INTERVAL, |until| (until + RESET_GRACE).min(INTERVAL))
        .max(MIN_GAP)
}

/// Runs while the `wake` sender exists; each message asks to refresh the data
/// sooner, but no more than once per `MIN_GAP`.
pub fn run(
    state: &Mutex<State>,
    wake: Receiver<()>,
    fetch: impl Fn() -> Result<Snapshot, FetchError>,
    publish: impl Fn(&State),
) {
    let mut failures = 0;
    loop {
        let result = fetch();
        failures = if result.is_ok() { 0 } else { failures + 1 };
        let fetched = Instant::now();

        let current = {
            let mut state = state.lock().unwrap();
            state.apply(result);
            state.clone()
        };
        publish(&current);

        let mut delay = next_delay(failures, current.snapshot.as_ref(), Utc::now());
        loop {
            match wake.recv_timeout(delay.saturating_sub(fetched.elapsed())) {
                // Too soon for another request: honour it once the gap has passed.
                Ok(()) if fetched.elapsed() < MIN_GAP => delay = MIN_GAP,
                Ok(()) | Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::Limit;

    fn snapshot(now: DateTime<Utc>, reset_in: i64) -> Snapshot {
        Snapshot {
            limits: vec![Limit {
                kind: "session".into(),
                scope: None,
                percent: 42.0,
                resets_at: Some(now + chrono::Duration::seconds(reset_in)),
                severity: "normal".into(),
            }],
            fetched_at: now,
        }
    }

    #[test]
    fn polls_right_after_a_reset() {
        let now = Utc::now();
        let delay = |reset_in| next_delay(0, Some(&snapshot(now, reset_in)), now).as_secs();
        assert_eq!(delay(3600), 120);
        assert_eq!(delay(60), 65);
        assert_eq!(delay(1), 10);
    }

    #[test]
    fn backs_off_after_failures() {
        let delay = |failures| next_delay(failures, None, Utc::now()).as_secs();
        assert_eq!(delay(1), 240);
        assert_eq!(delay(2), 480);
        assert_eq!(delay(100), 1800);
    }

    #[test]
    fn failure_keeps_last_numbers_and_marks_them() {
        let now = Utc::now();
        let mut state = State::default();
        assert_eq!(state.title(now), "…");
        state.apply(Ok(snapshot(now, 3600)));
        assert_eq!(state.title(now), "42%");
        state.apply(Err(FetchError::Unavailable));
        assert_eq!(state.title(now), "42% ⚠");
    }
}
