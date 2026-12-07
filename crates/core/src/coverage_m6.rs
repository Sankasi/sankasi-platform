//! BL4686: M6 Platform features — AppExchange-style managed packages (row 146),
//! map views on geolocation fields (row 166) and DevOps pipeline metadata
//! (row 183). Pure decision functions; storage wiring follows the change-set
//! pattern of coverage_m5.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Row 146: AppExchange-style packaging (managed packages)
// ---------------------------------------------------------------------------

/// Lifecycle of a managed package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedPackageStatus {
    /// Built from metadata, not yet published.
    Draft,
    /// Published to the exchange as beta: subscribers install for trials.
    Beta,
    /// Released: subscriber installs count toward the licence ledger.
    Released,
    /// Deprecated: still installed by existing subscribers, no new installs.
    Deprecated,
}

impl ManagedPackageStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Beta => "beta",
            Self::Released => "released",
            Self::Deprecated => "deprecated",
        }
    }

    pub fn can_transition_to(&self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Draft, Self::Beta)
                | (Self::Beta, Self::Released)
                | (Self::Released, Self::Deprecated)
        )
    }
}

/// One metadata component inside a managed package.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageComponent {
    pub component_type: String,
    pub api_name: String,
    /// Serialized metadata of the component.
    pub payload: serde_json::Value,
}

/// A managed package: a versioned bundle of metadata distributed to
/// subscriber tenants. Released versions are upgrade-only (patch numbers
/// never remove components).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedPackage {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Namespace prefix unique across the exchange.
    pub namespace: String,
    pub name: String,
    pub status: ManagedPackageStatus,
    /// Semantic version of this release: (major, minor, patch).
    pub version: (u32, u32, u32),
    pub components: Vec<PackageComponent>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    EmptyName,
    DuplicateComponent(String),
    EmptyComponents,
    InvalidVersionOrder,
}

impl ManagedPackage {
    /// A package is publishable when it has a name, at least one component
    /// and no duplicate component (type, api_name) pairs.
    pub fn validate(&self) -> Result<(), PackageError> {
        if self.name.trim().is_empty() {
            return Err(PackageError::EmptyName);
        }
        if self.components.is_empty() {
            return Err(PackageError::EmptyComponents);
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.components {
            let key = format!("{}::{}", c.component_type, c.api_name);
            if !seen.insert(key.clone()) {
                return Err(PackageError::DuplicateComponent(key));
            }
        }
        Ok(())
    }

    /// A patch or minor release may only keep or add components; removing
    /// one needs a new major version (subscribers depend on the API).
    pub fn validate_upgrade(&self, previous: &ManagedPackage) -> Result<(), PackageError> {
        if self.version <= previous.version {
            return Err(PackageError::InvalidVersionOrder);
        }
        if self.version.0 == previous.version.0 {
            let prev: std::collections::BTreeSet<String> = previous
                .components
                .iter()
                .map(|c| format!("{}::{}", c.component_type, c.api_name))
                .collect();
            let cur: std::collections::BTreeSet<String> = self
                .components
                .iter()
                .map(|c| format!("{}::{}", c.component_type, c.api_name))
                .collect();
            if !prev.is_subset(&cur) {
                return Err(PackageError::InvalidVersionOrder);
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Row 166: Map views (geolocation fields)
// ---------------------------------------------------------------------------

/// A geolocation field value: latitude / longitude in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub latitude: f64,
    pub longitude: f64,
}

impl GeoPoint {
    pub fn validate(&self) -> Result<(), String> {
        if !(-90.0..=90.0).contains(&self.latitude) {
            return Err(format!("latitude {} out of range [-90, 90]", self.latitude));
        }
        if !(-180.0..=180.0).contains(&self.longitude) {
            return Err(format!(
                "longitude {} out of range [-180, 180]",
                self.longitude
            ));
        }
        Ok(())
    }

    /// Great-circle distance in kilometres (haversine).
    pub fn distance_km(&self, other: &GeoPoint) -> f64 {
        let r = 6371.0_f64;
        let (lat1, lat2) = (self.latitude.to_radians(), other.latitude.to_radians());
        let dlat = (other.latitude - self.latitude).to_radians();
        let dlon = (other.longitude - self.longitude).to_radians();
        let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
        2.0 * r * a.sqrt().asin()
    }
}

/// A marker shown on a map view: a record with its position and optional label.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapMarker {
    pub object_name: String,
    pub record_id: Uuid,
    pub position: GeoPoint,
    pub label: String,
}

/// Filter for a map view: only markers inside the bounding box render.
#[derive(Debug, Clone, Copy)]
pub struct MapBoundingBox {
    pub north: f64,
    pub south: f64,
    pub east: f64,
    pub west: f64,
}

impl MapBoundingBox {
    pub fn contains(&self, p: &GeoPoint) -> bool {
        p.latitude <= self.north
            && p.latitude >= self.south
            && p.longitude <= self.east
            && p.longitude >= self.west
    }
}

/// Build the markers a map view draws: validates every position and keeps
/// only markers inside the box. Returns Err on any record with an invalid
/// geolocation field (the pane must not silently draw bad coordinates).
pub fn build_map_markers(
    records: &[(Uuid, String, GeoPoint, String)],
    bbox: &MapBoundingBox,
) -> Result<Vec<MapMarker>, String> {
    let mut out = Vec::new();
    for (id, object, pos, label) in records {
        pos.validate()?;
        if bbox.contains(pos) {
            out.push(MapMarker {
                object_name: object.clone(),
                record_id: *id,
                position: *pos,
                label: label.clone(),
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Row 183: DevOps Center (version control, CI/CD pipeline metadata)
// ---------------------------------------------------------------------------

/// A stage of the CI/CD pipeline for metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStage {
    /// Feature branch commit triggers a build.
    Build,
    /// Automated test gate in a scratch environment.
    Test,
    /// Promotion to the staging org.
    Staging,
    /// Production deploy (change-set style approval gate).
    Production,
}

impl PipelineStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Test => "test",
            Self::Staging => "staging",
            Self::Production => "production",
        }
    }

    /// The next stage in the fixed order; production is terminal.
    pub fn next(self) -> Option<Self> {
        match self {
            Self::Build => Some(Self::Test),
            Self::Test => Some(Self::Staging),
            Self::Staging => Some(Self::Production),
            Self::Production => None,
        }
    }
}

/// Result of one pipeline run for a source commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineRunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl PipelineRunStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

/// Metadata describing a pipeline run over a source commit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineRun {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Source control commit this run builds.
    pub commit_sha: String,
    pub stage: PipelineStage,
    pub status: PipelineRunStatus,
    /// Environment the stage deploys into.
    pub environment: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl PipelineRun {
    pub fn validate_commit(sha: &str) -> Result<(), String> {
        if !(sha.len() == 7 || sha.len() == 40) {
            return Err(format!(
                "commit sha must be 7 or 40 hex chars, got {}",
                sha.len()
            ));
        }
        if !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("commit sha must be hexadecimal".into());
        }
        Ok(())
    }

    /// Promote a succeeded run to the next stage: returns the new run metadata.
    pub fn promote(&self, now: DateTime<Utc>) -> Result<PipelineRun, String> {
        if self.status != PipelineRunStatus::Succeeded {
            return Err(format!(
                "cannot promote a run in state {}",
                self.status.as_str()
            ));
        }
        let next = self
            .stage
            .next()
            .ok_or_else(|| "production is the final stage".to_string())?;
        Ok(PipelineRun {
            id: Uuid::new_v4(),
            tenant_id: self.tenant_id,
            commit_sha: self.commit_sha.clone(),
            stage: next,
            status: PipelineRunStatus::Queued,
            environment: next.as_str().to_string(),
            started_at: now,
            finished_at: None,
        })
    }
}

// ---------------------------------------------------------------------------
// BL4686 tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4686_tests {
    use super::*;

    fn pkg(
        status: ManagedPackageStatus,
        version: (u32, u32, u32),
        comps: Vec<PackageComponent>,
    ) -> ManagedPackage {
        ManagedPackage {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            namespace: "acme".into(),
            name: "Acme Field Kit".into(),
            status,
            version,
            components: comps,
            created_at: Utc::now(),
        }
    }

    fn comp(t: &str, n: &str) -> PackageComponent {
        PackageComponent {
            component_type: t.into(),
            api_name: n.into(),
            payload: serde_json::json!({}),
        }
    }

    // Row 146: managed packages
    #[test]
    fn bl4686_managed_package_publishable_state() {
        let mut p = pkg(
            ManagedPackageStatus::Draft,
            (1, 0, 0),
            vec![comp("object", "acme__issue")],
        );
        assert!(p.validate().is_ok());
        assert!(ManagedPackageStatus::Draft.can_transition_to(ManagedPackageStatus::Beta));
        assert!(ManagedPackageStatus::Beta.can_transition_to(ManagedPackageStatus::Released));
        assert!(!ManagedPackageStatus::Draft.can_transition_to(ManagedPackageStatus::Released));
        p.name = "  ".into();
        assert_eq!(p.validate(), Err(PackageError::EmptyName));
    }

    #[test]
    fn bl4686_managed_package_rejects_duplicate_components() {
        let p = pkg(
            ManagedPackageStatus::Draft,
            (1, 0, 0),
            vec![comp("object", "x"), comp("object", "x")],
        );
        assert_eq!(
            p.validate(),
            Err(PackageError::DuplicateComponent("object::x".into()))
        );
    }

    #[test]
    fn bl4686_managed_package_patch_keeps_components() {
        let v1 = pkg(
            ManagedPackageStatus::Released,
            (1, 0, 0),
            vec![comp("object", "a"), comp("object", "b")],
        );
        let patch = pkg(
            ManagedPackageStatus::Draft,
            (1, 0, 1),
            vec![comp("object", "a"), comp("object", "b"), comp("field", "c")],
        );
        assert!(
            patch.validate_upgrade(&v1).is_ok(),
            "a patch may add but never remove"
        );
        let broken = pkg(
            ManagedPackageStatus::Draft,
            (1, 0, 1),
            vec![comp("object", "a")],
        );
        assert_eq!(
            broken.validate_upgrade(&v1),
            Err(PackageError::InvalidVersionOrder)
        );
        assert_eq!(
            v1.validate_upgrade(&v1),
            Err(PackageError::InvalidVersionOrder),
            "same version is not an upgrade"
        );
    }

    // Row 166: map views
    #[test]
    fn bl4686_geopoint_validation_and_distance() {
        let berlin = GeoPoint {
            latitude: 52.52,
            longitude: 13.405,
        };
        let paris = GeoPoint {
            latitude: 48.857,
            longitude: 2.352,
        };
        assert!(berlin.validate().is_ok());
        assert!(GeoPoint {
            latitude: 91.0,
            longitude: 0.0
        }
        .validate()
        .is_err());
        assert!(GeoPoint {
            latitude: 0.0,
            longitude: -181.0
        }
        .validate()
        .is_err());
        let d = berlin.distance_km(&paris);
        assert!(
            (d - 878.0).abs() < 15.0,
            "Berlin-Paris is about 878 km, got {d}"
        );
    }

    #[test]
    fn bl4686_map_view_filters_to_bounding_box() {
        let bbox = MapBoundingBox {
            north: 55.0,
            south: 45.0,
            east: 15.0,
            west: 0.0,
        };
        let recs = vec![
            (
                Uuid::new_v4(),
                "account".into(),
                GeoPoint {
                    latitude: 52.52,
                    longitude: 13.405,
                },
                "Berlin".into(),
            ),
            (
                Uuid::new_v4(),
                "account".into(),
                GeoPoint {
                    latitude: 35.68,
                    longitude: 139.69,
                },
                "Tokyo".into(),
            ),
        ];
        let markers = build_map_markers(&recs, &bbox).unwrap();
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].label, "Berlin");
    }

    #[test]
    fn bl4686_map_view_rejects_invalid_coordinates() {
        let bbox = MapBoundingBox {
            north: 55.0,
            south: 45.0,
            east: 15.0,
            west: 0.0,
        };
        let recs = vec![(
            Uuid::new_v4(),
            "lead".into(),
            GeoPoint {
                latitude: 200.0,
                longitude: 0.0,
            },
            "bad".into(),
        )];
        assert!(
            build_map_markers(&recs, &bbox).is_err(),
            "the pane never draws records with broken geolocations"
        );
    }

    // Row 183: DevOps pipeline metadata
    #[test]
    fn bl4686_pipeline_stage_order() {
        let mut s = PipelineStage::Build;
        let mut order = vec![s.as_str()];
        while let Some(n) = s.next() {
            order.push(n.as_str());
            s = n;
        }
        assert_eq!(order, vec!["build", "test", "staging", "production"]);
        assert_eq!(PipelineStage::Production.next(), None);
    }

    #[test]
    fn bl4686_pipeline_run_validates_commit_sha() {
        assert!(PipelineRun::validate_commit("b1ad401").is_ok());
        assert!(PipelineRun::validate_commit(&"a".repeat(40)).is_ok());
        assert!(PipelineRun::validate_commit("abc").is_err());
        assert!(PipelineRun::validate_commit("zzzz401").is_err());
    }

    #[test]
    fn bl4686_pipeline_promote_only_from_succeeded() {
        let now = Utc::now();
        let run = PipelineRun {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            commit_sha: "b1ad401".into(),
            stage: PipelineStage::Build,
            status: PipelineRunStatus::Succeeded,
            environment: "build".into(),
            started_at: now,
            finished_at: Some(now),
        };
        let next = run.promote(now).unwrap();
        assert_eq!(next.stage, PipelineStage::Test);
        assert_eq!(next.status, PipelineRunStatus::Queued);
        let mut failed = run.clone();
        failed.status = PipelineRunStatus::Failed;
        assert!(failed.promote(now).is_err());
        let mut prod = run.clone();
        prod.stage = PipelineStage::Production;
        assert!(prod.promote(now).is_err(), "production is terminal");
    }
}
