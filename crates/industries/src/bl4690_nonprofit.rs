// ---------------------------------------------------------------------------
// BL4690: Row #175 — Nonprofit Cloud (donations, grants and programmes)
// Salesforce NPC equivalent: donations recorded against appeals, grants with
// award windows, programmes with funding allocations and remaining balances.
// ---------------------------------------------------------------------------

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Errors from nonprofit operations.
#[derive(Debug, thiserror::Error)]
pub enum NpError {
    #[error("validation error: {0}")]
    Validation(String),
}

/// A donation received against an appeal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Donation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub donor_id: Uuid,
    pub appeal: String,
    pub amount: Decimal,
    pub received_at: DateTime<Utc>,
    /// Allocations: programme id -> amount (must sum to the donation).
    pub allocations: Vec<(Uuid, Decimal)>,
}

/// A grant awarded to the organisation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Grant {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub funder: String,
    pub amount: Decimal,
    pub starts_on: DateTime<Utc>,
    pub ends_on: DateTime<Utc>,
    pub drawn: Decimal,
}

/// A programme that spends donation and grant money.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Programme {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Total funding allocated to the programme.
    pub funded: Decimal,
    /// Amount spent so far.
    pub spent: Decimal,
}

/// BL4690 row 175: record a donation — allocations must sum to the amount.
pub fn record_donation(
    tenant_id: Uuid,
    donor_id: Uuid,
    appeal: &str,
    amount: Decimal,
    received_at: DateTime<Utc>,
    allocations: Vec<(Uuid, Decimal)>,
) -> Result<Donation, NpError> {
    if amount <= Decimal::ZERO {
        return Err(NpError::Validation("a donation must be positive".into()));
    }
    if appeal.trim().is_empty() {
        return Err(NpError::Validation("a donation needs an appeal".into()));
    }
    let allocated = allocations.iter().map(|(_, a)| *a).sum::<Decimal>();
    if allocated != amount {
        return Err(NpError::Validation(format!(
            "allocations sum to {allocated} but the donation is {amount}"
        )));
    }
    if allocations.iter().any(|(_, a)| *a <= Decimal::ZERO) {
        return Err(NpError::Validation("allocations must be positive".into()));
    }
    Ok(Donation {
        id: Uuid::new_v4(),
        tenant_id,
        donor_id,
        appeal: appeal.trim().to_string(),
        amount,
        received_at,
        allocations,
    })
}

/// BL4690 row 175: award a grant with a valid window.
pub fn award_grant(
    tenant_id: Uuid,
    funder: &str,
    amount: Decimal,
    starts_on: DateTime<Utc>,
    ends_on: DateTime<Utc>,
) -> Result<Grant, NpError> {
    if amount <= Decimal::ZERO {
        return Err(NpError::Validation("a grant must be positive".into()));
    }
    if ends_on <= starts_on {
        return Err(NpError::Validation("grant must end after it starts".into()));
    }
    Ok(Grant {
        id: Uuid::new_v4(),
        tenant_id,
        funder: funder.trim().to_string(),
        amount,
        starts_on,
        ends_on,
        drawn: Decimal::ZERO,
    })
}

/// BL4690 row 175: draw on a grant within its window and amount.
pub fn draw_grant(
    grant: &mut Grant,
    amount: Decimal,
    at: DateTime<Utc>,
) -> Result<Decimal, NpError> {
    if amount <= Decimal::ZERO {
        return Err(NpError::Validation("a draw must be positive".into()));
    }
    if at < grant.starts_on || at > grant.ends_on {
        return Err(NpError::Validation(
            "draw is outside the grant window".into(),
        ));
    }
    let remaining = grant.amount - grant.drawn;
    if amount > remaining {
        return Err(NpError::Validation(format!(
            "draw {amount} exceeds remaining {remaining}"
        )));
    }
    grant.drawn += amount;
    Ok(grant.amount - grant.drawn)
}

/// BL4690 row 175: create a programme with funding, and spend against it.
pub fn create_programme(
    tenant_id: Uuid,
    name: &str,
    funded: Decimal,
) -> Result<Programme, NpError> {
    if name.trim().is_empty() {
        return Err(NpError::Validation("a programme needs a name".into()));
    }
    if funded < Decimal::ZERO {
        return Err(NpError::Validation("funding must not be negative".into()));
    }
    Ok(Programme {
        id: Uuid::new_v4(),
        tenant_id,
        name: name.trim().to_string(),
        funded,
        spent: Decimal::ZERO,
    })
}

/// BL4690 row 175: spend on a programme — never beyond its funding.
pub fn spend(programme: &mut Programme, amount: Decimal) -> Result<Decimal, NpError> {
    if amount <= Decimal::ZERO {
        return Err(NpError::Validation("a spend must be positive".into()));
    }
    let remaining = programme.funded - programme.spent;
    if amount > remaining {
        return Err(NpError::Validation(format!(
            "spend {amount} exceeds remaining funding {remaining}"
        )));
    }
    programme.spent += amount;
    Ok(programme.funded - programme.spent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use rust_decimal_macros::dec;

    fn t(y: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y as i32, 6, 15, 12, 0, 0).unwrap()
    }

    /// BL4690 row 175: donations validate amounts and allocation sums.
    #[test]
    fn bl4690_np_donation_allocations_must_sum() {
        let p1 = Uuid::new_v4();
        let p2 = Uuid::new_v4();
        let err = record_donation(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "winter",
            dec!(0),
            t(2026),
            vec![],
        )
        .unwrap_err();
        assert!(matches!(err, NpError::Validation(_)));
        let err = record_donation(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "winter",
            dec!(100),
            t(2026),
            vec![(p1, dec!(60))],
        )
        .unwrap_err();
        assert!(matches!(err, NpError::Validation(m) if m.contains("sum")));
        let err = record_donation(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "winter",
            dec!(100),
            t(2026),
            vec![(p1, dec!(150)), (p2, dec!(-50))],
        )
        .unwrap_err();
        assert!(
            matches!(err, NpError::Validation(_)),
            "negative allocation rejected"
        );
        let d = record_donation(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "winter appeal",
            dec!(100),
            t(2026),
            vec![(p1, dec!(70)), (p2, dec!(30))],
        )
        .unwrap();
        assert_eq!(d.allocations.len(), 2);
        assert_eq!(
            d.allocations.iter().map(|(_, a)| *a).sum::<Decimal>(),
            d.amount
        );
    }

    /// BL4690 row 175: grants draw only within window and amount.
    #[test]
    fn bl4690_np_grant_draw_respects_window_and_cap() {
        let mut g = award_grant(
            Uuid::new_v4(),
            "ACME Foundation",
            dec!(50_000),
            t(2025),
            t(2027),
        )
        .unwrap();
        let r = draw_grant(&mut g, dec!(20_000), t(2026)).unwrap();
        assert_eq!(r, dec!(30_000));
        let err = draw_grant(&mut g, dec!(10_000), t(2024)).unwrap_err();
        assert!(matches!(err, NpError::Validation(m) if m.contains("window")));
        let err = draw_grant(&mut g, dec!(40_000), t(2026)).unwrap_err();
        assert!(matches!(err, NpError::Validation(m) if m.contains("exceeds")));
        let r = draw_grant(&mut g, dec!(30_000), t(2026)).unwrap();
        assert_eq!(r, Decimal::ZERO);
    }

    /// BL4690 row 175: programmes spend only up to their funding.
    #[test]
    fn bl4690_np_programme_spends_within_funding() {
        let mut p = create_programme(Uuid::new_v4(), "clean water", dec!(10_000)).unwrap();
        let r = spend(&mut p, dec!(6_000)).unwrap();
        assert_eq!(r, dec!(4_000));
        let err = spend(&mut p, dec!(5_000)).unwrap_err();
        assert!(matches!(err, NpError::Validation(m) if m.contains("funding")));
        let err = create_programme(Uuid::new_v4(), "  ", dec!(100)).unwrap_err();
        assert!(matches!(err, NpError::Validation(_)));
    }
}
