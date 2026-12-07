//! BL4694: M8/M9 Industries Cloud extensions — energy & utilities metering and billing (row 171), communications subscriptions and activations (row 172), media advertising and content rights (row 173), automotive vehicle/dealer/owner (row 177) and life sciences clinical and regulatory (row 178).

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 171: Energy & Utilities Cloud (metering, billing)
// ---------------------------------------------------------------------------

/// A utility meter installed at a service point.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UtilityMeter {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub service_point: String,
    pub commodity: MeterCommodity,
    /// Register reading in commodity units (kWh, m3, ...).
    pub last_reading: Decimal,
    pub last_read_at: chrono::NaiveDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterCommodity {
    Electricity,
    Gas,
    Water,
}

/// One usage charge line on a utility bill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeterCharge {
    pub description: String,
    pub quantity: Decimal,
    pub unit_rate: Decimal,
}

impl MeterCharge {
    pub fn amount(&self) -> Decimal {
        self.quantity * self.unit_rate
    }
}

/// Errors raised while metering or billing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeteringError {
    ReadingReversed,
    EmptyTariff,
}

impl UtilityMeter {
    /// Record a new register reading; readings must move forward.
    pub fn record_reading(
        &mut self,
        reading: Decimal,
        at: chrono::NaiveDateTime,
    ) -> Result<Decimal, MeteringError> {
        if reading < self.last_reading {
            return Err(MeteringError::ReadingReversed);
        }
        let consumed = reading - self.last_reading;
        self.last_reading = reading;
        self.last_read_at = at;
        Ok(consumed)
    }
}

/// Bill a metered consumption against tiered tariffs. Each tariff applies to
/// the consumption inside its tier band; the last band is the overflow rate.
pub fn bill_metered_usage(
    consumed: Decimal,
    tariff_tiers: &[(Decimal, Decimal)],
) -> Result<Decimal, MeteringError> {
    if tariff_tiers.is_empty() {
        return Err(MeteringError::EmptyTariff);
    }
    let mut remaining = consumed;
    let mut total = Decimal::ZERO;
    for (band, rate) in tariff_tiers {
        if *band <= Decimal::ZERO {
            return Err(MeteringError::EmptyTariff);
        }
        let used = remaining.min(*band);
        total += used * rate;
        remaining -= used;
        if remaining <= Decimal::ZERO {
            break;
        }
    }
    if remaining > Decimal::ZERO {
        let (_, overflow_rate) = tariff_tiers.last().expect("non-empty checked above");
        total += remaining * overflow_rate;
    }
    Ok(total)
}

// ---------------------------------------------------------------------------
// Row 172: Communications Cloud (subscriptions, activations)
// ---------------------------------------------------------------------------

/// A telecom subscription: a plan activated on a phone/line number.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelecomSubscription {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub msisdn: String,
    pub plan: String,
    pub status: TelecomStatus,
    pub activated_at: Option<chrono::NaiveDateTime>,
    pub monthly_fee: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelecomStatus {
    Pending,
    Active,
    Suspended,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelecomError {
    InvalidMsisdn,
    NotPending,
    NotCancellable,
}

impl TelecomSubscription {
    /// Activate a pending subscription. E.164-ish sanity check on the MSISDN.
    pub fn activate(&mut self, at: chrono::NaiveDateTime) -> Result<(), TelecomError> {
        if !self.msisdn.starts_with('+') || self.msisdn.len() < 8 {
            return Err(TelecomError::InvalidMsisdn);
        }
        if self.status != TelecomStatus::Pending {
            return Err(TelecomError::NotPending);
        }
        self.status = TelecomStatus::Active;
        self.activated_at = Some(at);
        Ok(())
    }

    /// Suspend an active subscription (non-payment, etc.).
    pub fn suspend(&mut self) -> Result<(), TelecomError> {
        if self.status != TelecomStatus::Active {
            return Err(TelecomError::NotCancellable);
        }
        self.status = TelecomStatus::Suspended;
        Ok(())
    }

    /// Cancel a pending or suspended subscription; active lines must be
    /// suspended first.
    pub fn cancel(&mut self) -> Result<(), TelecomError> {
        match self.status {
            TelecomStatus::Pending | TelecomStatus::Suspended => {
                self.status = TelecomStatus::Cancelled;
                Ok(())
            }
            _ => Err(TelecomError::NotCancellable),
        }
    }
}

// ---------------------------------------------------------------------------
// Row 173: Media Cloud (advertising, content rights)
// ---------------------------------------------------------------------------

/// An advertising campaign booked against inventory (impressions).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdCampaign {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub advertiser: String,
    /// Total impressions booked.
    pub booked_impressions: u64,
    /// Impressions delivered so far.
    pub delivered_impressions: u64,
    pub cpm: Decimal,
    pub status: AdStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdStatus {
    Draft,
    Running,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdError {
    Overdelivery,
    NotRunning,
}

impl AdCampaign {
    /// Deliver impressions against the booking; cannot exceed the booked
    /// quantity.
    pub fn deliver(&mut self, impressions: u64) -> Result<u64, AdError> {
        if self.status != AdStatus::Running {
            return Err(AdError::NotRunning);
        }
        if self.delivered_impressions + impressions > self.booked_impressions {
            return Err(AdError::Overdelivery);
        }
        self.delivered_impressions += impressions;
        if self.delivered_impressions == self.booked_impressions {
            self.status = AdStatus::Completed;
        }
        Ok(self.delivered_impressions)
    }

    /// Revenue earned so far: delivered impressions at the booked CPM
    /// (cost per mille — price per thousand impressions).
    pub fn revenue_to_date(&self) -> Decimal {
        Decimal::from(self.delivered_impressions) * self.cpm / Decimal::from(1000)
    }
}

/// A content right licensed from a rights holder: a window in which the
/// licensee may exploit a piece of content in a territory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentRight {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub title: String,
    pub licensee: String,
    pub territory: String,
    pub window_start: chrono::NaiveDate,
    pub window_end: chrono::NaiveDate,
    pub exclusive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RightsError {
    InvertedWindow,
    ConflictsExisting,
}

impl ContentRight {
    /// Validate the license window dates.
    pub fn validate(&self) -> Result<(), RightsError> {
        if self.window_end < self.window_start {
            return Err(RightsError::InvertedWindow);
        }
        Ok(())
    }

    /// Two rights conflict when they are both exclusive, cover the same
    /// title in the same territory and their windows overlap.
    pub fn conflicts_with(&self, other: &ContentRight) -> bool {
        self.title == other.title
            && self.territory == other.territory
            && self.exclusive
            && other.exclusive
            && self.window_start <= other.window_end
            && other.window_start <= self.window_end
    }
}

// ---------------------------------------------------------------------------
// Row 177: Automotive Cloud (vehicle, dealer, owner)
// ---------------------------------------------------------------------------

/// A vehicle registered in the automotive cloud.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub vin: String,
    pub make: String,
    pub model: String,
    pub model_year: u16,
    /// Current odometer reading in kilometres.
    pub odometer_km: u32,
    pub owner_id: Option<Uuid>,
    pub dealer_id: Option<Uuid>,
}

/// A dealer selling and servicing vehicles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dealer {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub region: String,
}

/// A vehicle owner (customer).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleOwner {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomotiveError {
    InvalidVin,
    NotDealerStock,
}

impl Vehicle {
    /// VIN sanity: 17 alphanumeric characters, no I/O/Q (ISO 3779).
    pub fn validate_vin(vin: &str) -> bool {
        vin.len() == 17
            && vin
                .chars()
                .all(|c| c.is_ascii_alphanumeric() && !matches!(c, 'I' | 'O' | 'Q'))
    }

    /// Transfer the vehicle from dealer stock to a customer owner. The
    /// vehicle must currently sit in dealer stock.
    pub fn sell_to_owner(
        &mut self,
        owner: &VehicleOwner,
        dealer: &Dealer,
    ) -> Result<(), AutomotiveError> {
        if !Self::validate_vin(&self.vin) {
            return Err(AutomotiveError::InvalidVin);
        }
        if self.dealer_id != Some(dealer.id) {
            return Err(AutomotiveError::NotDealerStock);
        }
        self.owner_id = Some(owner.id);
        self.dealer_id = None;
        Ok(())
    }

    /// Record driven kilometres; the odometer only moves forward.
    pub fn add_kilometres(&mut self, km: u32) {
        self.odometer_km = self.odometer_km.saturating_add(km);
    }
}

// ---------------------------------------------------------------------------
// Row 178: Life Sciences Cloud (clinical, regulatory)
// ---------------------------------------------------------------------------

/// A clinical trial.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClinicalTrial {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub protocol_number: String,
    pub phase: TrialPhase,
    pub sites: Vec<String>,
    pub enrolled_subjects: u32,
    pub target_enrolment: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialPhase {
    Phase1,
    Phase2,
    Phase3,
    Phase4,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClinicalError {
    EnrolmentComplete,
    NoSites,
    MissingSubmissionFields,
}

impl ClinicalTrial {
    /// Enrol a subject; enrolment stops at the target.
    pub fn enrol_subject(&mut self) -> Result<u32, ClinicalError> {
        if self.sites.is_empty() {
            return Err(ClinicalError::NoSites);
        }
        if self.enrolled_subjects >= self.target_enrolment {
            return Err(ClinicalError::EnrolmentComplete);
        }
        self.enrolled_subjects += 1;
        Ok(self.enrolled_subjects)
    }

    /// Enrolment progress as a fraction of target.
    pub fn enrolment_progress(&self) -> Decimal {
        if self.target_enrolment == 0 {
            return Decimal::ZERO;
        }
        Decimal::from(self.enrolled_subjects) / Decimal::from(self.target_enrolment)
    }
}

/// A regulatory submission for a product/trial dossier.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegulatorySubmission {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub authority: String,
    pub submission_type: String,
    pub dossier_reference: String,
    pub status: SubmissionStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionStatus {
    Draft,
    Submitted,
    Approved,
    Rejected,
}

impl RegulatorySubmission {
    /// Validate before submission: an authority, a submission type and a
    /// dossier reference are all required.
    pub fn validate_for_submission(&self) -> Result<(), ClinicalError> {
        if self.authority.trim().is_empty()
            || self.submission_type.trim().is_empty()
            || self.dossier_reference.trim().is_empty()
        {
            return Err(ClinicalError::MissingSubmissionFields);
        }
        Ok(())
    }
}

#[cfg(test)]
mod bl4694_tests {
    use super::*;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    fn tenant() -> Uuid {
        Uuid::new_v4()
    }

    fn d(y: i32, m: u32, day: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    // Row 171: metering & billing

    #[test]
    fn bl4694_meter_reading_advances_and_bills_tiered_tariff() {
        let mut meter = UtilityMeter {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            service_point: "sp-1".into(),
            commodity: MeterCommodity::Electricity,
            last_reading: Decimal::from(1000),
            last_read_at: chrono::NaiveDate::from_ymd_opt(2026, 11, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        };
        let consumed = meter
            .record_reading(
                Decimal::from(1250),
                chrono::NaiveDate::from_ymd_opt(2026, 12, 1)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(consumed, Decimal::from(250));
        assert_eq!(meter.last_reading, Decimal::from(1250));

        // Tiered billing: first 100 units at 0.20, next 100 at 0.35,
        // remainder (50) at the overflow 0.50.
        let tiers = vec![
            (Decimal::from(100), Decimal::from_str("0.20").unwrap()),
            (Decimal::from(100), Decimal::from_str("0.35").unwrap()),
            (Decimal::from(100), Decimal::from_str("0.50").unwrap()),
        ];
        let bill = bill_metered_usage(consumed, &tiers).unwrap();
        assert_eq!(bill, Decimal::from_str("80.00").unwrap());

        assert_eq!(
            meter.record_reading(Decimal::from(1000), meter.last_read_at),
            Err(MeteringError::ReadingReversed)
        );
        assert_eq!(
            bill_metered_usage(consumed, &[]),
            Err(MeteringError::EmptyTariff)
        );
    }

    // Row 172: subscriptions & activations

    #[test]
    fn bl4694_subscription_lifecycle_pending_to_cancelled() {
        let mut sub = TelecomSubscription {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            msisdn: "+15551234567".into(),
            plan: "unlimited-data".into(),
            status: TelecomStatus::Pending,
            activated_at: None,
            monthly_fee: Decimal::from_str("49.99").unwrap(),
        };
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 6)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap();
        sub.activate(at).unwrap();
        assert_eq!(sub.status, TelecomStatus::Active);
        assert_eq!(sub.activated_at, Some(at));

        sub.suspend().unwrap();
        assert_eq!(sub.status, TelecomStatus::Suspended);
        sub.cancel().unwrap();
        assert_eq!(sub.status, TelecomStatus::Cancelled);

        // lifecycle guards
        let mut bad = TelecomSubscription {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            msisdn: "not-a-number".into(),
            plan: "p".into(),
            status: TelecomStatus::Pending,
            activated_at: None,
            monthly_fee: Decimal::ZERO,
        };
        assert_eq!(bad.activate(at), Err(TelecomError::InvalidMsisdn));
        let mut running = TelecomSubscription {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            msisdn: "+15550001111".into(),
            plan: "p".into(),
            status: TelecomStatus::Active,
            activated_at: None,
            monthly_fee: Decimal::ZERO,
        };
        assert_eq!(running.activate(at), Err(TelecomError::NotPending));
        assert_eq!(running.cancel(), Err(TelecomError::NotCancellable));
    }

    // Row 173: advertising & content rights

    #[test]
    fn bl4694_campaign_delivery_and_rights_conflict() {
        let mut ad = AdCampaign {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: "winter-launch".into(),
            advertiser: "acme".into(),
            booked_impressions: 100_000,
            delivered_impressions: 0,
            cpm: Decimal::from_str("12.50").unwrap(),
            status: AdStatus::Running,
        };
        ad.deliver(60_000).unwrap();
        ad.deliver(40_000).unwrap();
        assert_eq!(ad.status, AdStatus::Completed);
        assert_eq!(ad.revenue_to_date(), Decimal::from_str("1250.00").unwrap());
        assert_eq!(ad.deliver(1), Err(AdError::NotRunning));

        let mut over = AdCampaign {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: "n".into(),
            advertiser: "a".into(),
            booked_impressions: 10,
            delivered_impressions: 0,
            cpm: Decimal::ONE,
            status: AdStatus::Running,
        };
        assert_eq!(over.deliver(11), Err(AdError::Overdelivery));

        let r1 = ContentRight {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            title: "series-a".into(),
            licensee: "streamco".into(),
            territory: "EU".into(),
            window_start: d(2026, 1, 1),
            window_end: d(2026, 12, 31),
            exclusive: true,
        };
        let r2 = ContentRight {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            title: "series-a".into(),
            licensee: "rivalco".into(),
            territory: "EU".into(),
            window_start: d(2026, 6, 1),
            window_end: d(2027, 6, 1),
            exclusive: true,
        };
        let r3 = ContentRight {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            title: "series-a".into(),
            licensee: "other".into(),
            territory: "US".into(),
            window_start: d(2026, 1, 1),
            window_end: d(2026, 12, 31),
            exclusive: true,
        };
        assert!(r1.validate().is_ok());
        assert!(r1.conflicts_with(&r2));
        assert!(!r1.conflicts_with(&r3));
    }

    // Row 177: vehicle / dealer / owner

    #[test]
    fn bl4694_vehicle_sale_from_dealer_to_owner() {
        let dealer = Dealer {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: "north motors".into(),
            region: "emea".into(),
        };
        let owner = VehicleOwner {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            name: "j. doe".into(),
            email: "j@example.com".into(),
        };
        let mut vehicle = Vehicle {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            vin: "1HGCM82633A004352".into(),
            make: "honda".into(),
            model: "accord".into(),
            model_year: 2023,
            odometer_km: 150,
            owner_id: None,
            dealer_id: Some(dealer.id),
        };
        assert!(Vehicle::validate_vin(&vehicle.vin));
        vehicle.sell_to_owner(&owner, &dealer).unwrap();
        assert_eq!(vehicle.owner_id, Some(owner.id));
        assert_eq!(vehicle.dealer_id, None);
        vehicle.add_kilometres(350);
        assert_eq!(vehicle.odometer_km, 500);

        // wrong dealer stock and bad VIN rejected
        let mut stock = Vehicle {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            vin: "1HGCM82633A004352".into(),
            make: "m".into(),
            model: "x".into(),
            model_year: 2024,
            odometer_km: 0,
            owner_id: None,
            dealer_id: None,
        };
        assert_eq!(
            stock.sell_to_owner(&owner, &dealer),
            Err(AutomotiveError::NotDealerStock)
        );
        assert!(!Vehicle::validate_vin(
            "IOQ12345678901234".to_string().as_str()
        ));
        assert!(!Vehicle::validate_vin("short"));
    }

    // Row 178: clinical & regulatory

    #[test]
    fn bl4694_trial_enrolment_and_submission_validation() {
        let mut trial = ClinicalTrial {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            protocol_number: "PROT-001".into(),
            phase: TrialPhase::Phase3,
            sites: vec!["site-1".into(), "site-2".into()],
            enrolled_subjects: 0,
            target_enrolment: 2,
        };
        assert_eq!(trial.enrol_subject().unwrap(), 1);
        assert_eq!(trial.enrol_subject().unwrap(), 2);
        assert_eq!(trial.enrol_subject(), Err(ClinicalError::EnrolmentComplete));
        assert_eq!(trial.enrolment_progress(), Decimal::ONE);

        let mut no_sites = ClinicalTrial {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            protocol_number: "P".into(),
            phase: TrialPhase::Phase1,
            sites: vec![],
            enrolled_subjects: 0,
            target_enrolment: 1,
        };
        assert_eq!(no_sites.enrol_subject(), Err(ClinicalError::NoSites));

        let sub = RegulatorySubmission {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            authority: "EMA".into(),
            submission_type: "CTA".into(),
            dossier_reference: "DOS-2026-001".into(),
            status: SubmissionStatus::Draft,
        };
        assert!(sub.validate_for_submission().is_ok());
        let incomplete = RegulatorySubmission {
            id: Uuid::new_v4(),
            tenant_id: tenant(),
            authority: "".into(),
            submission_type: "CTA".into(),
            dossier_reference: "D".into(),
            status: SubmissionStatus::Draft,
        };
        assert_eq!(
            incomplete.validate_for_submission(),
            Err(ClinicalError::MissingSubmissionFields)
        );
    }
}
