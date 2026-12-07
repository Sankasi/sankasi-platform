//! BL4774 — COVERAGE row 350: background job scheduler framing (SM36/SM37
//! equivalent).
//!
//! The queue primitives (enqueue/dequeue/cron/backoff) and the worker pool
//! already exist; this module adds the scheduler facade that a batch-admin
//! screen drives: define a scheduled job card, compute its next run from its
//! cron expression, and decide whether a due recurring card needs re-enqueue
//! after a run.

use crate::next_cron_time;
use chrono::{DateTime, Utc};

/// A scheduled background job as shown on the scheduler screen (SM37).
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledJob {
    pub name: String,
    pub kind: String,
    pub cron_expr: String,
    pub enabled: bool,
}

impl ScheduledJob {
    /// Validate a scheduler card: a name, a kind to dispatch, a parseable
    /// cron expression.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("job name must not be empty".into());
        }
        if self.kind.trim().is_empty() {
            return Err("job kind must not be empty".into());
        }
        if next_cron_time(&self.cron_expr).is_none() {
            return Err(format!("unparseable cron expression: {}", self.cron_expr));
        }
        Ok(())
    }

    /// When this card next fires (from now).
    pub fn next_run(&self) -> Option<DateTime<Utc>> {
        next_cron_time(&self.cron_expr)
    }

    /// After a successful run of a recurring card, when to enqueue the next
    /// occurrence. A disabled card does not recur.
    pub fn next_enqueue_after_run(&self) -> Option<DateTime<Utc>> {
        if self.enabled {
            self.next_run()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BL4774 row 350: a valid scheduler card validates and computes its next run.
    #[test]
    fn bl4774_scheduler_card_validates_and_schedules_next_run() {
        let j = ScheduledJob {
            name: "nightly-ledger-close".into(),
            kind: "ledger_close".into(),
            cron_expr: "daily 02:30".into(),
            enabled: true,
        };
        assert!(j.validate().is_ok());
        let next = j.next_run().expect("daily card must schedule");
        assert!(next > Utc::now(), "the next run must be in the future");
    }

    /// BL4774 row 350: invalid cards are rejected with a named reason.
    #[test]
    fn bl4774_scheduler_card_rejects_empty_fields_and_bad_cron() {
        let mut j = ScheduledJob {
            name: "".into(),
            kind: "k".into(),
            cron_expr: "daily 02:30".into(),
            enabled: true,
        };
        assert!(j.validate().is_err());
        j.name = "n".into();
        j.kind = "".into();
        assert!(j.validate().is_err());
        j.kind = "k".into();
        j.cron_expr = "every blue moon".into();
        assert!(j.validate().is_err(), "unparseable cron must be refused");
    }

    /// BL4774 row 350: an enabled recurring card re-enqueues after a run; a
    /// disabled one does not.
    #[test]
    fn bl4774_recurring_card_reenqueues_after_run_only_when_enabled() {
        let mut j = ScheduledJob {
            name: "poll".into(),
            kind: "poll".into(),
            cron_expr: "*/5 minute".into(),
            enabled: true,
        };
        assert!(j.next_enqueue_after_run().is_some());
        j.enabled = false;
        assert!(
            j.next_enqueue_after_run().is_none(),
            "a disabled card does not recur"
        );
    }
}
