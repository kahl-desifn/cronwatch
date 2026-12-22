//! A watched job and the rule that decides whether it has gone quiet.

use serde::{Deserialize, Serialize};

/// One watched job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Short id used in the ping URL.
    pub id: String,
    /// Human name shown on the dashboard.
    pub name: String,
    /// How often the job is expected to ping, in seconds.
    pub period_seconds: i64,
    /// Extra slack before the job counts as late.
    pub grace_seconds: i64,
    /// Where an alert is `POST`ed, as JSON.
    pub webhook: String,
    /// Last ping, seconds since the epoch.
    pub last_ping: Option<i64>,
    /// When the last alert was sent, so a quiet job alerts once, not every tick.
    pub last_alert: Option<i64>,
}

impl Check {
    /// Seconds after the last ping (or creation) before the job is late.
    #[must_use]
    pub fn deadline(&self) -> i64 {
        self.period_seconds + self.grace_seconds
    }

    /// Whether the job is late at `now`.
    #[must_use]
    pub fn is_late(&self, now: i64) -> bool {
        let Some(last) = self.last_ping else {
            return false;
        };
        now - last > self.deadline()
    }

    /// Whether an alert is owed at `now`: late, and not already alerted since
    /// the last ping.
    #[must_use]
    pub fn alert_due(&self, now: i64) -> bool {
        if !self.is_late(now) {
            return false;
        }
        match self.last_alert {
            None => true,
            Some(alerted) => self.last_ping.is_some_and(|ping| alerted < ping),
        }
    }

    /// Seconds since the last ping, for the dashboard.
    #[must_use]
    pub fn silence_seconds(&self, now: i64) -> Option<i64> {
        self.last_ping.map(|last| now - last)
    }
}

/// The body sent to a webhook.
#[derive(Debug, Clone, Serialize)]
pub struct AlertBody {
    /// The check that went quiet.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Seconds since the last ping.
    pub silence_seconds: i64,
    /// The deadline that was missed.
    pub deadline_seconds: i64,
    /// Human-readable summary, so a chat webhook reads well without parsing.
    pub text: String,
}

impl AlertBody {
    /// Build the body for a late check at `now`.
    #[must_use]
    pub fn for_check(check: &Check, now: i64) -> Self {
        let silence = check.silence_seconds(now).unwrap_or_default();
        Self {
            id: check.id.clone(),
            name: check.name.clone(),
            silence_seconds: silence,
            deadline_seconds: check.deadline(),
            text: format!(
                "{} has not pinged for {}s (deadline {}s)",
                check.name,
                silence,
                check.deadline()
            ),
        }
    }
}
