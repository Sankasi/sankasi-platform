// ---------------------------------------------------------------------------
// BL4671: Industry clouds — rows 171 (Energy & Utilities), 172
// (Communications), 173 (Media), 177 (Automotive), 178 (Life Sciences).
// Each is a compact, real domain module: metering/billing, subscriptions and
// activations, content rights, vehicle/dealer/owner records, and clinical
// sites with regulatory submissions.
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Errors shared by the industry modules.
#[derive(Debug, thiserror::Error)]
pub enum IndError {
    #[error("validation error: {0}")]
    Validation(String),
}

// ---------------------------------------------------------------------------
// Row 171 — Energy & Utilities Cloud: metering and billing
// ---------------------------------------------------------------------------

/// A meter reading for one meter in one period.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MeterReading {
    pub meter_id: Uuid,
    pub reading: Decimal,
    pub at: DateTime<Utc>,
}

/// A computed consumption charge.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConsumptionCharge {
    pub meter_id: Uuid,
    pub consumed: Decimal,
    pub rate: Decimal,
    pub amount: Decimal,
}

/// BL4671 row 171: consumption between two readings (meter must not go backwards).
pub fn consumption(previous: &MeterReading, current: &MeterReading) -> Result<Decimal, IndError> {
    if previous.meter_id != current.meter_id {
        return Err(IndError::Validation(
            "readings must be from the same meter".into(),
        ));
    }
    if current.at < previous.at {
        return Err(IndError::Validation(
            "current reading must be after the previous".into(),
        ));
    }
    if current.reading < previous.reading {
        return Err(IndError::Validation("meter reading went backwards".into()));
    }
    Ok(current.reading - previous.reading)
}

/// BL4671 row 171: bill a period — consumed units × rate, tiered above the included allowance.
pub fn bill(
    previous: &MeterReading,
    current: &MeterReading,
    rate: Decimal,
    included_units: Decimal,
) -> Result<ConsumptionCharge, IndError> {
    if rate < Decimal::ZERO {
        return Err(IndError::Validation("rate must not be negative".into()));
    }
    if included_units < Decimal::ZERO {
        return Err(IndError::Validation(
            "included units must not be negative".into(),
        ));
    }
    let used = consumption(previous, current)?;
    let billable = if used > included_units {
        used - included_units
    } else {
        Decimal::ZERO
    };
    Ok(ConsumptionCharge {
        meter_id: current.meter_id,
        consumed: used,
        rate,
        amount: billable * rate,
    })
}

// ---------------------------------------------------------------------------
// Row 172 — Communications Cloud: subscriptions and activations
// ---------------------------------------------------------------------------

/// A telecom subscription for a customer's line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CommSubscription {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub msisdn: String,
    pub plan: String,
    /// Pending activation, active, or suspended.
    pub status: CommStatus,
    pub activated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommStatus {
    Pending,
    Active,
    Suspended,
}

/// BL4671 row 172: create a subscription — MSISDN must be a sane E.164-ish number.
pub fn create_subscription(
    tenant_id: Uuid,
    msisdn: &str,
    plan: &str,
) -> Result<CommSubscription, IndError> {
    let msisdn = msisdn.trim().trim_start_matches('+').to_string();
    if msisdn.len() < 8 || msisdn.len() > 15 || !msisdn.chars().all(|c| c.is_ascii_digit()) {
        return Err(IndError::Validation("msisdn must be 8-15 digits".into()));
    }
    if plan.trim().is_empty() {
        return Err(IndError::Validation("subscription needs a plan".into()));
    }
    Ok(CommSubscription {
        id: Uuid::new_v4(),
        tenant_id,
        msisdn,
        plan: plan.trim().to_string(),
        status: CommStatus::Pending,
        activated_at: None,
    })
}

/// BL4671 row 172: activate a pending subscription (idempotent for already-active ones).
pub fn activate(sub: &mut CommSubscription, at: DateTime<Utc>) -> Result<(), IndError> {
    match sub.status {
        CommStatus::Active => Ok(()),
        CommStatus::Suspended => Err(IndError::Validation(
            "a suspended subscription must be resumed, not activated".into(),
        )),
        CommStatus::Pending => {
            sub.status = CommStatus::Active;
            sub.activated_at = Some(at);
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Row 173 — Media Cloud: advertising placements and content rights
// ---------------------------------------------------------------------------

/// A content right: a licensee may use a title in territories through a window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContentRight {
    pub id: Uuid,
    pub title: String,
    pub licensee: String,
    pub territories: Vec<String>,
    pub exclusive: bool,
    pub starts_on: DateTime<Utc>,
    pub ends_on: DateTime<Utc>,
}

/// BL4671 row 173: grant a right — window must be sane and territories named.
pub fn grant_right(
    title: &str,
    licensee: &str,
    territories: Vec<String>,
    exclusive: bool,
    starts_on: DateTime<Utc>,
    ends_on: DateTime<Utc>,
) -> Result<ContentRight, IndError> {
    if title.trim().is_empty() || licensee.trim().is_empty() {
        return Err(IndError::Validation(
            "rights need a title and a licensee".into(),
        ));
    }
    if territories.iter().any(|t| t.trim().is_empty()) {
        return Err(IndError::Validation("territories must be named".into()));
    }
    if ends_on <= starts_on {
        return Err(IndError::Validation(
            "right must end after it starts".into(),
        ));
    }
    Ok(ContentRight {
        id: Uuid::new_v4(),
        title: title.trim().to_string(),
        licensee: licensee.trim().to_string(),
        territories,
        exclusive,
        starts_on,
        ends_on,
    })
}

/// BL4671 row 173: can the licensee use the title in the territory at the given time?
pub fn right_covers(
    right: &ContentRight,
    territory: &str,
    at: DateTime<Utc>,
) -> Result<bool, IndError> {
    if territory.trim().is_empty() {
        return Err(IndError::Validation("a territory is required".into()));
    }
    Ok(at >= right.starts_on
        && at <= right.ends_on
        && right.territories.iter().any(|t| t == territory))
}

/// BL4671 row 173: an exclusive right conflicts with any overlapping right in a shared territory.
pub fn exclusive_conflicts(
    exclusive: &ContentRight,
    other: &ContentRight,
) -> Result<bool, IndError> {
    if !exclusive.exclusive {
        return Ok(false);
    }
    let overlap_time = exclusive.starts_on <= other.ends_on && other.starts_on <= exclusive.ends_on;
    let shared = exclusive
        .territories
        .iter()
        .any(|t| other.territories.contains(t));
    Ok(overlap_time && shared)
}

// ---------------------------------------------------------------------------
// Row 177 — Automotive Cloud: vehicles, dealers and owners
// ---------------------------------------------------------------------------

/// A vehicle registered with a dealer and an owner.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Vehicle {
    pub id: Uuid,
    pub vin: String,
    pub dealer_id: Uuid,
    pub owner_id: Option<Uuid>,
    pub odometer_km: u32,
}

/// BL4671 row 177: register a vehicle — VIN must be 17 characters, alnum, no I/O/Q.
pub fn register_vehicle(vin: &str, dealer_id: Uuid) -> Result<Vehicle, IndError> {
    let vin = vin.trim().to_uppercase();
    if vin.len() != 17 {
        return Err(IndError::Validation("VIN must be 17 characters".into()));
    }
    if vin
        .chars()
        .any(|c| matches!(c, 'I' | 'O' | 'Q') || !c.is_ascii_alphanumeric())
    {
        return Err(IndError::Validation(
            "VIN must not contain I, O or Q".into(),
        ));
    }
    Ok(Vehicle {
        id: Uuid::new_v4(),
        vin,
        dealer_id,
        owner_id: None,
        odometer_km: 0,
    })
}

/// BL4671 row 177: transfer the vehicle to an owner (re-registration allowed).
pub fn transfer_owner(vehicle: &mut Vehicle, new_owner: Uuid) {
    vehicle.owner_id = Some(new_owner);
}

/// BL4671 row 177: record an odometer update — never below the current value.
pub fn record_odometer(vehicle: &mut Vehicle, km: u32) -> Result<u32, IndError> {
    if km < vehicle.odometer_km {
        return Err(IndError::Validation(format!(
            "odometer rollback: {} < {}",
            km, vehicle.odometer_km
        )));
    }
    vehicle.odometer_km = km;
    Ok(km)
}

// ---------------------------------------------------------------------------
// Row 178 — Life Sciences Cloud: clinical sites and regulatory submissions
// ---------------------------------------------------------------------------

/// A clinical trial site with its enrolled subjects.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrialSite {
    pub id: Uuid,
    pub name: String,
    pub country: String,
    pub enrolled_subjects: u32,
    /// Approved target enrolment for the site.
    pub target_subjects: u32,
}

/// A regulatory submission for a trial.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegulatorySubmission {
    pub id: Uuid,
    pub trial: String,
    pub authority: String,
    pub submitted_at: DateTime<Utc>,
    pub approved: bool,
}

/// BL4671 row 178: open a site with a positive target.
pub fn open_site(name: &str, country: &str, target_subjects: u32) -> Result<TrialSite, IndError> {
    if name.trim().is_empty() || country.trim().is_empty() {
        return Err(IndError::Validation("sites need a name and country".into()));
    }
    if target_subjects == 0 {
        return Err(IndError::Validation(
            "target enrolment must be positive".into(),
        ));
    }
    Ok(TrialSite {
        id: Uuid::new_v4(),
        name: name.trim().to_string(),
        country: country.trim().to_string(),
        enrolled_subjects: 0,
        target_subjects,
    })
}

/// BL4671 row 178: enrol a subject — never beyond the approved target.
pub fn enrol(site: &mut TrialSite) -> Result<u32, IndError> {
    if site.enrolled_subjects >= site.target_subjects {
        return Err(IndError::Validation(
            "site enrolment is at the approved target".into(),
        ));
    }
    site.enrolled_subjects += 1;
    Ok(site.enrolled_subjects)
}

/// BL4671 row 178: file a submission — approval is recorded separately.
pub fn file_submission(trial: &str, authority: &str, at: DateTime<Utc>) -> RegulatorySubmission {
    RegulatorySubmission {
        id: Uuid::new_v4(),
        trial: trial.trim().to_string(),
        authority: authority.trim().to_string(),
        submitted_at: at,
        approved: false,
    }
}

/// BL4671 row 178: approve a submission exactly once.
pub fn approve(submission: &mut RegulatorySubmission) -> Result<(), IndError> {
    if submission.approved {
        return Err(IndError::Validation("submission already approved".into()));
    }
    submission.approved = true;
    Ok(())
}

/// BL4671 row 171/172/173/177/178: tenant map used by the summary helper.
pub type TenantIndex = BTreeMap<Uuid, Vec<String>>;

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn at(y: i32, m: u32, d: u32) -> DateTime<Utc> {
        chrono::TimeZone::with_ymd_and_hms(&Utc, y, m, d, 12, 0, 0).unwrap()
    }

    /// BL4671 row 171: metering consumption and tiered billing.
    #[test]
    fn bl4671_energy_metering_and_billing() {
        let prev = MeterReading {
            meter_id: Uuid::new_v4(),
            reading: dec!(1000),
            at: at(2026, 1, 1),
        };
        let cur = MeterReading {
            meter_id: prev.meter_id,
            reading: dec!(1250),
            at: at(2026, 2, 1),
        };
        let c = bill(&prev, &cur, dec!(0.30), dec!(100)).unwrap();
        assert_eq!(c.consumed, dec!(250));
        assert_eq!(c.amount, dec!(45.00)); // (250-100) * 0.30
                                           // within allowance: nothing billed
        let cur2 = MeterReading {
            meter_id: prev.meter_id,
            reading: dec!(1050),
            at: at(2026, 2, 1),
        };
        let c = bill(&prev, &cur2, dec!(0.30), dec!(100)).unwrap();
        assert_eq!(c.amount, Decimal::ZERO);
        // rollback and cross-meter rejected
        let back = MeterReading {
            meter_id: prev.meter_id,
            reading: dec!(900),
            at: at(2026, 2, 1),
        };
        assert!(bill(&prev, &back, dec!(0.3), dec!(0)).is_err());
        let other = MeterReading {
            meter_id: Uuid::new_v4(),
            reading: dec!(2000),
            at: at(2026, 2, 1),
        };
        assert!(consumption(&prev, &other).is_err());
    }

    /// BL4671 row 172: subscription lifecycle validates msisdn and statuses.
    #[test]
    fn bl4671_comms_subscription_lifecycle() {
        let mut s = create_subscription(Uuid::new_v4(), "+9198765432", "5G unlimited").unwrap();
        assert_eq!(s.msisdn, "9198765432");
        assert_eq!(s.status, CommStatus::Pending);
        activate(&mut s, at(2026, 1, 10)).unwrap();
        assert_eq!(s.status, CommStatus::Active);
        assert!(s.activated_at.is_some());
        activate(&mut s, at(2026, 1, 11)).unwrap(); // idempotent
                                                    // bad msisdn
        assert!(create_subscription(Uuid::new_v4(), "12345", "p").is_err());
        assert!(create_subscription(Uuid::new_v4(), "98765abcdef", "p").is_err());
        assert!(create_subscription(Uuid::new_v4(), "+9198765432", "  ").is_err());
    }

    /// BL4671 row 173: rights validate and exclusivity conflicts are detected.
    #[test]
    fn bl4671_media_rights_exclusivity() {
        let r1 = grant_right(
            "Documentary A",
            "StreamCo",
            vec!["EMEA".into(), "UK".into()],
            true,
            at(2026, 1, 1),
            at(2026, 12, 31),
        )
        .unwrap();
        assert!(right_covers(&r1, "UK", at(2026, 6, 1)).unwrap());
        assert!(!right_covers(&r1, "US", at(2026, 6, 1)).unwrap());
        assert!(!right_covers(&r1, "UK", at(2027, 6, 1)).unwrap());
        // overlapping exclusive in a shared territory conflicts
        let r2 = grant_right(
            "Documentary B",
            "RivalCo",
            vec!["UK".into()],
            false,
            at(2026, 6, 1),
            at(2027, 6, 1),
        )
        .unwrap();
        assert!(exclusive_conflicts(&r1, &r2).unwrap());
        // non-overlapping territory or window does not
        let r3 = grant_right(
            "Documentary C",
            "RivalCo",
            vec!["US".into()],
            false,
            at(2026, 6, 1),
            at(2027, 6, 1),
        )
        .unwrap();
        assert!(!exclusive_conflicts(&r1, &r3).unwrap());
        let r4 = grant_right(
            "Documentary D",
            "RivalCo",
            vec!["UK".into()],
            false,
            at(2027, 2, 1),
            at(2027, 6, 1),
        )
        .unwrap();
        assert!(!exclusive_conflicts(&r1, &r4).unwrap());
        // a non-exclusive right never conflicts
        let nonx = grant_right(
            "T",
            "L",
            vec!["UK".into()],
            false,
            at(2026, 1, 1),
            at(2026, 12, 31),
        )
        .unwrap();
        assert!(!exclusive_conflicts(&nonx, &r2).unwrap());
        // validation
        assert!(grant_right(
            "",
            "L",
            vec!["UK".into()],
            true,
            at(2026, 1, 1),
            at(2026, 2, 1)
        )
        .is_err());
        assert!(grant_right(
            "T",
            "L",
            vec!["  ".into()],
            true,
            at(2026, 1, 1),
            at(2026, 2, 1)
        )
        .is_err());
        assert!(grant_right(
            "T",
            "L",
            vec!["UK".into()],
            true,
            at(2026, 2, 1),
            at(2026, 1, 1)
        )
        .is_err());
        assert!(right_covers(&r1, "", at(2026, 6, 1)).is_err());
    }

    /// BL4671 row 177: vehicle VIN validation and odometer guard.
    #[test]
    fn bl4671_automotive_vehicle_records() {
        let dealer = Uuid::new_v4();
        let mut v = register_vehicle("1HGCM82633A004352", dealer).unwrap();
        assert_eq!(v.vin, "1HGCM82633A004352");
        assert!(v.owner_id.is_none());
        transfer_owner(&mut v, Uuid::new_v4());
        assert!(v.owner_id.is_some());
        record_odometer(&mut v, 15_000).unwrap();
        assert_eq!(
            record_odometer(&mut v, 14_999).unwrap_err().to_string(),
            "validation error: odometer rollback: 14999 < 15000"
        );
        assert_eq!(v.odometer_km, 15_000);
        // bad VINs
        assert!(
            register_vehicle("1HGCM82633A0043", dealer).is_err(),
            "too short"
        );
        assert!(
            register_vehicle("1HGCM82633A0043IO", dealer).is_err(),
            "17 chars but contains I/O"
        );
        assert!(register_vehicle("1HGCM82633A0043!Q", dealer).is_err());
    }

    /// BL4671 row 178: trial sites cap enrolment; submissions approve once.
    #[test]
    fn bl4671_life_sciences_sites_and_submissions() {
        let mut s = open_site("Pune Site 1", "IN", 3).unwrap();
        assert_eq!(enrol(&mut s).unwrap(), 1);
        assert_eq!(enrol(&mut s).unwrap(), 2);
        assert_eq!(enrol(&mut s).unwrap(), 3);
        let err = enrol(&mut s).unwrap_err();
        assert!(matches!(err, IndError::Validation(m) if m.contains("target")));
        assert!(open_site("", "IN", 3).is_err());
        assert!(open_site("X", "IN", 0).is_err());
        let mut sub = file_submission("ONCO-12", "CDSCO", at(2026, 3, 1));
        assert!(!sub.approved);
        approve(&mut sub).unwrap();
        assert!(sub.approved);
        assert!(approve(&mut sub).is_err());
    }
}
