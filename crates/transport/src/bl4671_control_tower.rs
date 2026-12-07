// ---------------------------------------------------------------------------
// BL4671: Row #318 — Control tower (visibility, alerting)
// SAP IBP control tower equivalent: shipment/stock milestones feed a supply
// chain visibility board; alert rules fire when a milestone is late, stock
// falls below its threshold or a lead-time variance exceeds tolerance.
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors from control-tower operations.
#[derive(Debug, thiserror::Error)]
pub enum CtError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A tracked milestone in the supply chain (shipment leg, customs, receipt).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Milestone {
    pub id: Uuid,
    pub shipment_id: Uuid,
    pub stage: String,
    /// Planned completion time.
    pub planned_at: DateTime<Utc>,
    /// Actual completion; None while pending.
    pub completed_at: Option<DateTime<Utc>>,
}

/// A stock position monitored by the tower.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StockPosition {
    pub sku: String,
    pub on_hand: Decimal,
    pub safety_stock: Decimal,
}

/// An alert raised by the control tower.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TowerAlert {
    pub kind: AlertKind,
    pub subject: String,
    pub detail: String,
    pub severity: Severity,
    pub raised_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    MilestoneLate,
    StockBelowSafety,
    LeadTimeVariance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

/// BL4671 row 318: scan milestones at `now` — pending milestones past their
/// planned time raise alerts; completed-early ones raise lead-time variance.
pub fn scan_milestones(
    milestones: &[Milestone],
    now: DateTime<Utc>,
) -> Result<Vec<TowerAlert>, CtError> {
    let mut alerts = Vec::new();
    for m in milestones {
        if m.stage.trim().is_empty() {
            return Err(CtError::Validation("milestones need a stage".into()));
        }
        if let Some(done) = m.completed_at {
            if done < m.planned_at {
                alerts.push(TowerAlert {
                    kind: AlertKind::LeadTimeVariance,
                    subject: format!("{} / {}", m.shipment_id, m.stage),
                    detail: format!(
                        "completed early by {} seconds",
                        (m.planned_at - done).num_seconds()
                    ),
                    severity: Severity::Info,
                    raised_at: now,
                });
            }
            continue;
        }
        if now > m.planned_at {
            let late_secs = (now - m.planned_at).num_seconds();
            let severity = if late_secs > 86_400 {
                Severity::Critical
            } else {
                Severity::Warning
            };
            alerts.push(TowerAlert {
                kind: AlertKind::MilestoneLate,
                subject: format!("{} / {}", m.shipment_id, m.stage),
                detail: format!("late by {late_secs} seconds"),
                severity,
                raised_at: now,
            });
        }
    }
    Ok(alerts)
}

/// BL4671 row 318: scan stock positions — on-hand below safety stock raises a critical alert.
pub fn scan_stock(
    positions: &[StockPosition],
    now: DateTime<Utc>,
) -> Result<Vec<TowerAlert>, CtError> {
    let mut alerts = Vec::new();
    for p in positions {
        if p.sku.trim().is_empty() {
            return Err(CtError::Validation("stock positions need a sku".into()));
        }
        if p.safety_stock < Decimal::ZERO {
            return Err(CtError::Validation(
                "safety stock must not be negative".into(),
            ));
        }
        if p.on_hand < p.safety_stock {
            alerts.push(TowerAlert {
                kind: AlertKind::StockBelowSafety,
                subject: p.sku.clone(),
                detail: format!("on hand {} below safety {}", p.on_hand, p.safety_stock),
                severity: Severity::Critical,
                raised_at: now,
            });
        }
    }
    Ok(alerts)
}

/// The visibility board: counts of milestones by state plus all open alerts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VisibilityBoard {
    pub milestones_total: usize,
    pub milestones_completed: usize,
    pub milestones_late: usize,
    pub alerts: Vec<TowerAlert>,
}

/// BL4671 row 318: build the control-tower board over milestones and stock.
pub fn board(
    milestones: &[Milestone],
    stock: &[StockPosition],
    now: DateTime<Utc>,
) -> Result<VisibilityBoard, CtError> {
    let mut alerts = scan_milestones(milestones, now)?;
    alerts.extend(scan_stock(stock, now)?);
    let completed = milestones
        .iter()
        .filter(|m| m.completed_at.is_some())
        .count();
    let late = milestones
        .iter()
        .filter(|m| m.completed_at.is_none() && now > m.planned_at)
        .count();
    Ok(VisibilityBoard {
        milestones_total: milestones.len(),
        milestones_completed: completed,
        milestones_late: late,
        alerts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        chrono::TimeZone::with_ymd_and_hms(&Utc, y, m, d, 12, 0, 0).unwrap()
    }

    /// BL4671 row 318: late milestones fire alerts with growing severity.
    #[test]
    fn bl4671_control_tower_milestone_alerts() {
        let ship = Uuid::new_v4();
        let ms = vec![
            Milestone {
                id: Uuid::new_v4(),
                shipment_id: ship,
                stage: "port departure".into(),
                planned_at: at(2026, 3, 1),
                completed_at: Some(at(2026, 2, 28)),
            },
            Milestone {
                id: Uuid::new_v4(),
                shipment_id: ship,
                stage: "customs".into(),
                planned_at: at(2026, 3, 9),
                completed_at: None,
            },
            Milestone {
                id: Uuid::new_v4(),
                shipment_id: ship,
                stage: "delivery".into(),
                planned_at: at(2026, 2, 1),
                completed_at: None,
            },
        ];
        let now = at(2026, 3, 10);
        let alerts = scan_milestones(&ms, now).unwrap();
        // early completion -> info lead-time variance; customs 5 days late -> warning; delivery 37 days late -> critical
        assert_eq!(alerts.len(), 3);
        assert_eq!(alerts[0].kind, AlertKind::LeadTimeVariance);
        assert_eq!(alerts[0].severity, Severity::Info);
        assert_eq!(alerts[1].kind, AlertKind::MilestoneLate);
        assert_eq!(alerts[1].severity, Severity::Warning);
        assert_eq!(alerts[2].severity, Severity::Critical);
        assert!(scan_milestones(
            &[Milestone {
                id: Uuid::new_v4(),
                shipment_id: ship,
                stage: "  ".into(),
                planned_at: now,
                completed_at: None
            }],
            now
        )
        .is_err());
    }

    /// BL4671 row 318: the board aggregates milestones, stock alerts and validation.
    #[test]
    fn bl4671_control_tower_board_aggregates() {
        let ship = Uuid::new_v4();
        let now = at(2026, 3, 10);
        let ms = vec![
            Milestone {
                id: Uuid::new_v4(),
                shipment_id: ship,
                stage: "customs".into(),
                planned_at: at(2026, 3, 9),
                completed_at: None,
            },
            Milestone {
                id: Uuid::new_v4(),
                shipment_id: ship,
                stage: "delivery".into(),
                planned_at: at(2026, 3, 20),
                completed_at: None,
            },
        ];
        let stock = vec![
            StockPosition {
                sku: "SKU-1".into(),
                on_hand: Decimal::from(5),
                safety_stock: Decimal::from(10),
            },
            StockPosition {
                sku: "SKU-2".into(),
                on_hand: Decimal::from(50),
                safety_stock: Decimal::from(10),
            },
        ];
        let b = board(&ms, &stock, now).unwrap();
        assert_eq!(b.milestones_total, 2);
        assert_eq!(b.milestones_completed, 0);
        assert_eq!(b.milestones_late, 1);
        assert_eq!(b.alerts.len(), 2);
        assert!(b
            .alerts
            .iter()
            .any(|a| a.kind == AlertKind::StockBelowSafety && a.subject == "SKU-1"));
        assert!(b.alerts.iter().all(|a| a.subject != "SKU-2"));
        // validation surfaces from both scanners
        let bad_stock = vec![StockPosition {
            sku: "".into(),
            on_hand: Decimal::ONE,
            safety_stock: Decimal::ZERO,
        }];
        assert!(board(&ms, &bad_stock, now).is_err());
        let neg = vec![StockPosition {
            sku: "S".into(),
            on_hand: Decimal::ONE,
            safety_stock: Decimal::from(-1),
        }];
        assert!(scan_stock(&neg, now).is_err());
    }
}
