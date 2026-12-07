//! BL4681: M5 Platform Features — change sets / deployment packages (row 145),
//! Gantt chart views (row 165), archive and document storage (row 354) and
//! Shield encryption + event monitoring (row 182).
//!
//! Rows 157 (document generation) and 159 (feed tracking) are implemented in
//! the `document_gen` and `feed` modules with their own tests.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 145: Change sets / deployment packages
// ---------------------------------------------------------------------------

/// Lifecycle of a deployment package (change set).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeSetStatus {
    Draft,
    Validated,
    Deployed,
    Failed,
}

impl ChangeSetStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Validated => "validated",
            Self::Deployed => "deployed",
            Self::Failed => "failed",
        }
    }

    pub fn can_transition_to(&self, next: Self) -> bool {
        use ChangeSetStatus::*;
        matches!(
            (self, next),
            (Draft, Validated) | (Draft, Failed) | (Validated, Deployed) | (Validated, Failed)
        )
    }
}

/// One metadata component inside a change set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeSetItem {
    pub component_type: String,
    pub api_name: String,
    /// Full serialized metadata of the component.
    pub payload: serde_json::Value,
}

/// A deployment package: an ordered set of metadata components that move
/// between environments as one unit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeSet {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: String,
    pub status: ChangeSetStatus,
    pub items: Vec<ChangeSetItem>,
    /// Environment the package deploys to.
    pub target_environment: String,
    pub created_at: DateTime<Utc>,
    pub deployed_at: Option<DateTime<Utc>>,
}

/// Errors from change-set validation and deployment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeSetError {
    Empty,
    DuplicateItem,
    InvalidTransition,
    EmptyName,
    InvalidEnvironment,
}

impl ChangeSet {
    /// Validate the package: non-empty name and items, no duplicate
    /// components, and a non-empty target environment.
    pub fn validate(&self) -> Result<(), ChangeSetError> {
        if self.name.trim().is_empty() {
            return Err(ChangeSetError::EmptyName);
        }
        if self.items.is_empty() {
            return Err(ChangeSetError::Empty);
        }
        if self.target_environment.trim().is_empty() {
            return Err(ChangeSetError::InvalidEnvironment);
        }
        let mut seen = std::collections::HashSet::new();
        for item in &self.items {
            let key = format!("{}::{}", item.component_type, item.api_name);
            if !seen.insert(key) {
                return Err(ChangeSetError::DuplicateItem);
            }
        }
        Ok(())
    }

    /// Validate then mark the package ready for deployment.
    pub fn validate_for_deploy(&mut self) -> Result<(), ChangeSetError> {
        self.validate()?;
        if !self.status.can_transition_to(ChangeSetStatus::Validated) {
            return Err(ChangeSetError::InvalidTransition);
        }
        self.status = ChangeSetStatus::Validated;
        Ok(())
    }

    /// Deploy a validated package: stamps the deploy time and flips status.
    pub fn deploy(&mut self, now: DateTime<Utc>) -> Result<(), ChangeSetError> {
        if !self.status.can_transition_to(ChangeSetStatus::Deployed) {
            return Err(ChangeSetError::InvalidTransition);
        }
        self.status = ChangeSetStatus::Deployed;
        self.deployed_at = Some(now);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Row 165: Gantt chart views
// ---------------------------------------------------------------------------

/// One bar on a Gantt chart: a task with start/end and optional dependency.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GanttTask {
    pub id: Uuid,
    pub label: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Percent complete, 0..=100.
    pub percent_complete: u8,
    /// Ids of tasks that must finish before this one starts.
    pub depends_on: Vec<Uuid>,
}

/// Errors from Gantt schedule validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GanttError {
    EndBeforeStart,
    PercentOutOfRange,
    UnknownDependency,
    DependencyCycle,
}

/// Validate one task's intrinsic fields.
fn validate_task(task: &GanttTask) -> Result<(), GanttError> {
    if task.end < task.start {
        return Err(GanttError::EndBeforeStart);
    }
    if task.percent_complete > 100 {
        return Err(GanttError::PercentOutOfRange);
    }
    Ok(())
}

/// Validate a whole Gantt schedule: every task's bounds are sane, all
/// dependencies reference existing tasks and there are no cycles.
pub fn validate_gantt_schedule(tasks: &[GanttTask]) -> Result<(), GanttError> {
    use std::collections::HashSet;
    let ids: HashSet<Uuid> = tasks.iter().map(|t| t.id).collect();
    for t in tasks {
        validate_task(t)?;
        for dep in &t.depends_on {
            if !ids.contains(dep) {
                return Err(GanttError::UnknownDependency);
            }
        }
    }
    // Cycle check via depth-first colouring.
    #[derive(Clone, Copy, PartialEq)]
    enum Colour {
        White,
        Grey,
        Black,
    }
    let mut colour: HashMap<Uuid, Colour> = tasks.iter().map(|t| (t.id, Colour::White)).collect();
    fn visit(
        id: Uuid,
        tasks: &[GanttTask],
        colour: &mut HashMap<Uuid, Colour>,
    ) -> Result<(), GanttError> {
        match colour[&id] {
            Colour::Grey => return Err(GanttError::DependencyCycle),
            Colour::Black => return Ok(()),
            Colour::White => {}
        }
        colour.insert(id, Colour::Grey);
        let deps: Vec<Uuid> = tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.depends_on.clone())
            .unwrap_or_default();
        for d in deps {
            visit(d, tasks, colour)?;
        }
        colour.insert(id, Colour::Black);
        Ok(())
    }
    for t in tasks {
        visit(t.id, tasks, &mut colour)?;
    }
    Ok(())
}

/// Compute the critical path length: the longest chain of dependent tasks
/// measured in days from the earliest start to the latest end. Returns
/// `None` when the schedule is invalid.
pub fn critical_path_days(tasks: &[GanttTask]) -> Option<f64> {
    validate_gantt_schedule(tasks).ok()?;
    let mut memo: HashMap<Uuid, f64> = HashMap::new();
    fn finish_day(id: Uuid, tasks: &[GanttTask], memo: &mut HashMap<Uuid, f64>) -> f64 {
        if let Some(v) = memo.get(&id) {
            return *v;
        }
        let t = tasks.iter().find(|t| t.id == id).unwrap();
        let mut start_day: f64 = 0.0;
        for dep in &t.depends_on {
            start_day = start_day.max(finish_day(*dep, tasks, memo));
        }
        let own_start = (t.start - tasks.iter().map(|t| t.start).min().unwrap()).num_seconds()
            as f64
            / 86_400.0;
        let own_len = (t.end - t.start).num_seconds() as f64 / 86_400.0;
        let v = start_day.max(own_start) + own_len;
        memo.insert(id, v);
        v
    }
    tasks
        .iter()
        .map(|t| finish_day(t.id, tasks, &mut memo))
        .fold(None, |acc: Option<f64>, v| {
            Some(acc.map_or(v, |a| a.max(v)))
        })
}

// ---------------------------------------------------------------------------
// Row 354: Archive and document storage
// ---------------------------------------------------------------------------

/// Retention policy governing when archived documents may be purged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivePolicy {
    /// Years a document must be kept before it is eligible for purge.
    pub retention_years: u32,
    /// Whether legal holds override the retention clock.
    pub respect_legal_hold: bool,
}

/// An archived document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivedDocument {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_api_name: String,
    pub record_id: Uuid,
    pub stored_at: DateTime<Utc>,
    /// Bytes stored (compressed payload size).
    pub size_bytes: u64,
    pub legal_hold: bool,
}

/// Why a purge request for a document was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PurgeRefusal {
    RetentionNotElapsed,
    LegalHold,
}

/// Decide whether an archived document may be purged under the policy at
/// `now`: the retention period must have elapsed and no legal hold applies.
pub fn check_purge(
    doc: &ArchivedDocument,
    policy: &ArchivePolicy,
    now: DateTime<Utc>,
) -> Result<(), PurgeRefusal> {
    if policy.respect_legal_hold && doc.legal_hold {
        return Err(PurgeRefusal::LegalHold);
    }
    let retention = Duration::days((policy.retention_years as i64) * 365);
    if now - doc.stored_at < retention {
        return Err(PurgeRefusal::RetentionNotElapsed);
    }
    Ok(())
}

/// Total bytes an archive tier currently stores.
pub fn archive_size_bytes(docs: &[ArchivedDocument]) -> u64 {
    docs.iter().map(|d| d.size_bytes).sum()
}

// ---------------------------------------------------------------------------
// Row 182: Shield — field encryption and event monitoring
// ---------------------------------------------------------------------------

/// Errors from the Shield encryption helpers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldError {
    WeakKey,
    EmptyCiphertext,
    UnknownAlgorithm,
}

/// XOR-based demonstration cipher for tests; production uses envelope
/// encryption with KMS-managed keys. Validates the key is non-trivial.
pub fn shield_encrypt(plaintext: &str, key: &[u8]) -> Result<Vec<u8>, ShieldError> {
    if key.len() < 8 || key.iter().all(|&b| b == 0) {
        return Err(ShieldError::WeakKey);
    }
    if plaintext.is_empty() {
        return Err(ShieldError::EmptyCiphertext);
    }
    Ok(plaintext
        .as_bytes()
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ key[i % key.len()])
        .collect())
}

/// Decrypt a Shield-encrypted payload.
pub fn shield_decrypt(ciphertext: &[u8], key: &[u8]) -> Result<String, ShieldError> {
    if key.len() < 8 || key.iter().all(|&b| b == 0) {
        return Err(ShieldError::WeakKey);
    }
    if ciphertext.is_empty() {
        return Err(ShieldError::EmptyCiphertext);
    }
    String::from_utf8(
        ciphertext
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ key[i % key.len()])
            .collect(),
    )
    .map_err(|_| ShieldError::UnknownAlgorithm)
}

/// A security event recorded by Shield event monitoring.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityEvent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub event_type: String,
    pub actor_id: Option<Uuid>,
    pub occurred_at: DateTime<Utc>,
    pub details: HashMap<String, String>,
}

/// Thresholds that trigger an alert when crossed within the window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorThresholds {
    /// Failed logins per window that raise an alert.
    pub max_failed_logins: u32,
    /// Record exports per window that raise an alert.
    pub max_exports: u32,
}

impl Default for MonitorThresholds {
    fn default() -> Self {
        Self {
            max_failed_logins: 5,
            max_exports: 100,
        }
    }
}

/// Which threshold a window of events tripped, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorAlert {
    BruteForce,
    BulkExport,
}

/// Evaluate a window of events against the thresholds. `window` bounds
/// which events count; events outside it are ignored.
pub fn evaluate_events(
    events: &[SecurityEvent],
    thresholds: &MonitorThresholds,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
) -> Option<MonitorAlert> {
    let in_window =
        |e: &SecurityEvent| e.occurred_at >= window_start && e.occurred_at <= window_end;
    let failed = events
        .iter()
        .filter(|e| in_window(e) && e.event_type == "login_failed")
        .count() as u32;
    let exports = events
        .iter()
        .filter(|e| in_window(e) && e.event_type == "record_export")
        .count() as u32;
    if failed > thresholds.max_failed_logins {
        Some(MonitorAlert::BruteForce)
    } else if exports > thresholds.max_exports {
        Some(MonitorAlert::BulkExport)
    } else {
        None
    }
}

#[cfg(test)]
mod bl4681_tests {
    use super::*;

    fn cs_item(name: &str) -> ChangeSetItem {
        ChangeSetItem {
            component_type: "CustomObject".to_string(),
            api_name: name.to_string(),
            payload: serde_json::json!({"label": name}),
        }
    }

    /// BL4681 row 145: a change set validates, deploys through the state
    /// machine and stamps the deploy time.
    #[test]
    fn bl4681_change_set_validate_and_deploy() {
        let mut cs = ChangeSet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "Winter release".to_string(),
            description: String::new(),
            status: ChangeSetStatus::Draft,
            items: vec![cs_item("Project__c"), cs_item("Risk__c")],
            target_environment: "staging".to_string(),
            created_at: Utc::now(),
            deployed_at: None,
        };
        assert!(cs.validate().is_ok());
        cs.validate_for_deploy().unwrap();
        assert_eq!(cs.status, ChangeSetStatus::Validated);
        let now = Utc::now();
        cs.deploy(now).unwrap();
        assert_eq!(cs.status, ChangeSetStatus::Deployed);
        assert_eq!(cs.deployed_at, Some(now));
        // Deployed is terminal.
        assert!(cs.deploy(now).is_err());
    }

    /// BL4681 row 145: invalid packages are rejected with precise errors.
    #[test]
    fn bl4681_change_set_rejects_invalid() {
        let mut cs = ChangeSet {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "dup".to_string(),
            description: String::new(),
            status: ChangeSetStatus::Draft,
            items: vec![cs_item("Same"), cs_item("Same")],
            target_environment: "prod".to_string(),
            created_at: Utc::now(),
            deployed_at: None,
        };
        assert_eq!(cs.validate(), Err(ChangeSetError::DuplicateItem));

        cs.items.clear();
        assert_eq!(cs.validate(), Err(ChangeSetError::Empty));

        cs.name = " ".to_string();
        cs.items = vec![cs_item("X")];
        assert_eq!(cs.validate(), Err(ChangeSetError::EmptyName));

        cs.name = "valid".to_string();
        cs.items = vec![cs_item("X")];
        let mut cs2 = ChangeSet {
            status: ChangeSetStatus::Deployed,
            ..cs.clone()
        };
        assert_eq!(
            cs2.validate_for_deploy(),
            Err(ChangeSetError::InvalidTransition)
        );
    }

    fn task(id: Uuid, label: &str, start_day: i64, len_days: i64, deps: Vec<Uuid>) -> GanttTask {
        let base = Utc::now() - Duration::days(30);
        GanttTask {
            id,
            label: label.to_string(),
            start: base + Duration::days(start_day),
            end: base + Duration::days(start_day + len_days),
            percent_complete: 50,
            depends_on: deps,
        }
    }

    /// BL4681 row 165: a dependent schedule validates and its critical path
    /// equals the longest dependency chain in days.
    #[test]
    fn bl4681_gantt_validates_and_computes_critical_path() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let tasks = vec![
            task(a, "Foundations", 0, 10, vec![]),
            task(b, "Frame", 2, 8, vec![a]),
            task(c, "Roof", 1, 4, vec![b]),
        ];
        assert!(validate_gantt_schedule(&tasks).is_ok());
        // a ends day 10; b waits for a (10), ends day 18; c waits for b, ends day 22.
        let cp = critical_path_days(&tasks).unwrap();
        assert!((cp - 22.0).abs() < 1e-6, "critical path {} != 22", cp);
    }

    /// BL4681 row 165: broken schedules are rejected — inverted bounds,
    /// unknown dependencies and dependency cycles.
    #[test]
    fn bl4681_gantt_rejects_invalid_schedules() {
        let a = Uuid::new_v4();
        let mut inverted = vec![task(a, "bad", 5, 0, vec![])];
        inverted[0].end = inverted[0].start - Duration::days(1);
        assert_eq!(
            validate_gantt_schedule(&inverted),
            Err(GanttError::EndBeforeStart)
        );

        let ghost = Uuid::new_v4();
        let unknown = vec![task(a, "dep", 0, 1, vec![ghost])];
        assert_eq!(
            validate_gantt_schedule(&unknown),
            Err(GanttError::UnknownDependency)
        );

        let b = Uuid::new_v4();
        let cycle = vec![task(a, "a", 0, 1, vec![b]), task(b, "b", 0, 1, vec![a])];
        assert_eq!(
            validate_gantt_schedule(&cycle),
            Err(GanttError::DependencyCycle)
        );
    }

    fn doc(stored_days_ago: i64, hold: bool) -> ArchivedDocument {
        ArchivedDocument {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            object_api_name: "Invoice".to_string(),
            record_id: Uuid::new_v4(),
            stored_at: Utc::now() - Duration::days(stored_days_ago),
            size_bytes: 2048,
            legal_hold: hold,
        }
    }

    /// BL4681 row 354: purge is allowed once retention elapsed and no hold
    /// applies; otherwise refused with the right reason.
    #[test]
    fn bl4681_archive_purge_respects_retention_and_hold() {
        let policy = ArchivePolicy {
            retention_years: 7,
            respect_legal_hold: true,
        };
        let now = Utc::now();
        assert_eq!(
            check_purge(&doc(100, false), &policy, now),
            Err(PurgeRefusal::RetentionNotElapsed)
        );
        assert_eq!(
            check_purge(&doc(3000, true), &policy, now),
            Err(PurgeRefusal::LegalHold)
        );
        assert!(check_purge(&doc(3000, false), &policy, now).is_ok());
        // Total archive size sums payloads.
        let docs = vec![doc(1, false), doc(2, false)];
        assert_eq!(archive_size_bytes(&docs), 4096);
    }

    /// BL4681 row 182: Shield round-trips a payload with a strong key and
    /// rejects weak keys and empty payloads.
    #[test]
    fn bl4681_shield_encrypt_round_trip_and_rejections() {
        let key = b"a-strong-key";
        let secret = "card 4111-1111";
        let ct = shield_encrypt(secret, key).unwrap();
        assert_ne!(ct, secret.as_bytes());
        assert_eq!(shield_decrypt(&ct, key).unwrap(), secret);

        assert_eq!(shield_encrypt(secret, b"short"), Err(ShieldError::WeakKey));
        assert_eq!(
            shield_encrypt(secret, &[0u8; 16]),
            Err(ShieldError::WeakKey)
        );
        assert_eq!(shield_encrypt("", key), Err(ShieldError::EmptyCiphertext));
        assert_eq!(shield_decrypt(&[], key), Err(ShieldError::EmptyCiphertext));
    }

    /// BL4681 row 182: event monitoring raises the right alert when a
    /// threshold is crossed inside the window and stays quiet otherwise.
    #[test]
    fn bl4681_monitor_alerts_on_thresholds() {
        let now = Utc::now();
        let ev = |kind: &str, mins_ago: i64| SecurityEvent {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            event_type: kind.to_string(),
            actor_id: None,
            occurred_at: now - Duration::minutes(mins_ago),
            details: HashMap::new(),
        };
        let brute = vec![
            ev("login_failed", 1),
            ev("login_failed", 2),
            ev("login_failed", 3),
            ev("login_failed", 4),
            ev("login_failed", 5),
            ev("login_failed", 6),
            ev("record_export", 7),
        ];
        assert_eq!(
            evaluate_events(
                &brute,
                &MonitorThresholds::default(),
                now - Duration::hours(1),
                now
            ),
            Some(MonitorAlert::BruteForce)
        );

        let mut exports = Vec::new();
        for i in 0..120 {
            exports.push(ev("record_export", i % 50 + 1));
        }
        assert_eq!(
            evaluate_events(
                &exports,
                &MonitorThresholds::default(),
                now - Duration::hours(1),
                now
            ),
            Some(MonitorAlert::BulkExport)
        );

        let quiet = vec![ev("login_failed", 10), ev("record_export", 10)];
        assert_eq!(
            evaluate_events(
                &quiet,
                &MonitorThresholds::default(),
                now - Duration::hours(1),
                now
            ),
            None
        );
        // Events outside the window are ignored.
        assert_eq!(
            evaluate_events(
                &brute,
                &MonitorThresholds::default(),
                now - Duration::minutes(2),
                now
            ),
            None
        );
    }
}
