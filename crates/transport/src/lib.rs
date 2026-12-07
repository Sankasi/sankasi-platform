//! BL4609: Transport crate — SAP TM equivalent.
//! Shipments from sales orders and deliveries, carriers and rates, load planning
//! (weight and volume), freight cost posting to the ledger, and tracking events.
//!
//! BL4652 M7 coverage extensions:
//! - Row 268: Yard management (zones, dock doors, occupancy)
//! - Row 275: Route planning and optimisation
//! - Row 277: Track and trace (enhanced event model)

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Schema — idempotent DDL embedded for migration tooling
// ---------------------------------------------------------------------------

pub const TRANSPORT_SCHEMA_SQL: &str = include_str!("transport_schema.sql");

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarrierType {
    Road,
    Air,
    Sea,
    Rail,
    Courier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShipmentStatus {
    Planned,
    CarrierAssigned,
    PickedUp,
    InTransit,
    OutForDelivery,
    Delivered,
    Exception,
    Cancelled,
}

impl ShipmentStatus {
    /// Returns true if `to` is a valid transition from `self`.
    pub fn can_transition_to(self, to: ShipmentStatus) -> bool {
        matches!(
            (self, to),
            (ShipmentStatus::Planned, ShipmentStatus::CarrierAssigned)
                | (ShipmentStatus::Planned, ShipmentStatus::Cancelled)
                | (ShipmentStatus::CarrierAssigned, ShipmentStatus::PickedUp)
                | (ShipmentStatus::CarrierAssigned, ShipmentStatus::Cancelled)
                | (ShipmentStatus::PickedUp, ShipmentStatus::InTransit)
                | (ShipmentStatus::PickedUp, ShipmentStatus::Exception)
                | (ShipmentStatus::InTransit, ShipmentStatus::OutForDelivery)
                | (ShipmentStatus::InTransit, ShipmentStatus::Exception)
                | (ShipmentStatus::OutForDelivery, ShipmentStatus::Delivered)
                | (ShipmentStatus::OutForDelivery, ShipmentStatus::Exception)
                | (ShipmentStatus::Exception, ShipmentStatus::InTransit)
                | (ShipmentStatus::Exception, ShipmentStatus::Cancelled)
        )
    }

    /// Terminal states: no further transitions allowed.
    pub fn is_terminal(self) -> bool {
        matches!(self, ShipmentStatus::Delivered | ShipmentStatus::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackingEventType {
    Created,
    CarrierAssigned,
    PickedUp,
    InTransit,
    OutForDelivery,
    Delivered,
    Exception,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceType {
    SalesOrder,
    Delivery,
    Manual,
}

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CarrierRate {
    pub origin_zone: String,
    pub destination_zone: String,
    pub min_weight_kg: Decimal,
    pub max_weight_kg: Option<Decimal>,
    pub rate_per_kg: Decimal,
    pub flat_rate: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipmentLine {
    pub line_number: i32,
    pub description: String,
    pub quantity: Decimal,
    pub weight_kg: Decimal,
    pub volume_m3: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadPlanVehicle {
    pub vehicle_id: String,
    pub max_weight_kg: Decimal,
    pub max_volume_m3: Decimal,
    pub assigned_shipment_ids: Vec<Uuid>,
    pub total_weight_kg: Decimal,
    pub total_volume_m3: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadConstraints {
    pub max_weight_kg: Decimal,
    pub max_volume_m3: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackingEvent {
    pub event_type: TrackingEventType,
    pub event_time: chrono::DateTime<chrono::Utc>,
    pub location: Option<String>,
    pub notes: Option<String>,
}

// ---------------------------------------------------------------------------
// Pure business logic (no DB)
// ---------------------------------------------------------------------------

/// Compute freight cost for a given weight and rate.
/// If flat_rate is set, returns it directly.
/// Otherwise returns weight_kg × rate_per_kg.
pub fn compute_freight_cost(weight_kg: Decimal, rate: &CarrierRate) -> Decimal {
    if let Some(flat) = rate.flat_rate {
        return flat;
    }
    weight_kg * rate.rate_per_kg
}

/// Find a matching carrier rate for the given zones and weight.
pub fn find_matching_rate<'a>(
    rates: &'a [CarrierRate],
    origin_zone: &str,
    destination_zone: &str,
    weight_kg: Decimal,
) -> Option<&'a CarrierRate> {
    rates.iter().find(|r| {
        r.origin_zone == origin_zone
            && r.destination_zone == destination_zone
            && weight_kg >= r.min_weight_kg
            && match r.max_weight_kg {
                Some(max) => weight_kg <= max,
                None => true,
            }
    })
}

/// Sum of all shipment line weights.
pub fn compute_total_weight(lines: &[ShipmentLine]) -> Decimal {
    lines.iter().map(|l| l.weight_kg).sum()
}

/// Sum of all shipment line volumes.
pub fn compute_total_volume(lines: &[ShipmentLine]) -> Decimal {
    lines.iter().map(|l| l.volume_m3).sum()
}

/// Simple first-fit-decreasing load planning.
/// Groups shipments into vehicles respecting weight and volume constraints.
pub fn plan_loads(
    shipment_weights: &[(Uuid, Decimal, Decimal)], // (id, weight, volume)
    constraints: &LoadConstraints,
) -> Vec<LoadPlanVehicle> {
    let mut vehicles: Vec<LoadPlanVehicle> = Vec::new();

    for &(id, weight, volume) in shipment_weights {
        let mut placed = false;
        for v in vehicles.iter_mut() {
            if v.total_weight_kg + weight <= constraints.max_weight_kg
                && v.total_volume_m3 + volume <= constraints.max_volume_m3
            {
                v.assigned_shipment_ids.push(id);
                v.total_weight_kg += weight;
                v.total_volume_m3 += volume;
                placed = true;
                break;
            }
        }
        if !placed {
            let vid = format!("V{}", vehicles.len() + 1);
            vehicles.push(LoadPlanVehicle {
                vehicle_id: vid,
                max_weight_kg: constraints.max_weight_kg,
                max_volume_m3: constraints.max_volume_m3,
                assigned_shipment_ids: vec![id],
                total_weight_kg: weight,
                total_volume_m3: volume,
            });
        }
    }

    vehicles
}

// ---------------------------------------------------------------------------
// Freight Settlement (BL4646 COVERAGE row 276)
// ---------------------------------------------------------------------------

/// Status of a freight settlement document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettlementStatus {
    Draft,
    Approved,
    Invoiced,
    Paid,
    Cancelled,
}

/// A charge line within a freight settlement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettlementCharge {
    pub description: String,
    pub amount: Decimal,
    pub currency: String,
}

/// A freight settlement document aggregating charges for one or more shipments
/// (BL4646 COVERAGE row 276 — SAP TM freight settlement and charge calculation).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreightSettlement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub settlement_number: String,
    pub carrier_id: Option<Uuid>,
    pub shipment_ids: Vec<Uuid>,
    pub charges: Vec<SettlementCharge>,
    pub total_amount: Decimal,
    pub currency: String,
    pub status: SettlementStatus,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Input for computing a freight settlement from shipment data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputeSettlementInput {
    pub tenant_id: Uuid,
    pub settlement_number: String,
    pub carrier_id: Option<Uuid>,
    pub shipment_ids: Vec<Uuid>,
    pub currency: String,
    /// Pre-computed freight costs per shipment (shipment_id → cost).
    pub freight_costs: Vec<(Uuid, Decimal)>,
    /// Optional accessorial charges (description, amount).
    pub accessorials: Vec<(String, Decimal)>,
}

/// Compute a freight settlement by aggregating freight costs and accessorials
/// (BL4646 COVERAGE row 276).
pub fn compute_settlement(input: &ComputeSettlementInput) -> FreightSettlement {
    let mut charges: Vec<SettlementCharge> = input
        .freight_costs
        .iter()
        .map(|(sid, cost)| SettlementCharge {
            description: format!("Freight for shipment {}", sid),
            amount: *cost,
            currency: input.currency.clone(),
        })
        .collect();

    for (desc, amt) in &input.accessorials {
        charges.push(SettlementCharge {
            description: desc.clone(),
            amount: *amt,
            currency: input.currency.clone(),
        });
    }

    let total: Decimal = charges.iter().map(|c| c.amount).sum();

    FreightSettlement {
        id: Uuid::new_v4(),
        tenant_id: input.tenant_id,
        settlement_number: input.settlement_number.clone(),
        carrier_id: input.carrier_id,
        shipment_ids: input.shipment_ids.clone(),
        charges,
        total_amount: total,
        currency: input.currency.clone(),
        status: SettlementStatus::Draft,
        created_at: chrono::Utc::now(),
    }
}

/// Validate that a settlement has at least one charge and all amounts are non-negative
/// (BL4646 COVERAGE row 276).
pub fn validate_settlement(settlement: &FreightSettlement) -> Result<(), String> {
    if settlement.charges.is_empty() {
        return Err("settlement must have at least one charge".into());
    }
    for c in &settlement.charges {
        if c.amount < Decimal::ZERO {
            return Err(format!("charge '{}' has negative amount", c.description));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4652 M7 extensions: Yard Management, Route Planning, Track & Trace
// ---------------------------------------------------------------------------

/// A yard location representing a zone or dock door within a facility (row 268).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YardLocation {
    /// Location identifier.
    pub id: Uuid,
    /// Tenant that owns this location.
    pub tenant_id: Uuid,
    /// Zone name (e.g., "receiving", "staging", "shipping").
    pub zone: String,
    /// Dock door number or identifier.
    pub dock_door: String,
    /// Maximum capacity (in pallets, containers, or vehicles).
    pub capacity: u32,
    /// Current occupancy count.
    pub current_occupancy: u32,
}

/// Validate a yard location has non-zero capacity and occupancy does not exceed it.
pub fn validate_yard_location(loc: &YardLocation) -> Result<(), String> {
    if loc.capacity == 0 {
        return Err("yard location capacity must be greater than zero".into());
    }
    if loc.current_occupancy > loc.capacity {
        return Err(format!(
            "current_occupancy ({}) exceeds capacity ({})",
            loc.current_occupancy, loc.capacity
        ));
    }
    if loc.zone.trim().is_empty() {
        return Err("zone must not be empty".into());
    }
    if loc.dock_door.trim().is_empty() {
        return Err("dock_door must not be empty".into());
    }
    Ok(())
}

/// Check if a yard location is at full capacity.
pub fn is_yard_full(loc: &YardLocation) -> bool {
    loc.current_occupancy >= loc.capacity
}

/// Compute available slots in a yard location.
pub fn yard_available_slots(loc: &YardLocation) -> u32 {
    loc.capacity.saturating_sub(loc.current_occupancy)
}

/// A stop within a route plan (row 275).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteStop {
    /// Stop sequence number.
    pub sequence: u32,
    /// Location description or address.
    pub location: String,
    /// Planned arrival time offset from route start (minutes).
    pub planned_arrival_minutes: u32,
    /// Planned departure time offset from route start (minutes).
    pub planned_departure_minutes: u32,
    /// Shipment IDs to pick up or deliver at this stop.
    pub shipment_ids: Vec<Uuid>,
}

/// A route plan covering multiple stops for a single vehicle (row 275).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutePlan {
    /// Plan identifier.
    pub id: Uuid,
    /// Tenant that owns this plan.
    pub tenant_id: Uuid,
    /// Vehicle assigned to this route.
    pub vehicle_id: String,
    /// Ordered list of stops.
    pub stops: Vec<RouteStop>,
    /// Total distance in kilometres.
    pub total_distance_km: Decimal,
    /// Total time in minutes.
    pub total_time_minutes: u32,
}

/// Validate a route plan has at least one stop and consistent timing.
pub fn validate_route_plan(plan: &RoutePlan) -> Result<(), String> {
    if plan.stops.is_empty() {
        return Err("route plan must have at least one stop".into());
    }
    if plan.total_distance_km < Decimal::ZERO {
        return Err("total_distance_km must be non-negative".into());
    }
    // Verify stops are in ascending sequence order.
    for window in plan.stops.windows(2) {
        if window[1].sequence <= window[0].sequence {
            return Err(format!(
                "stop sequences must be strictly ascending: {} followed by {}",
                window[0].sequence, window[1].sequence
            ));
        }
        if window[1].planned_arrival_minutes < window[0].planned_departure_minutes {
            return Err(format!(
                "stop {} arrives before stop {} departs",
                window[1].sequence, window[0].sequence
            ));
        }
    }
    Ok(())
}

/// Compute total number of shipments across all stops in a route.
pub fn route_shipment_count(plan: &RoutePlan) -> usize {
    plan.stops.iter().map(|s| s.shipment_ids.len()).sum()
}

/// An enhanced tracking event with additional context (row 277).
/// Extends the existing `TrackingEvent` with tenant isolation and richer metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnhancedTrackingEvent {
    /// Event identifier.
    pub id: Uuid,
    /// Tenant that owns this event.
    pub tenant_id: Uuid,
    /// Shipment this event belongs to.
    pub shipment_id: Uuid,
    /// Type of tracking event.
    pub event_type: TrackingEventType,
    /// Timestamp of the event.
    pub timestamp: chrono::DateTime<chrono::Utc>,
    /// Geographic location (free-form or structured).
    pub location: Option<String>,
    /// Latitude (if available).
    pub latitude: Option<Decimal>,
    /// Longitude (if available).
    pub longitude: Option<Decimal>,
    /// Additional notes or remarks.
    pub notes: Option<String>,
    /// Operator or system that recorded the event.
    pub recorded_by: String,
}

/// Validate an enhanced tracking event has required fields.
pub fn validate_enhanced_tracking_event(event: &EnhancedTrackingEvent) -> Result<(), String> {
    if event.recorded_by.trim().is_empty() {
        return Err("recorded_by must not be empty".into());
    }
    // If lat is provided, lon must also be provided and vice versa.
    match (event.latitude, event.longitude) {
        (Some(_), None) | (None, Some(_)) => {
            return Err("latitude and longitude must both be present or both absent".into());
        }
        _ => {}
    }
    Ok(())
}

/// Check if two tracking events form a valid chronological sequence.
pub fn is_valid_event_sequence(
    earlier: &EnhancedTrackingEvent,
    later: &EnhancedTrackingEvent,
) -> bool {
    later.timestamp >= earlier.timestamp
}

// ---------------------------------------------------------------------------
// BL4691: Route planning and optimisation (COVERAGE row #275)
// ---------------------------------------------------------------------------

/// A stop to visit during route optimisation: a location with 2-D coordinates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptStop {
    /// Stop identifier (e.g. shipment or customer id).
    pub id: Uuid,
    /// Display name.
    pub name: String,
    /// X coordinate (km).
    pub x: Decimal,
    /// Y coordinate (km).
    pub y: Decimal,
}

/// Squared Euclidean distance between two stops (keeps Decimal exact).
fn dist2(a: &OptStop, b: &OptStop) -> Decimal {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

/// Total tour length of an ordered stop list, returning from the last stop to
/// the first (a closed loop). A single-stop or empty tour costs 0.
pub fn tour_length(stops: &[OptStop]) -> Decimal {
    if stops.len() < 2 {
        return Decimal::ZERO;
    }
    let mut total = Decimal::ZERO;
    for w in stops.windows(2) {
        // sqrt(dx^2 + dy^2) — use f64 for the root, then round to 3 dp.
        let d2 = dist2(&w[0], &w[1]);
        let f = d2.to_string().parse::<f64>().unwrap_or(0.0);
        let d = Decimal::from_f64_retain(f.sqrt()).unwrap_or(Decimal::ZERO);
        total += d.round_dp(3);
    }
    // close the loop back to the start
    let d2 = dist2(&stops[stops.len() - 1], &stops[0]);
    let f = d2.to_string().parse::<f64>().unwrap_or(0.0);
    let d = Decimal::from_f64_retain(f.sqrt()).unwrap_or(Decimal::ZERO);
    total + d.round_dp(3)
}

/// Nearest-neighbour construction: greedily visit the closest unvisited stop
/// from the current one, starting at `stops[0]`.
pub fn nearest_neighbour(stops: &[OptStop]) -> Vec<OptStop> {
    if stops.is_empty() {
        return Vec::new();
    }
    let mut remaining: Vec<OptStop> = stops[1..].to_vec();
    let mut tour = vec![stops[0].clone()];
    while !remaining.is_empty() {
        let cur = tour.last().unwrap().clone();
        let best = remaining
            .iter()
            .enumerate()
            .min_by_key(|(_, s)| dist2(&cur, s))
            .map(|(i, _)| i)
            .unwrap();
        tour.push(remaining.remove(best));
    }
    tour
}

/// 2-opt improvement: repeatedly reverse tour segments while it shortens the
/// closed tour. Runs until no improving move exists (or 500 passes, safety cap).
pub fn two_opt(tour: &[OptStop]) -> Vec<OptStop> {
    let mut best = tour.to_vec();
    if best.len() < 4 {
        return best;
    }
    let mut improved = true;
    let mut passes = 0;
    while improved && passes < 500 {
        improved = false;
        passes += 1;
        let cur_len = tour_length(&best);
        for i in 1..best.len() - 1 {
            for j in i + 1..best.len() {
                let mut candidate = best.clone();
                candidate[i..=j].reverse();
                if tour_length(&candidate) < cur_len {
                    best = candidate;
                    improved = true;
                }
            }
        }
    }
    best
}

/// Optimise a route: nearest-neighbour construction followed by 2-opt
/// improvement. Returns stops in visiting order (starts at stops[0]).
pub fn optimise_route(stops: &[OptStop]) -> Vec<OptStop> {
    let tour = nearest_neighbour(stops);
    two_opt(&tour)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4609_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64, scale: u32) -> Decimal {
        Decimal::from_i64(n).unwrap() / Decimal::from_i64(10i64.pow(scale)).unwrap()
    }

    #[test]
    fn bl4609_freight_cost_weight_times_rate() {
        let rate = CarrierRate {
            origin_zone: "ZONE-A".into(),
            destination_zone: "ZONE-B".into(),
            min_weight_kg: Decimal::ZERO,
            max_weight_kg: None,
            rate_per_kg: dec(5000, 2), // 50.00
            flat_rate: None,
        };
        let weight = dec(10000, 2); // 100.00 kg
        let cost = compute_freight_cost(weight, &rate);
        assert_eq!(cost, dec(500000, 2)); // 5000.00
    }

    #[test]
    fn bl4609_freight_cost_flat_rate_override() {
        let rate = CarrierRate {
            origin_zone: "ZONE-A".into(),
            destination_zone: "ZONE-B".into(),
            min_weight_kg: Decimal::ZERO,
            max_weight_kg: None,
            rate_per_kg: dec(5000, 2),
            flat_rate: Some(dec(7500, 2)), // 75.00 flat
        };
        let weight = dec(10000, 2);
        let cost = compute_freight_cost(weight, &rate);
        assert_eq!(cost, dec(7500, 2)); // flat rate used
    }

    #[test]
    fn bl4609_freight_cost_no_matching_rate_returns_none() {
        let rates = vec![CarrierRate {
            origin_zone: "ZONE-A".into(),
            destination_zone: "ZONE-B".into(),
            min_weight_kg: Decimal::ZERO,
            max_weight_kg: Some(dec(5000, 2)),
            rate_per_kg: dec(5000, 2),
            flat_rate: None,
        }];
        let result = find_matching_rate(&rates, "ZONE-A", "ZONE-C", dec(1000, 2));
        assert!(result.is_none());
    }

    #[test]
    fn bl4609_load_planning_respects_weight_capacity() {
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let id3 = Uuid::new_v4();
        let shipments = vec![
            (id1, dec(6000, 2), dec(100, 2)), // 60 kg, 1 m³
            (id2, dec(6000, 2), dec(100, 2)), // 60 kg, 1 m³
            (id3, dec(3000, 2), dec(50, 2)),  // 30 kg, 0.5 m³
        ];
        let constraints = LoadConstraints {
            max_weight_kg: dec(10000, 2), // 100 kg
            max_volume_m3: dec(500, 2),   // 5 m³
        };
        let plan = plan_loads(&shipments, &constraints);
        // id1 + id3 fit (90 kg), id2 needs its own vehicle
        assert_eq!(plan.len(), 2);
        assert!(plan[0].total_weight_kg <= constraints.max_weight_kg);
        assert!(plan[1].total_weight_kg <= constraints.max_weight_kg);
    }

    #[test]
    fn bl4609_load_planning_respects_volume_capacity() {
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let shipments = vec![
            (id1, dec(1000, 2), dec(300, 2)), // 10 kg, 3 m³
            (id2, dec(1000, 2), dec(300, 2)), // 10 kg, 3 m³
        ];
        let constraints = LoadConstraints {
            max_weight_kg: dec(10000, 2), // 100 kg (weight fine)
            max_volume_m3: dec(500, 2),   // 5 m³ (volume forces split)
        };
        let plan = plan_loads(&shipments, &constraints);
        assert_eq!(plan.len(), 2);
    }

    #[test]
    fn bl4609_status_transition_valid() {
        assert!(ShipmentStatus::Planned.can_transition_to(ShipmentStatus::CarrierAssigned));
        assert!(ShipmentStatus::CarrierAssigned.can_transition_to(ShipmentStatus::PickedUp));
        assert!(ShipmentStatus::PickedUp.can_transition_to(ShipmentStatus::InTransit));
        assert!(ShipmentStatus::InTransit.can_transition_to(ShipmentStatus::OutForDelivery));
        assert!(ShipmentStatus::OutForDelivery.can_transition_to(ShipmentStatus::Delivered));
        assert!(ShipmentStatus::Exception.can_transition_to(ShipmentStatus::InTransit));
    }

    #[test]
    fn bl4609_status_transition_invalid() {
        assert!(!ShipmentStatus::Delivered.can_transition_to(ShipmentStatus::Planned));
        assert!(!ShipmentStatus::Cancelled.can_transition_to(ShipmentStatus::Planned));
        assert!(!ShipmentStatus::Planned.can_transition_to(ShipmentStatus::Delivered));
        assert!(!ShipmentStatus::InTransit.can_transition_to(ShipmentStatus::Planned));
    }

    #[test]
    fn bl4609_status_terminal_states() {
        assert!(ShipmentStatus::Delivered.is_terminal());
        assert!(ShipmentStatus::Cancelled.is_terminal());
        assert!(!ShipmentStatus::Planned.is_terminal());
        assert!(!ShipmentStatus::InTransit.is_terminal());
        assert!(!ShipmentStatus::Exception.is_terminal());
    }

    #[test]
    fn bl4609_shipment_total_weight_is_sum_of_lines() {
        let lines = vec![
            ShipmentLine {
                line_number: 1,
                description: "Widget A".into(),
                quantity: dec(1000, 0),
                weight_kg: dec(2500, 2), // 25.00
                volume_m3: dec(1000, 2), // 10.00
            },
            ShipmentLine {
                line_number: 2,
                description: "Widget B".into(),
                quantity: dec(500, 0),
                weight_kg: dec(1500, 2), // 15.00
                volume_m3: dec(500, 2),  // 5.00
            },
        ];
        assert_eq!(compute_total_weight(&lines), dec(4000, 2)); // 40.00
        assert_eq!(compute_total_volume(&lines), dec(1500, 2)); // 15.00
    }

    #[test]
    fn bl4609_tracking_event_immutable_timestamp() {
        let now = chrono::Utc::now();
        let event = TrackingEvent {
            event_type: TrackingEventType::PickedUp,
            event_time: now,
            location: Some("Warehouse A".into()),
            notes: None,
        };
        assert_eq!(event.event_time, now);
        assert_eq!(event.event_type, TrackingEventType::PickedUp);
    }

    #[test]
    fn bl4609_find_rate_within_weight_bracket() {
        let rates = vec![
            CarrierRate {
                origin_zone: "A".into(),
                destination_zone: "B".into(),
                min_weight_kg: Decimal::ZERO,
                max_weight_kg: Some(dec(5000, 2)),
                rate_per_kg: dec(1000, 2),
                flat_rate: None,
            },
            CarrierRate {
                origin_zone: "A".into(),
                destination_zone: "B".into(),
                min_weight_kg: dec(5001, 2),
                max_weight_kg: None,
                rate_per_kg: dec(800, 2),
                flat_rate: None,
            },
        ];
        let r = find_matching_rate(&rates, "A", "B", dec(3000, 2));
        assert!(r.is_some());
        assert_eq!(r.unwrap().rate_per_kg, dec(1000, 2));

        let r2 = find_matching_rate(&rates, "A", "B", dec(8000, 2));
        assert!(r2.is_some());
        assert_eq!(r2.unwrap().rate_per_kg, dec(800, 2));
    }

    /// BL4646 COVERAGE row 276: compute freight settlement aggregates charges.
    #[test]
    fn bl4646_compute_freight_settlement() {
        let sid1 = Uuid::new_v4();
        let sid2 = Uuid::new_v4();
        let input = ComputeSettlementInput {
            tenant_id: Uuid::new_v4(),
            settlement_number: "FS-2027-001".into(),
            carrier_id: Some(Uuid::new_v4()),
            shipment_ids: vec![sid1, sid2],
            currency: "INR".into(),
            freight_costs: vec![(sid1, dec(500000, 2)), (sid2, dec(300000, 2))],
            accessorials: vec![("Fuel surcharge".into(), dec(50000, 2))],
        };
        let settlement = compute_settlement(&input);
        assert_eq!(settlement.charges.len(), 3);
        assert_eq!(settlement.total_amount, dec(850000, 2));
        assert_eq!(settlement.status, SettlementStatus::Draft);
        assert_eq!(settlement.currency, "INR");
        assert!(validate_settlement(&settlement).is_ok());
    }

    /// BL4646 COVERAGE row 276: reject settlement with no charges.
    #[test]
    fn bl4646_reject_empty_settlement() {
        let settlement = FreightSettlement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            settlement_number: "FS-EMPTY".into(),
            carrier_id: None,
            shipment_ids: vec![],
            charges: vec![],
            total_amount: Decimal::ZERO,
            currency: "INR".into(),
            status: SettlementStatus::Draft,
            created_at: chrono::Utc::now(),
        };
        assert!(validate_settlement(&settlement).is_err());
    }

    /// BL4646 COVERAGE row 276: reject settlement with negative charge.
    #[test]
    fn bl4646_reject_negative_charge() {
        let settlement = FreightSettlement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            settlement_number: "FS-NEG".into(),
            carrier_id: None,
            shipment_ids: vec![Uuid::new_v4()],
            charges: vec![SettlementCharge {
                description: "Bad charge".into(),
                amount: dec(-100, 2),
                currency: "INR".into(),
            }],
            total_amount: dec(-100, 2),
            currency: "INR".into(),
            status: SettlementStatus::Draft,
            created_at: chrono::Utc::now(),
        };
        assert!(validate_settlement(&settlement).is_err());
    }

    // -----------------------------------------------------------------------
    // BL4652 row 268: Yard management tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_yard_location_valid() {
        let loc = YardLocation {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            zone: "receiving".to_string(),
            dock_door: "D1".to_string(),
            capacity: 10,
            current_occupancy: 3,
        };
        assert!(validate_yard_location(&loc).is_ok());
    }

    #[test]
    fn bl4652_validate_yard_location_zero_capacity() {
        let loc = YardLocation {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            zone: "staging".to_string(),
            dock_door: "D2".to_string(),
            capacity: 0,
            current_occupancy: 0,
        };
        assert!(validate_yard_location(&loc).is_err());
    }

    #[test]
    fn bl4652_validate_yard_location_over_capacity() {
        let loc = YardLocation {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            zone: "shipping".to_string(),
            dock_door: "D3".to_string(),
            capacity: 5,
            current_occupancy: 6,
        };
        assert!(validate_yard_location(&loc).is_err());
    }

    #[test]
    fn bl4652_yard_full_and_available() {
        let full = YardLocation {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            zone: "a".to_string(),
            dock_door: "X".to_string(),
            capacity: 5,
            current_occupancy: 5,
        };
        assert!(is_yard_full(&full));
        assert_eq!(yard_available_slots(&full), 0);

        let partial = YardLocation {
            current_occupancy: 2,
            ..full.clone()
        };
        assert!(!is_yard_full(&partial));
        assert_eq!(yard_available_slots(&partial), 3);
    }

    // -----------------------------------------------------------------------
    // BL4652 row 275: Route planning tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_route_plan_valid() {
        let plan = RoutePlan {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            vehicle_id: "V1".to_string(),
            stops: vec![
                RouteStop {
                    sequence: 1,
                    location: "Warehouse".to_string(),
                    planned_arrival_minutes: 0,
                    planned_departure_minutes: 30,
                    shipment_ids: vec![Uuid::nil()],
                },
                RouteStop {
                    sequence: 2,
                    location: "Customer A".to_string(),
                    planned_arrival_minutes: 60,
                    planned_departure_minutes: 90,
                    shipment_ids: vec![Uuid::nil()],
                },
            ],
            total_distance_km: dec(150, 0),
            total_time_minutes: 120,
        };
        assert!(validate_route_plan(&plan).is_ok());
    }

    #[test]
    fn bl4652_validate_route_plan_empty_stops() {
        let plan = RoutePlan {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            vehicle_id: "V2".to_string(),
            stops: vec![],
            total_distance_km: Decimal::ZERO,
            total_time_minutes: 0,
        };
        assert!(validate_route_plan(&plan).is_err());
    }

    #[test]
    fn bl4652_validate_route_plan_bad_sequence() {
        let plan = RoutePlan {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            vehicle_id: "V3".to_string(),
            stops: vec![
                RouteStop {
                    sequence: 2,
                    location: "A".to_string(),
                    planned_arrival_minutes: 0,
                    planned_departure_minutes: 10,
                    shipment_ids: vec![],
                },
                RouteStop {
                    sequence: 1,
                    location: "B".to_string(),
                    planned_arrival_minutes: 20,
                    planned_departure_minutes: 30,
                    shipment_ids: vec![],
                },
            ],
            total_distance_km: dec(50, 0),
            total_time_minutes: 40,
        };
        assert!(validate_route_plan(&plan).is_err());
    }

    #[test]
    fn bl4652_route_shipment_count() {
        let plan = RoutePlan {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            vehicle_id: "V4".to_string(),
            stops: vec![
                RouteStop {
                    sequence: 1,
                    location: "A".to_string(),
                    planned_arrival_minutes: 0,
                    planned_departure_minutes: 10,
                    shipment_ids: vec![Uuid::nil(), Uuid::nil()],
                },
                RouteStop {
                    sequence: 2,
                    location: "B".to_string(),
                    planned_arrival_minutes: 20,
                    planned_departure_minutes: 30,
                    shipment_ids: vec![Uuid::nil()],
                },
            ],
            total_distance_km: dec(100, 0),
            total_time_minutes: 40,
        };
        assert_eq!(route_shipment_count(&plan), 3);
    }

    // -----------------------------------------------------------------------
    // BL4652 row 277: Enhanced tracking event tests
    // -----------------------------------------------------------------------

    #[test]
    fn bl4652_validate_enhanced_tracking_event_valid() {
        let event = EnhancedTrackingEvent {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            shipment_id: Uuid::nil(),
            event_type: TrackingEventType::PickedUp,
            timestamp: chrono::Utc::now(),
            location: Some("Mumbai Port".to_string()),
            latitude: Some(dec(190760, 4)),
            longitude: Some(dec(728777, 4)),
            notes: None,
            recorded_by: "driver_app".to_string(),
        };
        assert!(validate_enhanced_tracking_event(&event).is_ok());
    }

    #[test]
    fn bl4652_validate_enhanced_tracking_event_empty_recorder() {
        let event = EnhancedTrackingEvent {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            shipment_id: Uuid::nil(),
            event_type: TrackingEventType::InTransit,
            timestamp: chrono::Utc::now(),
            location: None,
            latitude: None,
            longitude: None,
            notes: None,
            recorded_by: "".to_string(),
        };
        assert!(validate_enhanced_tracking_event(&event).is_err());
    }

    #[test]
    fn bl4652_validate_enhanced_tracking_event_lat_without_lon() {
        let event = EnhancedTrackingEvent {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            shipment_id: Uuid::nil(),
            event_type: TrackingEventType::Delivered,
            timestamp: chrono::Utc::now(),
            location: None,
            latitude: Some(dec(190760, 4)),
            longitude: None,
            notes: None,
            recorded_by: "system".to_string(),
        };
        assert!(validate_enhanced_tracking_event(&event).is_err());
    }

    #[test]
    fn bl4652_event_sequence_ordering() {
        let t1 = chrono::Utc::now();
        let t2 = t1 + chrono::Duration::hours(1);
        let earlier = EnhancedTrackingEvent {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            shipment_id: Uuid::nil(),
            event_type: TrackingEventType::PickedUp,
            timestamp: t1,
            location: None,
            latitude: None,
            longitude: None,
            notes: None,
            recorded_by: "sys".to_string(),
        };
        let later = EnhancedTrackingEvent {
            timestamp: t2,
            event_type: TrackingEventType::InTransit,
            ..earlier.clone()
        };
        assert!(is_valid_event_sequence(&earlier, &later));
        assert!(!is_valid_event_sequence(&later, &earlier));
    }

    #[test]
    fn bl4652_transport_schema_has_bl4652_tables() {
        assert!(TRANSPORT_SCHEMA_SQL.contains("tm_yard_location"));
        assert!(TRANSPORT_SCHEMA_SQL.contains("tm_route_plan"));
        assert!(TRANSPORT_SCHEMA_SQL.contains("tm_enhanced_tracking_event"));
    }
}

// ---------------------------------------------------------------------------
// BL4646 — Row #276: Freight settlement and charge calculation
// ---------------------------------------------------------------------------

/// Type of freight charge component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeType {
    BaseRate,
    FuelSurcharge,
    Accessorial,
    Detention,
    Toll,
    Insurance,
}

/// A single freight charge line item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreightCharge {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub shipment_id: Uuid,
    pub charge_type: ChargeType,
    pub description: String,
    pub amount: Decimal,
    pub currency_code: String,
}

/// Calculate total freight charges for a shipment.
pub fn calculate_total_charges(charges: &[FreightCharge], shipment_id: Uuid) -> Decimal {
    charges
        .iter()
        .filter(|c| c.shipment_id == shipment_id)
        .map(|c| c.amount)
        .sum()
}

/// Validate that a freight settlement has at least one charge and all amounts are non-negative.
pub fn validate_freight_settlement(
    charges: &[FreightCharge],
    shipment_id: Uuid,
) -> Result<(), &'static str> {
    let relevant: Vec<&FreightCharge> = charges
        .iter()
        .filter(|c| c.shipment_id == shipment_id)
        .collect();
    if relevant.is_empty() {
        return Err("freight settlement requires at least one charge");
    }
    for charge in &relevant {
        if charge.amount < Decimal::ZERO {
            return Err("freight charge amounts must be non-negative");
        }
    }
    Ok(())
}

/// Compute fuel surcharge as a percentage of base rate based on current fuel index.
pub fn compute_fuel_surcharge(base_rate: Decimal, fuel_index_pct: f64) -> Decimal {
    base_rate * Decimal::from_f64_retain(fuel_index_pct / 100.0).unwrap_or(Decimal::ZERO)
}

#[cfg(test)]
mod bl4646_freight_tests {
    use super::*;
    use rust_decimal::prelude::FromPrimitive;

    fn dec(n: i64) -> Decimal {
        Decimal::from_i64(n).unwrap()
    }

    fn make_charge(shipment: Uuid, ctype: ChargeType, amount: i64) -> FreightCharge {
        FreightCharge {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            shipment_id: shipment,
            charge_type: ctype,
            description: format!("{:?}", ctype),
            amount: dec(amount),
            currency_code: "USD".into(),
        }
    }

    #[test]
    fn bl4646_calculate_total_charges() {
        let sid = Uuid::new_v4();
        let charges = vec![
            make_charge(sid, ChargeType::BaseRate, 1000),
            make_charge(sid, ChargeType::FuelSurcharge, 150),
            make_charge(sid, ChargeType::Toll, 50),
        ];
        assert_eq!(calculate_total_charges(&charges, sid), dec(1200));
    }

    #[test]
    fn bl4646_total_excludes_other_shipments() {
        let sid1 = Uuid::new_v4();
        let sid2 = Uuid::new_v4();
        let charges = vec![
            make_charge(sid1, ChargeType::BaseRate, 1000),
            make_charge(sid2, ChargeType::BaseRate, 500),
        ];
        assert_eq!(calculate_total_charges(&charges, sid1), dec(1000));
    }

    #[test]
    fn bl4646_validate_settlement_passes() {
        let sid = Uuid::new_v4();
        let charges = vec![make_charge(sid, ChargeType::BaseRate, 1000)];
        assert!(validate_freight_settlement(&charges, sid).is_ok());
    }

    #[test]
    fn bl4646_validate_empty_settlement_fails() {
        let sid = Uuid::new_v4();
        assert!(validate_freight_settlement(&[], sid).is_err());
    }

    #[test]
    fn bl4646_validate_negative_charge_fails() {
        let sid = Uuid::new_v4();
        let charges = vec![FreightCharge {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            shipment_id: sid,
            charge_type: ChargeType::BaseRate,
            description: "bad".into(),
            amount: dec(-100),
            currency_code: "USD".into(),
        }];
        assert!(validate_freight_settlement(&charges, sid).is_err());
    }

    #[test]
    fn bl4646_fuel_surcharge_calculation() {
        let surcharge = compute_fuel_surcharge(dec(2000), 12.5);
        assert_eq!(surcharge, dec(250)); // 2000 * 12.5%
    }

    #[test]
    fn bl4646_fuel_surcharge_zero_index() {
        let surcharge = compute_fuel_surcharge(dec(2000), 0.0);
        assert_eq!(surcharge, Decimal::ZERO);
    }

    // -------------------------------------------------------------------
    // BL4691: Route optimisation (COVERAGE row #275)
    // -------------------------------------------------------------------

    fn stop(id: u32, x: f64, y: f64) -> OptStop {
        OptStop {
            id: Uuid::from_u128(id as u128),
            name: format!("stop-{id}"),
            x: Decimal::from_f64_retain(x).unwrap(),
            y: Decimal::from_f64_retain(y).unwrap(),
        }
    }

    #[test]
    fn bl4691_nearest_neighbour_visits_all_stops() {
        let stops = vec![
            stop(1, 0.0, 0.0),
            stop(2, 3.0, 4.0),
            stop(3, 6.0, 8.0),
            stop(4, 10.0, 2.0),
        ];
        let tour = nearest_neighbour(&stops);
        assert_eq!(tour.len(), stops.len());
        assert_eq!(tour[0].id, stops[0].id, "tour starts at the first stop");
        let mut ids: Vec<_> = tour.iter().map(|s| s.id).collect();
        ids.sort();
        let mut want: Vec<_> = stops.iter().map(|s| s.id).collect();
        want.sort();
        assert_eq!(ids, want, "every stop visited exactly once");
    }

    #[test]
    fn bl4691_two_opt_shortens_or_preserves_tour() {
        // A crossing tour that 2-opt can improve: points laid out so the
        // nearest-neighbour order crosses itself.
        let stops = vec![
            stop(1, 0.0, 0.0),
            stop(2, 10.0, 0.0),
            stop(3, 1.0, 5.0),
            stop(4, 9.0, 5.0),
        ];
        let nn = nearest_neighbour(&stops);
        let improved = two_opt(&nn);
        assert!(
            tour_length(&improved) <= tour_length(&nn),
            "2-opt never lengthens the tour ({} vs {})",
            tour_length(&nn),
            tour_length(&improved)
        );
    }

    #[test]
    fn bl4691_optimise_route_returns_all_stops() {
        let stops = vec![
            stop(1, 0.0, 0.0),
            stop(2, 5.0, 5.0),
            stop(3, 9.0, 0.0),
            stop(4, 4.0, 8.0),
            stop(5, 2.0, 3.0),
        ];
        let tour = optimise_route(&stops);
        assert_eq!(tour.len(), stops.len());
        assert_eq!(tour[0].id, stops[0].id);
        assert!(tour_length(&tour) > Decimal::ZERO);
    }

    #[test]
    fn bl4691_tour_length_empty_and_single_are_zero() {
        assert_eq!(tour_length(&[]), Decimal::ZERO);
        assert_eq!(tour_length(&[stop(1, 3.0, 4.0)]), Decimal::ZERO);
    }

    #[test]
    fn bl4691_tour_length_known_geometry() {
        // Square: 4 corners of a 3x3 grid. Any closed tour = 4 sides = 12 km
        // (or 2 sides + 2 diagonals = 14.485..), never shorter than 12.
        let square = vec![
            stop(1, 0.0, 0.0),
            stop(2, 3.0, 0.0),
            stop(3, 3.0, 3.0),
            stop(4, 0.0, 3.0),
        ];
        let tour = optimise_route(&square);
        assert!(
            tour_length(&tour) >= Decimal::from(12),
            "tour of 3x3 square must be at least its perimeter 12, got {}",
            tour_length(&tour)
        );
    }
}

pub mod bl4671_control_tower;

pub use bl4671_control_tower::*;

// ---------------------------------------------------------------------------
// BL4826 — COVERAGE rows 273/274: Freight order management and carrier
// tendering. A freight order groups shipments for one transport execution;
// tendering offers it to candidate carriers and the cheapest accepting
// carrier wins (SAP TM freight-order/tendering equivalent).
// ---------------------------------------------------------------------------

/// Lifecycle of a freight order (BL4826 row 273).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FreightOrderStatus {
    Planned,
    Tendered,
    Accepted,
    InExecution,
    Completed,
    Cancelled,
}

impl FreightOrderStatus {
    pub fn can_transition_to(self, to: Self) -> bool {
        matches!(
            (self, to),
            (Self::Planned, Self::Tendered)
                | (Self::Planned, Self::Cancelled)
                | (Self::Tendered, Self::Accepted)
                | (Self::Tendered, Self::Cancelled)
                | (Self::Accepted, Self::InExecution)
                | (Self::Accepted, Self::Cancelled)
                | (Self::InExecution, Self::Completed)
        )
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

/// A freight order: the executable transport document for one or more shipments
/// (BL4826 row 273).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreightOrder {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub order_number: String,
    pub shipment_ids: Vec<Uuid>,
    pub origin_zone: String,
    pub destination_zone: String,
    pub total_weight_kg: Decimal,
    pub status: FreightOrderStatus,
}

/// Validate a freight order before it can be tendered (BL4826 row 273).
pub fn validate_freight_order(order: &FreightOrder) -> Result<(), String> {
    if order.order_number.trim().is_empty() {
        return Err("order number must not be empty".into());
    }
    if order.shipment_ids.is_empty() {
        return Err("freight order must carry at least one shipment".into());
    }
    if order.origin_zone.trim().is_empty() || order.destination_zone.trim().is_empty() {
        return Err("origin and destination zones must not be empty".into());
    }
    if order.total_weight_kg <= Decimal::ZERO {
        return Err("freight order must have positive total weight".into());
    }
    Ok(())
}

/// A tender offer: one carrier's price for executing the freight order
/// (BL4826 row 274).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenderOffer {
    pub carrier_id: Uuid,
    pub rate_per_kg: Decimal,
    pub flat_rate: Option<Decimal>,
}

impl TenderOffer {
    /// Price of this offer for the given weight (same rule as freight cost).
    pub fn price_for(&self, weight_kg: Decimal) -> Decimal {
        match self.flat_rate {
            Some(flat) => flat,
            None => weight_kg * self.rate_per_kg,
        }
    }
}

/// Tender a freight order to candidate carriers and pick the cheapest offer
/// (BL4826 row 274). Returns the winning carrier and its price; errors when no
/// offer was submitted or an offer price is negative.
pub fn tender_freight_order(
    offers: &[TenderOffer],
    weight_kg: Decimal,
) -> Result<(Uuid, Decimal), String> {
    if offers.is_empty() {
        return Err("tendering requires at least one carrier offer".into());
    }
    let mut best: Option<(Uuid, Decimal)> = None;
    for o in offers {
        let price = o.price_for(weight_kg);
        if price < Decimal::ZERO {
            return Err(format!("offer from carrier {} is negative", o.carrier_id));
        }
        if best.map(|(_, p)| price < p).unwrap_or(true) {
            best = Some((o.carrier_id, price));
        }
    }
    best.ok_or_else(|| "no usable offer".into())
}

#[cfg(test)]
mod bl4826_freight_order_tests {
    use super::*;

    fn order() -> FreightOrder {
        FreightOrder {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            order_number: "FO-4826-1".into(),
            shipment_ids: vec![Uuid::new_v4(), Uuid::new_v4()],
            origin_zone: "EU-CENTRAL".into(),
            destination_zone: "US-EAST".into(),
            total_weight_kg: Decimal::new(1200, 0),
            status: FreightOrderStatus::Planned,
        }
    }

    #[test]
    fn bl4826_validate_freight_order_accepts_valid_and_rejects_gaps() {
        let o = order();
        assert!(validate_freight_order(&o).is_ok());
        let mut bad = o.clone();
        bad.shipment_ids.clear();
        assert!(validate_freight_order(&bad).is_err());
        let mut bad = o.clone();
        bad.total_weight_kg = Decimal::ZERO;
        assert!(validate_freight_order(&bad).is_err());
        let mut bad = o;
        bad.order_number = "  ".into();
        assert!(validate_freight_order(&bad).is_err());
    }

    #[test]
    fn bl4826_freight_order_lifecycle_transitions() {
        let mut o = order();
        assert!(o.status.can_transition_to(FreightOrderStatus::Tendered));
        o.status = FreightOrderStatus::Tendered;
        assert!(o.status.can_transition_to(FreightOrderStatus::Accepted));
        o.status = FreightOrderStatus::Accepted;
        assert!(o.status.can_transition_to(FreightOrderStatus::InExecution));
        o.status = FreightOrderStatus::InExecution;
        assert!(o.status.can_transition_to(FreightOrderStatus::Completed));
        o.status = FreightOrderStatus::Completed;
        assert!(o.status.is_terminal());
        // illegal jumps
        assert!(!FreightOrderStatus::Planned.can_transition_to(FreightOrderStatus::Completed));
        assert!(!FreightOrderStatus::Tendered.can_transition_to(FreightOrderStatus::InExecution));
    }

    #[test]
    fn bl4826_tendering_selects_cheapest_carrier() {
        let offers = vec![
            TenderOffer {
                carrier_id: Uuid::new_v4(),
                rate_per_kg: Decimal::new(25, 2),
                flat_rate: None,
            },
            TenderOffer {
                carrier_id: Uuid::new_v4(),
                rate_per_kg: Decimal::new(18, 2),
                flat_rate: None,
            },
            TenderOffer {
                carrier_id: Uuid::new_v4(),
                rate_per_kg: Decimal::ZERO,
                flat_rate: Some(Decimal::new(250, 0)),
            },
        ];
        let (carrier, price) = tender_freight_order(&offers, Decimal::new(1200, 0)).unwrap();
        assert_eq!(
            carrier, offers[1].carrier_id,
            "0.18/kg * 1200 = 216 beats 300 and the 250 flat"
        );
        assert_eq!(price, Decimal::new(216, 0));
    }

    #[test]
    fn bl4826_tendering_rejects_no_offers_and_negative_prices() {
        assert!(tender_freight_order(&[], Decimal::new(100, 0)).is_err());
        let bad = vec![TenderOffer {
            carrier_id: Uuid::new_v4(),
            rate_per_kg: Decimal::new(-1, 0),
            flat_rate: None,
        }];
        assert!(tender_freight_order(&bad, Decimal::new(100, 0)).is_err());
    }
}
