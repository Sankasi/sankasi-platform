//! # sankasi-field-service
//!
//! Field Service management for the Sankasi Platform (BL4588).
//!
//! Work orders, service appointments, technicians with skills and territories,
//! a greedy scheduling optimiser with constraint satisfaction, and a mobile-friendly
//! job view API.
//!
//! See `docs/specs/field-service.md` for the full specification.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors returned by the field service subsystem.
#[derive(Debug, thiserror::Error)]
pub enum FieldServiceError {
    #[error("validation: {0}")]
    Validation(String),
    #[error("invalid status transition from {from} to {to}")]
    InvalidStatusTransition { from: String, to: String },
    #[error("work order {id} not found")]
    WorkOrderNotFound { id: Uuid },
    #[error("technician {id} not found")]
    TechnicianNotFound { id: Uuid },
    #[error("no eligible technician for work order {wo_id}")]
    NoEligibleTechnician { wo_id: Uuid },
}

pub type Result<T> = std::result::Result<T, FieldServiceError>;

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// Work order status lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkOrderStatus {
    Draft,
    Scheduled,
    InProgress,
    Completed,
    Cancelled,
}

impl WorkOrderStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Scheduled => "scheduled",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Check whether transitioning from `self` to `target` is valid.
    pub fn can_transition_to(&self, target: WorkOrderStatus) -> bool {
        matches!(
            (self, target),
            (Self::Draft, Self::Scheduled)
                | (Self::Draft, Self::Cancelled)
                | (Self::Scheduled, Self::InProgress)
                | (Self::Scheduled, Self::Cancelled)
                | (Self::InProgress, Self::Completed)
                | (Self::InProgress, Self::Cancelled)
        )
    }
}

/// A technician who performs field service work.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Technician {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub skills: Vec<String>,
    pub territories: Vec<String>,
    pub max_daily_hours: Decimal,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A field service work order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub wo_number: String,
    pub title: String,
    pub description: Option<String>,
    pub status: WorkOrderStatus,
    pub priority: u8,
    pub required_skills: Vec<String>,
    pub territory: String,
    pub estimated_minutes: u32,
    pub earliest_start: DateTime<Utc>,
    pub latest_end: DateTime<Utc>,
    pub assigned_technician_id: Option<Uuid>,
    pub scheduled_start: Option<DateTime<Utc>>,
    pub scheduled_end: Option<DateTime<Utc>>,
    pub actual_start: Option<DateTime<Utc>>,
    pub actual_end: Option<DateTime<Utc>>,
    pub customer_name: Option<String>,
    pub customer_address: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A proposed assignment from the scheduler (not yet persisted).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleProposal {
    pub work_order_id: Uuid,
    pub technician_id: Uuid,
    pub scheduled_start: DateTime<Utc>,
    pub scheduled_end: DateTime<Utc>,
}

/// Mobile-friendly job view for a technician's daily schedule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobView {
    pub work_order_id: Uuid,
    pub wo_number: String,
    pub title: String,
    pub customer_name: Option<String>,
    pub customer_address: Option<String>,
    pub scheduled_start: DateTime<Utc>,
    pub scheduled_end: DateTime<Utc>,
    pub status: WorkOrderStatus,
    pub priority: u8,
}

// ---------------------------------------------------------------------------
// In-memory store (for library-level logic; DB persistence is in the API layer)
// ---------------------------------------------------------------------------

/// Occupied time slots per technician: (start, end) pairs.
type OccupiedSlots = std::collections::HashMap<Uuid, Vec<(DateTime<Utc>, DateTime<Utc>)>>;

/// In-memory field service store for testing and library-level operations.
#[derive(Debug, Default)]
pub struct FieldServiceStore {
    pub technicians: Vec<Technician>,
    pub work_orders: Vec<WorkOrder>,
    pub territories: Vec<ServiceTerritory>,
}

impl FieldServiceStore {
    pub fn new() -> Self {
        Self::default()
    }

    // -- Technician CRUD --

    pub fn create_technician(&mut self, tech: Technician) -> &Technician {
        self.technicians.push(tech);
        self.technicians.last().unwrap()
    }

    pub fn get_technician(&self, id: Uuid) -> Option<&Technician> {
        self.technicians.iter().find(|t| t.id == id)
    }

    pub fn list_technicians(&self, tenant_id: Uuid) -> Vec<&Technician> {
        self.technicians
            .iter()
            .filter(|t| t.tenant_id == tenant_id)
            .collect()
    }

    /// Filter technicians by required skills (all must be present).
    pub fn technicians_with_skills(&self, required: &[String]) -> Vec<&Technician> {
        self.technicians
            .iter()
            .filter(|t| t.active && required.iter().all(|s| t.skills.contains(s)))
            .collect()
    }

    /// Filter technicians by territory.
    pub fn technicians_in_territory(&self, territory: &str) -> Vec<&Technician> {
        self.technicians
            .iter()
            .filter(|t| t.active && t.territories.contains(&territory.to_string()))
            .collect()
    }

    // -- Work Order CRUD --

    pub fn create_work_order(&mut self, wo: WorkOrder) -> Result<&WorkOrder> {
        if wo.priority < 1 || wo.priority > 5 {
            return Err(FieldServiceError::Validation("priority must be 1-5".into()));
        }
        if wo.estimated_minutes == 0 {
            return Err(FieldServiceError::Validation(
                "estimated_minutes must be > 0".into(),
            ));
        }
        if wo.earliest_start >= wo.latest_end {
            return Err(FieldServiceError::Validation(
                "earliest_start must be before latest_end".into(),
            ));
        }
        self.work_orders.push(wo);
        Ok(self.work_orders.last().unwrap())
    }

    pub fn get_work_order(&self, id: Uuid) -> Option<&WorkOrder> {
        self.work_orders.iter().find(|w| w.id == id)
    }

    pub fn get_work_order_mut(&mut self, id: Uuid) -> Option<&mut WorkOrder> {
        self.work_orders.iter_mut().find(|w| w.id == id)
    }

    /// Transition a work order's status with validation.
    pub fn transition_status(&mut self, id: Uuid, new_status: WorkOrderStatus) -> Result<()> {
        let wo = self
            .work_orders
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or(FieldServiceError::WorkOrderNotFound { id })?;

        if !wo.status.can_transition_to(new_status) {
            return Err(FieldServiceError::InvalidStatusTransition {
                from: wo.status.as_str().to_string(),
                to: new_status.as_str().to_string(),
            });
        }

        wo.status = new_status;
        wo.updated_at = Utc::now();

        // Clear assignment on cancel
        if new_status == WorkOrderStatus::Cancelled {
            wo.assigned_technician_id = None;
            wo.scheduled_start = None;
            wo.scheduled_end = None;
        }

        Ok(())
    }

    /// Record actual start time for a work order.
    pub fn start_job(&mut self, id: Uuid) -> Result<()> {
        let wo = self
            .work_orders
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or(FieldServiceError::WorkOrderNotFound { id })?;

        if wo.status != WorkOrderStatus::Scheduled {
            return Err(FieldServiceError::InvalidStatusTransition {
                from: wo.status.as_str().to_string(),
                to: "in_progress".to_string(),
            });
        }

        wo.status = WorkOrderStatus::InProgress;
        wo.actual_start = Some(Utc::now());
        wo.updated_at = Utc::now();
        Ok(())
    }

    /// Record actual end time and optional notes for a work order.
    pub fn complete_job(&mut self, id: Uuid, notes: Option<String>) -> Result<()> {
        let wo = self
            .work_orders
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or(FieldServiceError::WorkOrderNotFound { id })?;

        if wo.status != WorkOrderStatus::InProgress {
            return Err(FieldServiceError::InvalidStatusTransition {
                from: wo.status.as_str().to_string(),
                to: "completed".to_string(),
            });
        }

        wo.status = WorkOrderStatus::Completed;
        wo.actual_end = Some(Utc::now());
        wo.notes = notes;
        wo.updated_at = Utc::now();
        Ok(())
    }

    // -- Mobile Job View --

    /// Get today's jobs for a technician, ordered by scheduled start.
    pub fn today_jobs(&self, technician_id: Uuid, now: DateTime<Utc>) -> Vec<JobView> {
        let today_start = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
        let today_end = now.date_naive().and_hms_opt(23, 59, 59).unwrap();
        let today_start_utc = DateTime::<Utc>::from_naive_utc_and_offset(today_start, Utc);
        let today_end_utc = DateTime::<Utc>::from_naive_utc_and_offset(today_end, Utc);

        let mut jobs: Vec<JobView> = self
            .work_orders
            .iter()
            .filter(|wo| {
                wo.assigned_technician_id == Some(technician_id)
                    && wo.scheduled_start.is_some()
                    && wo.scheduled_start.unwrap() >= today_start_utc
                    && wo.scheduled_start.unwrap() <= today_end_utc
            })
            .map(|wo| JobView {
                work_order_id: wo.id,
                wo_number: wo.wo_number.clone(),
                title: wo.title.clone(),
                customer_name: wo.customer_name.clone(),
                customer_address: wo.customer_address.clone(),
                scheduled_start: wo.scheduled_start.unwrap(),
                scheduled_end: wo.scheduled_end.unwrap(),
                status: wo.status,
                priority: wo.priority,
            })
            .collect();

        jobs.sort_by_key(|j| j.scheduled_start);
        jobs
    }

    // -- Scheduling Optimiser --

    /// Run the greedy scheduling optimiser for unscheduled work orders.
    /// Returns proposals without persisting them.
    pub fn optimize_schedule(&self) -> Vec<ScheduleProposal> {
        let mut proposals = Vec::new();

        // Collect unscheduled work orders sorted by priority (desc), then earliest_start (asc)
        let mut unscheduled: Vec<&WorkOrder> = self
            .work_orders
            .iter()
            .filter(|wo| wo.status == WorkOrderStatus::Draft && wo.assigned_technician_id.is_none())
            .collect();
        unscheduled.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then(a.earliest_start.cmp(&b.earliest_start))
        });

        // Track each technician's occupied slots (technician_id → Vec<(start, end)>)
        let mut occupied: OccupiedSlots = std::collections::HashMap::new();

        // Seed occupied from already-scheduled work orders
        for wo in &self.work_orders {
            if let (Some(tid), Some(start), Some(end)) = (
                wo.assigned_technician_id,
                wo.scheduled_start,
                wo.scheduled_end,
            ) {
                occupied.entry(tid).or_default().push((start, end));
            }
        }

        for wo in unscheduled {
            // Find eligible technicians: active, skills match, territory match
            let eligible: Vec<&Technician> = self
                .technicians
                .iter()
                .filter(|t| {
                    t.active
                        && wo.required_skills.iter().all(|s| t.skills.contains(s))
                        && t.territories.contains(&wo.territory)
                })
                .collect();

            if eligible.is_empty() {
                continue;
            }

            // Greedy: pick the technician whose next available slot best fits
            let duration = chrono::Duration::minutes(wo.estimated_minutes as i64);
            let mut best: Option<(&Technician, DateTime<Utc>)> = None;

            for tech in &eligible {
                let slots = occupied.get(&tech.id).cloned().unwrap_or_default();

                // Calculate total scheduled hours for this tech today
                let total_scheduled: i64 = slots.iter().map(|(s, e)| (*e - *s).num_minutes()).sum();
                let max_minutes: i64 = {
                    let product = tech.max_daily_hours * Decimal::from(60);
                    let s = product.to_string();
                    s.split('.')
                        .next()
                        .unwrap_or("480")
                        .parse::<i64>()
                        .unwrap_or(480)
                };
                if total_scheduled + wo.estimated_minutes as i64 > max_minutes {
                    continue;
                }

                // Find the earliest slot that fits within the WO's window
                let candidate_start =
                    find_earliest_slot(&slots, wo.earliest_start, wo.latest_end, duration);

                if let Some(start) = candidate_start {
                    // Prefer the technician with the least idle gap (best fit)
                    let idle_gap = (start - wo.earliest_start).num_minutes().abs();
                    let current_best_gap = best
                        .map(|(_, s)| (s - wo.earliest_start).num_minutes().abs())
                        .unwrap_or(i64::MAX);

                    if idle_gap < current_best_gap {
                        best = Some((tech, start));
                    }
                }
            }

            if let Some((tech, start)) = best {
                let end = start + duration;
                proposals.push(ScheduleProposal {
                    work_order_id: wo.id,
                    technician_id: tech.id,
                    scheduled_start: start,
                    scheduled_end: end,
                });
                occupied.entry(tech.id).or_default().push((start, end));
            }
        }

        proposals
    }

    /// Apply scheduling proposals, persisting assignments into work orders.
    pub fn apply_proposals(&mut self, proposals: &[ScheduleProposal]) -> usize {
        let mut applied = 0;
        for p in proposals {
            if let Some(wo) = self
                .work_orders
                .iter_mut()
                .find(|w| w.id == p.work_order_id)
            {
                if wo.status == WorkOrderStatus::Draft && wo.assigned_technician_id.is_none() {
                    wo.assigned_technician_id = Some(p.technician_id);
                    wo.scheduled_start = Some(p.scheduled_start);
                    wo.scheduled_end = Some(p.scheduled_end);
                    wo.status = WorkOrderStatus::Scheduled;
                    wo.updated_at = Utc::now();
                    applied += 1;
                }
            }
        }
        applied
    }
}

/// Find the earliest time slot that doesn't overlap existing slots and fits
/// within [window_start, window_end].
fn find_earliest_slot(
    occupied: &[(DateTime<Utc>, DateTime<Utc>)],
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    duration: chrono::Duration,
) -> Option<DateTime<Utc>> {
    let mut candidate = window_start;

    // Sort occupied slots by start time
    let mut sorted: Vec<_> = occupied.to_vec();
    sorted.sort_by_key(|(s, _)| *s);

    loop {
        if candidate + duration > window_end {
            return None;
        }

        let proposed_end = candidate + duration;
        let overlaps = sorted
            .iter()
            .any(|(s, e)| candidate < *e && proposed_end > *s);

        if !overlaps {
            return Some(candidate);
        }

        // Advance past the overlapping slot
        if let Some((_, e)) = sorted
            .iter()
            .find(|(s, e)| candidate < *e && proposed_end > *s)
        {
            candidate = *e;
        } else {
            return None;
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4588_tests {
    use super::*;
    use chrono::TimeZone;

    fn tenant() -> Uuid {
        Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap()
    }

    fn make_tech(name: &str, skills: &[&str], territories: &[&str]) -> Technician {
        Technician {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: name.into(),
            email: None,
            phone: None,
            skills: skills.iter().map(|s| s.to_string()).collect(),
            territories: territories.iter().map(|s| s.to_string()).collect(),
            max_daily_hours: Decimal::new(80, 1), // 8.0
            active: true,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn make_wo(
        number: &str,
        priority: u8,
        skills: &[&str],
        territory: &str,
        minutes: u32,
        earliest: DateTime<Utc>,
        latest: DateTime<Utc>,
    ) -> WorkOrder {
        WorkOrder {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            wo_number: number.into(),
            title: format!("WO {}", number),
            description: None,
            status: WorkOrderStatus::Draft,
            priority,
            required_skills: skills.iter().map(|s| s.to_string()).collect(),
            territory: territory.into(),
            estimated_minutes: minutes,
            earliest_start: earliest,
            latest_end: latest,
            assigned_technician_id: None,
            scheduled_start: None,
            scheduled_end: None,
            actual_start: None,
            actual_end: None,
            customer_name: None,
            customer_address: None,
            notes: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn day_window(day: u32) -> (DateTime<Utc>, DateTime<Utc>) {
        let start = Utc.with_ymd_and_hms(2026, 12, day, 8, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, day, 18, 0, 0).unwrap();
        (start, end)
    }

    #[test]
    fn bl4588_create_work_order() {
        let mut store = FieldServiceStore::new();
        let (start, end) = day_window(10);
        let wo = make_wo("WO-001", 3, &["hvac"], "NORTH", 120, start, end);
        let result = store.create_work_order(wo);
        assert!(result.is_ok());
        let created = result.unwrap();
        assert_eq!(created.wo_number, "WO-001");
        assert_eq!(created.priority, 3);
    }

    #[test]
    fn bl4588_work_order_status_transitions() {
        let mut store = FieldServiceStore::new();
        let (start, end) = day_window(10);
        let wo = make_wo("WO-002", 3, &["hvac"], "NORTH", 60, start, end);
        let created = store.create_work_order(wo).unwrap();
        let id = created.id;

        assert!(store
            .transition_status(id, WorkOrderStatus::Scheduled)
            .is_ok());
        assert!(store
            .transition_status(id, WorkOrderStatus::InProgress)
            .is_ok());
        assert!(store
            .transition_status(id, WorkOrderStatus::Completed)
            .is_ok());
    }

    #[test]
    fn bl4588_invalid_status_transition_rejected() {
        let mut store = FieldServiceStore::new();
        let (start, end) = day_window(10);
        let wo = make_wo("WO-003", 3, &["hvac"], "NORTH", 60, start, end);
        let created = store.create_work_order(wo).unwrap();
        let id = created.id;

        store
            .transition_status(id, WorkOrderStatus::Scheduled)
            .unwrap();
        store
            .transition_status(id, WorkOrderStatus::InProgress)
            .unwrap();
        store
            .transition_status(id, WorkOrderStatus::Completed)
            .unwrap();

        // Cannot go from completed back to scheduled
        let err = store.transition_status(id, WorkOrderStatus::Scheduled);
        assert!(err.is_err());
    }

    #[test]
    fn bl4588_create_technician() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac", "electrical"], &["NORTH", "SOUTH"]);
        let id = tech.id;
        store.create_technician(tech);
        let found = store.get_technician(id);
        assert!(found.is_some());
        assert_eq!(found.unwrap().name, "Alice");
    }

    #[test]
    fn bl4588_technician_skills_filter() {
        let mut store = FieldServiceStore::new();
        store.create_technician(make_tech("Alice", &["hvac", "electrical"], &["NORTH"]));
        store.create_technician(make_tech("Bob", &["plumbing"], &["NORTH"]));
        store.create_technician(make_tech("Carol", &["hvac"], &["SOUTH"]));

        let hvac_techs = store.technicians_with_skills(&["hvac".into()]);
        assert_eq!(hvac_techs.len(), 2);

        let elec_techs = store.technicians_with_skills(&["electrical".into()]);
        assert_eq!(elec_techs.len(), 1);
        assert_eq!(elec_techs[0].name, "Alice");
    }

    #[test]
    fn bl4588_technician_territory_filter() {
        let mut store = FieldServiceStore::new();
        store.create_technician(make_tech("Alice", &["hvac"], &["NORTH"]));
        store.create_technician(make_tech("Bob", &["hvac"], &["SOUTH"]));
        store.create_technician(make_tech("Carol", &["hvac"], &["NORTH", "SOUTH"]));

        let north = store.technicians_in_territory("NORTH");
        assert_eq!(north.len(), 2);

        let south = store.technicians_in_territory("SOUTH");
        assert_eq!(south.len(), 2);
    }

    #[test]
    fn bl4588_schedule_single_wo() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        let tech_id = tech.id;
        store.create_technician(tech);

        let (start, end) = day_window(10);
        let wo = make_wo("WO-S1", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].technician_id, tech_id);
        assert_eq!(proposals[0].scheduled_start, start);
    }

    #[test]
    fn bl4588_schedule_respects_skills() {
        let mut store = FieldServiceStore::new();
        store.create_technician(make_tech("Alice", &["plumbing"], &["NORTH"]));

        let (start, end) = day_window(10);
        let wo = make_wo("WO-SK", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert!(proposals.is_empty(), "No tech has HVAC skill");
    }

    #[test]
    fn bl4588_schedule_respects_territory() {
        let mut store = FieldServiceStore::new();
        store.create_technician(make_tech("Alice", &["hvac"], &["SOUTH"]));

        let (start, end) = day_window(10);
        let wo = make_wo("WO-TT", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert!(proposals.is_empty(), "No tech in NORTH territory");
    }

    #[test]
    fn bl4588_schedule_respects_time_window() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        store.create_technician(tech);

        let start = Utc.with_ymd_and_hms(2026, 12, 10, 14, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 12, 10, 16, 0, 0).unwrap();
        let wo = make_wo("WO-TW", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert_eq!(proposals.len(), 1);
        assert!(proposals[0].scheduled_start >= start);
        assert!(proposals[0].scheduled_end <= end);
    }

    #[test]
    fn bl4588_schedule_no_overlap() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        store.create_technician(tech);

        let (start, end) = day_window(10);
        // Two 4-hour WOs in the same window — only one should fit if they overlap
        let wo1 = make_wo("WO-OV1", 3, &["hvac"], "NORTH", 240, start, end);
        let wo2 = make_wo("WO-OV2", 3, &["hvac"], "NORTH", 240, start, end);
        store.create_work_order(wo1).unwrap();
        store.create_work_order(wo2).unwrap();

        let proposals = store.optimize_schedule();
        // Both should be scheduled sequentially (4h + 4h = 8h, fits in 10h window)
        assert_eq!(proposals.len(), 2);
        // Verify no overlap
        let (s1, e1) = (proposals[0].scheduled_start, proposals[0].scheduled_end);
        let (s2, e2) = (proposals[1].scheduled_start, proposals[1].scheduled_end);
        assert!(e1 <= s2 || e2 <= s1, "Proposals must not overlap");
    }

    #[test]
    fn bl4588_schedule_priority_ordering() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        store.create_technician(tech);

        let (start, end) = day_window(10);
        // Low priority first in creation order, high priority second
        let wo_low = make_wo("WO-LOW", 1, &["hvac"], "NORTH", 60, start, end);
        let wo_high = make_wo("WO-HIGH", 5, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo_low).unwrap();
        store.create_work_order(wo_high).unwrap();

        let proposals = store.optimize_schedule();
        assert_eq!(proposals.len(), 2);
        // High priority should be scheduled first (earlier start)
        assert!(
            proposals[0].scheduled_start <= proposals[1].scheduled_start,
            "Higher priority WO should be scheduled first"
        );
    }

    #[test]
    fn bl4588_schedule_daily_hours_cap() {
        let mut store = FieldServiceStore::new();
        let mut tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        tech.max_daily_hours = Decimal::new(40, 1); // 4.0 hours
        store.create_technician(tech);

        let (start, end) = day_window(10);
        // Three 2-hour WOs = 6 hours, but cap is 4 hours → only 2 should fit
        for i in 0..3 {
            let wo = make_wo(
                &format!("WO-CAP{}", i),
                3,
                &["hvac"],
                "NORTH",
                120,
                start,
                end,
            );
            store.create_work_order(wo).unwrap();
        }

        let proposals = store.optimize_schedule();
        assert_eq!(proposals.len(), 2, "Only 2 of 3 WOs should fit in 4h cap");
    }

    #[test]
    fn bl4588_mobile_job_view_today() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        let tech_id = tech.id;
        store.create_technician(tech);

        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let morning = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let afternoon = Utc.with_ymd_and_hms(2026, 12, 10, 14, 0, 0).unwrap();
        let end_m = Utc.with_ymd_and_hms(2026, 12, 10, 10, 0, 0).unwrap();
        let end_a = Utc.with_ymd_and_hms(2026, 12, 10, 16, 0, 0).unwrap();

        let mut wo1 = make_wo("WO-JV1", 3, &["hvac"], "NORTH", 120, morning, end_m);
        wo1.assigned_technician_id = Some(tech_id);
        wo1.scheduled_start = Some(morning);
        wo1.scheduled_end = Some(end_m);
        wo1.status = WorkOrderStatus::Scheduled;
        store.work_orders.push(wo1);

        let mut wo2 = make_wo("WO-JV2", 3, &["hvac"], "NORTH", 120, afternoon, end_a);
        wo2.assigned_technician_id = Some(tech_id);
        wo2.scheduled_start = Some(afternoon);
        wo2.scheduled_end = Some(end_a);
        wo2.status = WorkOrderStatus::Scheduled;
        store.work_orders.push(wo2);

        let jobs = store.today_jobs(tech_id, now);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].wo_number, "WO-JV1"); // morning first
        assert_eq!(jobs[1].wo_number, "WO-JV2"); // afternoon second
    }

    #[test]
    fn bl4588_job_start_complete_lifecycle() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        let tech_id = tech.id;
        store.create_technician(tech);

        let (start, end) = day_window(10);
        let mut wo = make_wo("WO-LC", 3, &["hvac"], "NORTH", 60, start, end);
        wo.assigned_technician_id = Some(tech_id);
        wo.scheduled_start = Some(start);
        wo.scheduled_end = Some(end);
        wo.status = WorkOrderStatus::Scheduled;
        store.work_orders.push(wo);

        let id = store.work_orders.last().unwrap().id;

        assert!(store.start_job(id).is_ok());
        assert_eq!(
            store.get_work_order(id).unwrap().status,
            WorkOrderStatus::InProgress
        );
        assert!(store.get_work_order(id).unwrap().actual_start.is_some());

        assert!(store.complete_job(id, Some("Done!".into())).is_ok());
        assert_eq!(
            store.get_work_order(id).unwrap().status,
            WorkOrderStatus::Completed
        );
        assert!(store.get_work_order(id).unwrap().actual_end.is_some());
        assert_eq!(
            store.get_work_order(id).unwrap().notes.as_deref(),
            Some("Done!")
        );
    }

    #[test]
    fn bl4588_cancel_work_order() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        let tech_id = tech.id;
        store.create_technician(tech);

        let (start, end) = day_window(10);
        let mut wo = make_wo("WO-CAN", 3, &["hvac"], "NORTH", 60, start, end);
        wo.assigned_technician_id = Some(tech_id);
        wo.scheduled_start = Some(start);
        wo.scheduled_end = Some(end);
        wo.status = WorkOrderStatus::Scheduled;
        store.work_orders.push(wo);

        let id = store.work_orders.last().unwrap().id;
        assert!(store
            .transition_status(id, WorkOrderStatus::Cancelled)
            .is_ok());

        let cancelled = store.get_work_order(id).unwrap();
        assert_eq!(cancelled.status, WorkOrderStatus::Cancelled);
        assert!(cancelled.assigned_technician_id.is_none());
        assert!(cancelled.scheduled_start.is_none());
    }

    #[test]
    fn bl4588_optimize_returns_proposals() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        store.create_technician(tech);

        let (start, end) = day_window(10);
        let wo = make_wo("WO-OPT", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert_eq!(proposals.len(), 1);

        // Verify the WO is still unscheduled (optimize doesn't persist)
        let wo_ref = store.work_orders.first().unwrap();
        assert!(wo_ref.assigned_technician_id.is_none());
        assert_eq!(wo_ref.status, WorkOrderStatus::Draft);
    }

    #[test]
    fn bl4588_apply_proposals_persists() {
        let mut store = FieldServiceStore::new();
        let tech = make_tech("Alice", &["hvac"], &["NORTH"]);
        store.create_technician(tech);

        let (start, end) = day_window(10);
        let wo = make_wo("WO-APP", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        let applied = store.apply_proposals(&proposals);
        assert_eq!(applied, 1);

        let wo_ref = store.work_orders.first().unwrap();
        assert!(wo_ref.assigned_technician_id.is_some());
        assert_eq!(wo_ref.status, WorkOrderStatus::Scheduled);
    }

    #[test]
    fn bl4588_multiple_technicians_greedy() {
        let mut store = FieldServiceStore::new();
        // Alice has more skills (better fit for multi-skill WO)
        store.create_technician(make_tech("Alice", &["hvac", "electrical"], &["NORTH"]));
        store.create_technician(make_tech("Bob", &["hvac"], &["NORTH"]));

        let (start, end) = day_window(10);
        let wo = make_wo("WO-MT", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert_eq!(proposals.len(), 1);
        // Both are eligible; greedy picks best fit (both have same idle gap = 0)
        // Either Alice or Bob is acceptable
        assert!(
            proposals[0].technician_id == store.technicians[0].id
                || proposals[0].technician_id == store.technicians[1].id
        );
    }

    #[test]
    fn bl4588_no_eligible_technician() {
        let mut store = FieldServiceStore::new();
        store.create_technician(make_tech("Alice", &["plumbing"], &["SOUTH"]));

        let (start, end) = day_window(10);
        let wo = make_wo("WO-NE", 3, &["hvac"], "NORTH", 60, start, end);
        store.create_work_order(wo).unwrap();

        let proposals = store.optimize_schedule();
        assert!(
            proposals.is_empty(),
            "No eligible tech should produce no proposals"
        );
    }
}

// ---------------------------------------------------------------------------
// BL4645 — Row #89: Service territory management
// ---------------------------------------------------------------------------

/// A service territory with geographic coverage and assigned technicians.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceTerritory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub zone_code: String,
    pub parent_territory_id: Option<Uuid>,
    pub coverage_postcodes: Vec<String>,
    pub primary_owner_id: Option<Uuid>,
    pub active: bool,
}

/// Territory assignment result for a work order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerritoryAssignment {
    pub work_order_id: Uuid,
    pub territory_id: Uuid,
    pub zone_code: String,
}

impl FieldServiceStore {
    /// Create a service territory.
    pub fn create_territory(&mut self, territory: ServiceTerritory) {
        self.territories.push(territory);
    }

    /// Find the best matching territory for a postcode.
    /// Returns the most specific (deepest in hierarchy) active territory whose
    /// coverage_postcodes contains the given postcode.
    pub fn resolve_territory_for_postcode(&self, postcode: &str) -> Option<&ServiceTerritory> {
        self.territories
            .iter()
            .filter(|t| t.active && t.coverage_postcodes.contains(&postcode.to_string()))
            .max_by_key(|t| {
                // Prefer territories with parent (more specific) over root territories
                if t.parent_territory_id.is_some() {
                    1
                } else {
                    0
                }
            })
    }

    /// Assign a work order to a territory based on customer address postcode.
    /// Returns None if no matching territory is found.
    pub fn assign_work_order_to_territory(
        &mut self,
        work_order_id: Uuid,
        customer_postcode: &str,
    ) -> Option<TerritoryAssignment> {
        let territory = self.resolve_territory_for_postcode(customer_postcode)?;
        let zone_code = territory.zone_code.clone();
        let territory_id = territory.id;
        let assignment = TerritoryAssignment {
            work_order_id,
            territory_id,
            zone_code: zone_code.clone(),
        };
        // Update the work order's territory field
        if let Some(wo) = self.work_orders.iter_mut().find(|w| w.id == work_order_id) {
            wo.territory = zone_code;
        }
        Some(assignment)
    }

    /// List all active territories, optionally filtered by parent.
    pub fn list_territories(&self, parent_id: Option<Uuid>) -> Vec<&ServiceTerritory> {
        self.territories
            .iter()
            .filter(|t| t.active && t.parent_territory_id == parent_id)
            .collect()
    }
}

#[cfg(test)]
mod bl4645_territory_tests {
    use super::*;
    use chrono::TimeZone;

    fn day_window(day: u32) -> (DateTime<Utc>, DateTime<Utc>) {
        let start = Utc.with_ymd_and_hms(2026, 1, day, 8, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 1, day, 18, 0, 0).unwrap();
        (start, end)
    }

    fn make_wo(
        number: &str,
        priority: u8,
        skills: &[&str],
        territory: &str,
        estimated_minutes: u32,
        earliest_start: DateTime<Utc>,
        latest_end: DateTime<Utc>,
    ) -> WorkOrder {
        WorkOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            wo_number: number.into(),
            title: number.into(),
            description: None,
            status: WorkOrderStatus::Draft,
            priority,
            required_skills: skills.iter().map(|s| s.to_string()).collect(),
            territory: territory.into(),
            estimated_minutes,
            earliest_start,
            latest_end,
            assigned_technician_id: None,
            scheduled_start: None,
            scheduled_end: None,
            actual_start: None,
            actual_end: None,
            customer_name: None,
            customer_address: None,
            notes: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn make_territory(
        name: &str,
        zone: &str,
        postcodes: &[&str],
        parent: Option<Uuid>,
    ) -> ServiceTerritory {
        ServiceTerritory {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: name.into(),
            zone_code: zone.into(),
            parent_territory_id: parent,
            coverage_postcodes: postcodes.iter().map(|s| s.to_string()).collect(),
            primary_owner_id: None,
            active: true,
        }
    }

    #[test]
    fn bl4645_resolve_territory_by_postcode() {
        let mut store = FieldServiceStore::new();
        let north = make_territory("North", "NORTH", &["10001", "10002"], None);
        let south = make_territory("South", "SOUTH", &["20001", "20002"], None);
        store.create_territory(north);
        store.create_territory(south);

        let result = store.resolve_territory_for_postcode("10001");
        assert!(result.is_some());
        assert_eq!(result.unwrap().zone_code, "NORTH");

        let result = store.resolve_territory_for_postcode("20002");
        assert!(result.is_some());
        assert_eq!(result.unwrap().zone_code, "SOUTH");

        assert!(store.resolve_territory_for_postcode("99999").is_none());
    }

    #[test]
    fn bl4645_hierarchical_territory_prefers_child() {
        let mut store = FieldServiceStore::new();
        let parent = make_territory("Metro", "METRO", &["10001", "10002"], None);
        let parent_id = parent.id;
        store.create_territory(parent);
        let child = make_territory("Downtown", "DT", &["10001"], Some(parent_id));
        store.create_territory(child);

        // Postcode 10001 matches both; child (with parent) should win
        let result = store.resolve_territory_for_postcode("10001");
        assert!(result.is_some());
        assert_eq!(result.unwrap().zone_code, "DT");

        // Postcode 10002 only matches parent
        let result = store.resolve_territory_for_postcode("10002");
        assert!(result.is_some());
        assert_eq!(result.unwrap().zone_code, "METRO");
    }

    #[test]
    fn bl4645_assign_wo_updates_territory_field() {
        let mut store = FieldServiceStore::new();
        let terr = make_territory("East", "EAST", &["30001"], None);
        store.create_territory(terr);

        let (start, end) = day_window(10);
        let wo = make_wo("WO-TERR", 3, &["hvac"], "UNASSIGNED", 60, start, end);
        let wo_id = wo.id;
        store.create_work_order(wo).unwrap();

        let assignment = store.assign_work_order_to_territory(wo_id, "30001");
        assert!(assignment.is_some());
        assert_eq!(assignment.unwrap().zone_code, "EAST");

        let wo_ref = store.work_orders.iter().find(|w| w.id == wo_id).unwrap();
        assert_eq!(wo_ref.territory, "EAST");
    }

    #[test]
    fn bl4645_inactive_territory_excluded() {
        let mut store = FieldServiceStore::new();
        let mut terr = make_territory("Closed", "CLOSED", &["40001"], None);
        terr.active = false;
        store.create_territory(terr);

        assert!(store.resolve_territory_for_postcode("40001").is_none());
    }

    #[test]
    fn bl4645_list_territories_filters_by_parent() {
        let mut store = FieldServiceStore::new();
        let parent = make_territory("Region", "R1", &["10001"], None);
        let parent_id = parent.id;
        store.create_territory(parent);
        store.create_territory(make_territory("Sub1", "S1", &["10001"], Some(parent_id)));
        store.create_territory(make_territory("Sub2", "S2", &["10002"], Some(parent_id)));
        store.create_territory(make_territory("Other", "O1", &["20001"], None));

        let roots = store.list_territories(None);
        assert_eq!(roots.len(), 2); // Region + Other

        let children = store.list_territories(Some(parent_id));
        assert_eq!(children.len(), 2); // Sub1 + Sub2
    }
}

// ---------------------------------------------------------------------------
// BL4670 — Row #83: Dispatch console (Gantt data)
// Row #84: Mobile workforce app (offline sync bundle)
// Row #90: Appointment booking (customer self-schedule)
// ---------------------------------------------------------------------------

/// One bar of the dispatch-console Gantt timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GanttBar {
    pub technician_id: Uuid,
    pub work_order_id: Uuid,
    pub wo_number: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub status: WorkOrderStatus,
}

/// Build the Gantt bars for a dispatch console day view: one bar per work
/// order with a scheduled slot, ordered by technician then start time.
pub fn gantt_bars(store: &FieldServiceStore) -> Vec<GanttBar> {
    let mut bars: Vec<GanttBar> = store
        .work_orders
        .iter()
        .filter_map(|wo| {
            let (start, end) = match (wo.scheduled_start, wo.scheduled_end) {
                (Some(s), Some(e)) => (s, e),
                _ => return None,
            };
            let technician_id = wo.assigned_technician_id?;
            Some(GanttBar {
                technician_id,
                work_order_id: wo.id,
                wo_number: wo.wo_number.clone(),
                start,
                end,
                status: wo.status,
            })
        })
        .collect();
    bars.sort_by(|a, b| {
        a.technician_id
            .cmp(&b.technician_id)
            .then(a.start.cmp(&b.start))
    });
    bars
}

/// Detect overlapping bars on one technician's timeline (dispatch conflicts).
pub fn gantt_conflicts(bars: &[GanttBar]) -> Vec<(Uuid, Uuid)> {
    let mut conflicts = Vec::new();
    let mut by_tech: std::collections::HashMap<Uuid, Vec<&GanttBar>> =
        std::collections::HashMap::new();
    for b in bars {
        by_tech.entry(b.technician_id).or_default().push(b);
    }
    for (_, list) in by_tech {
        let mut sorted: Vec<&&GanttBar> = list.iter().collect();
        sorted.sort_by_key(|b| b.start);
        for pair in sorted.windows(2) {
            if pair[1].start < pair[0].end {
                conflicts.push((pair[0].work_order_id, pair[1].work_order_id));
            }
        }
    }
    conflicts
}

/// Offline bundle for one technician: today's job views plus the work-order
/// versions they were read at, to detect conflicts on re-sync.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineJobBundle {
    pub technician_id: Uuid,
    pub generated_at: DateTime<Utc>,
    pub jobs: Vec<JobView>,
    pub wo_versions: std::collections::HashMap<Uuid, DateTime<Utc>>,
}

/// Snapshot a technician's assigned, unfinished work for offline use.
pub fn offline_job_bundle(
    store: &FieldServiceStore,
    technician_id: Uuid,
    now: DateTime<Utc>,
) -> OfflineJobBundle {
    let mut jobs = Vec::new();
    let mut versions = std::collections::HashMap::new();
    for wo in &store.work_orders {
        if wo.assigned_technician_id == Some(technician_id)
            && !matches!(
                wo.status,
                WorkOrderStatus::Completed | WorkOrderStatus::Cancelled
            )
        {
            jobs.push(JobView {
                work_order_id: wo.id,
                wo_number: wo.wo_number.clone(),
                title: wo.title.clone(),
                customer_name: wo.customer_name.clone(),
                customer_address: wo.customer_address.clone(),
                scheduled_start: wo.scheduled_start.unwrap_or(now),
                scheduled_end: wo.scheduled_end.unwrap_or(now),
                status: wo.status,
                priority: wo.priority,
            });
            versions.insert(wo.id, wo.updated_at);
        }
    }
    jobs.sort_by_key(|j| j.scheduled_start);
    OfflineJobBundle {
        technician_id,
        generated_at: now,
        jobs,
        wo_versions: versions,
    }
}

/// Result of merging an offline status update back in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfflineMergeResult {
    Applied,
    Conflict,
}

/// Merge an offline status change: apply it only when the server copy has not
/// moved since the bundle was generated; a newer server copy is a conflict.
pub fn merge_offline_status_update(
    store: &mut FieldServiceStore,
    bundle: &OfflineJobBundle,
    work_order_id: Uuid,
    new_status: WorkOrderStatus,
    now: DateTime<Utc>,
) -> OfflineMergeResult {
    let Some(read_at) = bundle.wo_versions.get(&work_order_id) else {
        return OfflineMergeResult::Conflict;
    };
    let Some(wo) = store.work_orders.iter().find(|w| w.id == work_order_id) else {
        return OfflineMergeResult::Conflict;
    };
    if wo.updated_at > *read_at {
        return OfflineMergeResult::Conflict;
    }
    if !wo.status.can_transition_to(new_status) {
        return OfflineMergeResult::Conflict;
    }
    let wo = store
        .work_orders
        .iter_mut()
        .find(|w| w.id == work_order_id)
        .unwrap();
    wo.status = new_status;
    wo.updated_at = now;
    OfflineMergeResult::Applied
}

/// Customer self-schedule booking: the earliest free slot for a technician of
/// at least `duration` at or after `earliest`, honouring their existing
/// scheduled jobs. Returns None when the technician does not exist.
pub fn book_appointment_slot(
    store: &FieldServiceStore,
    technician_id: Uuid,
    duration: chrono::Duration,
    earliest: DateTime<Utc>,
) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    store.get_technician(technician_id)?;
    let mut busy: Vec<(DateTime<Utc>, DateTime<Utc>)> = store
        .work_orders
        .iter()
        .filter(|wo| wo.assigned_technician_id == Some(technician_id))
        .filter_map(|wo| wo.scheduled_start.zip(wo.scheduled_end))
        .collect();
    busy.sort_by_key(|(s, _)| *s);
    let mut cursor = earliest;
    for (bs, be) in busy {
        if be <= cursor {
            continue;
        }
        if bs - cursor >= duration {
            return Some((cursor, cursor + duration));
        }
        if be > cursor {
            cursor = be;
        }
    }
    Some((cursor, cursor + duration))
}

#[cfg(test)]
mod bl4670_dispatch_offline_tests {
    use super::*;
    use chrono::TimeZone;

    fn store_with_scheduled(tech: Uuid, slots: &[(i64, i64)]) -> FieldServiceStore {
        let mut store = FieldServiceStore::new();
        store.create_technician(Technician {
            id: tech,
            tenant_id: Uuid::new_v4(),
            name: "Tech".into(),
            email: None,
            phone: None,
            skills: vec![],
            territories: vec!["NORTH".into()],
            max_daily_hours: Decimal::new(8, 0),
            active: true,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        });
        let base = Utc.with_ymd_and_hms(2026, 6, 15, 8, 0, 0).unwrap();
        for (i, (from_min, to_min)) in slots.iter().enumerate() {
            store
                .create_work_order(WorkOrder {
                    id: Uuid::new_v4(),
                    tenant_id: Uuid::new_v4(),
                    wo_number: format!("WO-{i}"),
                    title: "job".into(),
                    description: None,
                    status: WorkOrderStatus::Scheduled,
                    priority: 3,
                    required_skills: vec![],
                    territory: "NORTH".into(),
                    estimated_minutes: 60,
                    earliest_start: base,
                    latest_end: base + chrono::Duration::hours(8),
                    assigned_technician_id: Some(tech),
                    scheduled_start: Some(base + chrono::Duration::minutes(*from_min)),
                    scheduled_end: Some(base + chrono::Duration::minutes(*to_min)),
                    actual_start: None,
                    actual_end: None,
                    customer_name: None,
                    customer_address: None,
                    notes: None,
                    created_at: base,
                    updated_at: base,
                })
                .unwrap();
        }
        store
    }

    #[test]
    fn bl4670_gantt_bars_sorted_and_conflicts_detected() {
        let tech = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut store = store_with_scheduled(tech, &[(0, 60), (120, 180), (50, 90)]);
        store.create_technician(Technician {
            id: other,
            tenant_id: Uuid::new_v4(),
            name: "Other".into(),
            email: None,
            phone: None,
            skills: vec![],
            territories: vec![],
            max_daily_hours: Decimal::new(8, 0),
            active: true,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        });
        let bars = gantt_bars(&store);
        assert_eq!(bars.len(), 3);
        let conflicts = gantt_conflicts(&bars);
        assert_eq!(conflicts.len(), 1, "the overlapping pair is flagged");
    }

    #[test]
    fn bl4670_offline_bundle_and_clean_merge() {
        let tech = Uuid::new_v4();
        let store = store_with_scheduled(tech, &[(0, 60)]);
        let bundle = offline_job_bundle(&store, tech, Utc::now());
        assert_eq!(bundle.jobs.len(), 1);
        let wo_id = bundle.jobs[0].work_order_id;
        let mut store = store;
        assert_eq!(
            merge_offline_status_update(
                &mut store,
                &bundle,
                wo_id,
                WorkOrderStatus::InProgress,
                Utc::now()
            ),
            OfflineMergeResult::Applied
        );
        assert_eq!(
            store.get_work_order(wo_id).unwrap().status,
            WorkOrderStatus::InProgress
        );
    }

    #[test]
    fn bl4670_offline_merge_conflicts_on_newer_server_copy() {
        let tech = Uuid::new_v4();
        let store = store_with_scheduled(tech, &[(0, 60)]);
        let bundle = offline_job_bundle(&store, tech, Utc::now());
        let wo_id = bundle.jobs[0].work_order_id;
        let mut store = store;
        // server moved on while the app was offline
        let wo = store.get_work_order_mut(wo_id).unwrap();
        wo.notes = Some("customer called".into());
        wo.updated_at = Utc::now();
        assert_eq!(
            merge_offline_status_update(
                &mut store,
                &bundle,
                wo_id,
                WorkOrderStatus::InProgress,
                Utc::now()
            ),
            OfflineMergeResult::Conflict
        );
    }

    #[test]
    fn bl4670_appointment_booking_finds_first_free_slot() {
        let tech = Uuid::new_v4();
        let store = store_with_scheduled(tech, &[(0, 60), (150, 210)]);
        let base = Utc.with_ymd_and_hms(2026, 6, 15, 8, 0, 0).unwrap();
        let (s, e) =
            book_appointment_slot(&store, tech, chrono::Duration::minutes(60), base).unwrap();
        assert_eq!(
            s,
            base + chrono::Duration::minutes(60),
            "first gap between the jobs"
        );
        assert_eq!(e, base + chrono::Duration::minutes(120));
        let (s2, _) =
            book_appointment_slot(&store, tech, chrono::Duration::minutes(120), base).unwrap();
        assert_eq!(
            s2,
            base + chrono::Duration::minutes(210),
            "no 2h gap before the second job"
        );
        assert!(
            book_appointment_slot(&store, Uuid::new_v4(), chrono::Duration::minutes(60), base)
                .is_none()
        );
    }
}
