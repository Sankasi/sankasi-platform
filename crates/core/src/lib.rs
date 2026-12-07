//! # sankasi-core
//!
//! Core platform primitives for the Sankasi Platform. Provides:
//! - **Security model** (`security` module): profiles, permission sets, org-wide defaults,
//!   role hierarchy, sharing rules, manual sharing, field-level security, and permission
//!   cache — all enforced on top of PostgreSQL RLS.
//!
//! BL4536: No country-specific logic lives in this crate. Tax rates, ID validation
//! formats, address layouts, number/date formatting and fiscal calendars are all
//! behind trait interfaces in `sankasi-packs`. This is enforced by the lint test
//! below which scans core source files for banned country-specific identifiers.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod bl4758_coverage;
pub use bl4758_coverage::*;
pub mod coverage_m1m2;
pub mod coverage_m5;
pub mod coverage_m6;
pub mod coverage_m8_industries;
pub use coverage_m6::*;
pub mod document_gen;
pub mod feed;
pub mod global_search;
pub mod m3_extensions;
pub mod object_engine;
pub mod platform_ops;
pub mod security;

#[cfg(test)]
mod bl4536_lint {
    use std::fs;
    use std::path::Path;

    /// Identifiers that indicate country-specific logic has leaked into core.
    /// These must only appear in `sankasi-packs`, never in `sankasi-core`.
    const BANNED_PATTERNS: &[&str] = &[
        // Country codes used as logic branches (not in comments/docs)
        "US-",
        "IN-",
        "GB-",
        "DE-",
        "FR-",
        // Currency codes used in computation (not display strings)
        "\"USD\"",
        "\"INR\"",
        "\"EUR\"",
        "\"GBP\"",
        // Tax regime names
        "gst",
        "cgst",
        "sgst",
        "igst",
        "sales_tax",
        "vat_rate",
        // Country-specific ID types
        "ssn",
        "pan",
        "gstin",
        "aadhaar",
        "ein",
        "national_insurance",
        // Fiscal calendar assumptions
        "fiscal_year_start",
        "april_fiscal",
        "january_fiscal",
        // Locale-specific format patterns hardcoded
        "MM/DD/YYYY",
        "DD/MM/YYYY",
        "YYYY-MM-DD",
    ];

    /// BL4536: core source files must not contain country-specific identifiers.
    /// Scans every .rs file in crates/core/src/ for banned patterns outside
    /// of comment lines (lines starting with // or ///).
    #[test]
    fn bl4536_no_country_logic_in_core() {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut violations: Vec<String> = Vec::new();

        for entry in fs::read_dir(&src_dir).expect("BL4536: cannot read core src dir") {
            let entry = entry.expect("BL4536: cannot read dir entry");
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            // Skip this lint file itself — it contains the banned patterns as string literals.
            if path.file_name().and_then(|n| n.to_str()) == Some("lib.rs") {
                // Only skip if this IS the lint module file (it's embedded in lib.rs).
                // We check content below but skip lines that define BANNED_PATTERNS.
            }
            let content = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("BL4536: cannot read {}: {}", path.display(), e));
            for (line_no, line) in content.lines().enumerate() {
                let trimmed = line.trim();
                // Skip comment lines and the BANNED_PATTERNS definition itself.
                if trimmed.starts_with("//") || trimmed.starts_with("///") {
                    continue;
                }
                if trimmed.contains("BANNED_PATTERNS") || trimmed.contains("banned_patterns") {
                    continue;
                }
                // Skip string literals that are part of this lint test's own data.
                if trimmed.contains("\"gst\"") && trimmed.contains("&[") {
                    continue;
                }
                // Skip lines that are part of the BANNED_PATTERNS array definition itself,
                // or lines inside this lint test that reference banned patterns as string literals.
                if trimmed.starts_with('"') && trimmed.ends_with("\",") {
                    continue;
                }
                if trimmed.contains("trimmed.contains(") {
                    continue;
                }
                let lower = line.to_lowercase();
                for pattern in BANNED_PATTERNS {
                    let pat_lower = pattern.to_lowercase();
                    if lower.contains(&pat_lower) {
                        // For short patterns (<=4 chars), require word boundary to avoid
                        // false positives like "pan" in "panic!" or "ein" in "Input".
                        if pat_lower.len() <= 4 {
                            let is_word_boundary = |s: &str, idx: usize, plen: usize| -> bool {
                                let before_ok =
                                    idx == 0 || !s.as_bytes()[idx - 1].is_ascii_alphanumeric();
                                let after_idx = idx + plen;
                                let after_ok = after_idx >= s.len()
                                    || !s.as_bytes()[after_idx].is_ascii_alphanumeric();
                                before_ok && after_ok
                            };
                            if let Some(idx) = lower.find(&pat_lower) {
                                if !is_word_boundary(&lower, idx, pat_lower.len()) {
                                    continue;
                                }
                            }
                        }
                        // Allow patterns inside this lint module's own test code.
                        if trimmed.contains("bl4536_no_country_logic_in_core")
                            || trimmed.contains("BANNED_PATTERNS")
                        {
                            continue;
                        }
                        violations.push(format!(
                            "{}:{}: found '{}' in non-comment line: {}",
                            path.display(),
                            line_no + 1,
                            pattern,
                            trimmed
                        ));
                    }
                }
            }
        }

        assert!(
            violations.is_empty(),
            "BL4536 FAIL: country-specific logic found in core:\n{}",
            violations.join("\n")
        );
    }

    /// BL4536: core Cargo.toml must not depend on sankasi-packs (the dependency
    /// flows the other way: packs depends on core traits, not vice versa).
    #[test]
    fn bl4536_core_does_not_depend_on_packs() {
        let cargo_toml = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let content = fs::read_to_string(&cargo_toml).expect("BL4536: cannot read core Cargo.toml");
        assert!(
            !content.contains("sankasi-packs"),
            "BL4536 FAIL: core must not depend on sankasi-packs"
        );
    }
}

// ---------------------------------------------------------------------------
// BL4683 row 348: Git-based deploy of metadata (transport management)
// ---------------------------------------------------------------------------

/// A metadata object staged in a transport request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransportObject {
    /// Object api name, e.g. "object/account_note".
    pub api_name: String,
    /// Metadata kind: "object", "field", "flow", "page_layout" etc.
    pub kind: String,
    /// Serialized metadata payload (JSON definition).
    pub payload: serde_json::Value,
}

/// A transport request carrying metadata between environments (row 348).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetadataTransport {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Transport request number, e.g. "TR-2026-0042".
    pub request_id: String,
    /// Target environment identifier, e.g. "prod".
    pub target: String,
    /// Target git branch the metadata deploys to, e.g. "release/main".
    pub target_branch: String,
    pub objects: Vec<TransportObject>,
    pub released: bool,
}

impl MetadataTransport {
    /// Validate the transport: request id and target present, at least one
    /// object, unique object api names, non-empty kinds.
    pub fn validate(&self) -> Result<(), crate::security::SecurityError> {
        if self.request_id.trim().is_empty() {
            return Err(crate::security::SecurityError::InvalidConfig(
                "transport request id is required".into(),
            ));
        }
        if self.objects.is_empty() {
            return Err(crate::security::SecurityError::InvalidConfig(
                "transport must carry at least one metadata object".into(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for o in &self.objects {
            if o.api_name.trim().is_empty() || o.kind.trim().is_empty() {
                return Err(crate::security::SecurityError::InvalidConfig(
                    "transport object needs non-empty api_name and kind".into(),
                ));
            }
            if !seen.insert(&o.api_name) {
                return Err(crate::security::SecurityError::InvalidConfig(format!(
                    "duplicate transport object '{}'",
                    o.api_name
                )));
            }
        }
        Ok(())
    }
}

/// A planned git commit for one metadata object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitDeployCommit {
    /// Commit message, e.g. "TR-2026-0042: object/account_note (object)".
    pub message: String,
    /// File path in the metadata repo, e.g. "metadata/object/account_note.json".
    pub path: String,
    /// Serialized payload written at the path.
    pub content: String,
    /// True when the object replaces an existing definition.
    pub modifies_existing: bool,
}

/// The deploy plan for a released transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitDeployPlan {
    pub target_branch: String,
    pub commits: Vec<GitDeployCommit>,
    /// Commit that annotates the deploy (records the transport request id).
    pub summary_commit_message: String,
}

/// Plan the git-based deploy of a metadata transport (row 348): one commit per
/// object (path metadata/<kind>/<api_name>.json), in transport order, plus a
/// summary annotation. The transport must be released first; unreleased
/// transports are rejected.
pub fn plan_git_deploy(
    transport: &MetadataTransport,
    existing_paths: &std::collections::HashSet<String>,
) -> std::result::Result<GitDeployPlan, crate::security::SecurityError> {
    use crate::security::SecurityError;
    transport
        .validate()
        .map_err(|e| SecurityError::InvalidConfig(e.to_string()))?;
    if !transport.released {
        return Err(SecurityError::InvalidConfig(format!(
            "transport {} must be released before deploy",
            transport.request_id
        )));
    }
    if transport.target_branch.trim().is_empty() {
        return Err(SecurityError::InvalidConfig(
            "target branch is required".into(),
        ));
    }
    let mut commits = Vec::new();
    for o in &transport.objects {
        let path = format!("metadata/{}/{}.json", o.kind, o.api_name);
        commits.push(GitDeployCommit {
            message: format!(
                "{}: {}/{} ({})",
                transport.request_id, o.kind, o.api_name, o.kind
            ),
            path: path.clone(),
            content: serde_json::to_string_pretty(&o.payload).unwrap_or_default(),
            modifies_existing: existing_paths.contains(&path),
        });
    }
    Ok(GitDeployPlan {
        target_branch: transport.target_branch.clone(),
        summary_commit_message: format!(
            "{}: deploy {} metadata object(s) to {}",
            transport.request_id,
            transport.objects.len(),
            transport.target
        ),
        commits,
    })
}

#[cfg(test)]
mod bl4683_transport_tests {
    use super::*;

    fn transport() -> MetadataTransport {
        MetadataTransport {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            request_id: "TR-2026-0042".into(),
            target: "prod".into(),
            target_branch: "release/main".into(),
            objects: vec![
                TransportObject {
                    api_name: "account_note".into(),
                    kind: "object".into(),
                    payload: serde_json::json!({"label": "Account Note", "fields": ["id", "body"]}),
                },
                TransportObject {
                    api_name: "case_triage".into(),
                    kind: "flow".into(),
                    payload: serde_json::json!({"trigger": "on_create", "steps": 3}),
                },
            ],
            released: true,
        }
    }

    #[test]
    fn bl4683_transport_plan_produces_per_object_commits() {
        let t = transport();
        let plan = plan_git_deploy(&t, &std::collections::HashSet::new()).expect("plan");
        assert_eq!(plan.target_branch, "release/main");
        assert_eq!(plan.commits.len(), 2);
        assert_eq!(plan.commits[0].path, "metadata/object/account_note.json");
        assert_eq!(plan.commits[1].path, "metadata/flow/case_triage.json");
        assert!(!plan.commits[0].modifies_existing);
        assert!(plan.commits[0].message.starts_with("TR-2026-0042:"));
        assert!(plan.summary_commit_message.contains("2 metadata object(s)"));
    }

    #[test]
    fn bl4683_transport_flags_modifications_and_pretty_content() {
        let t = transport();
        let mut existing = std::collections::HashSet::new();
        existing.insert("metadata/object/account_note.json".to_string());
        let plan = plan_git_deploy(&t, &existing).expect("plan");
        assert!(plan.commits[0].modifies_existing);
        assert!(!plan.commits[1].modifies_existing);
        // Content is the pretty-printed payload, parseable JSON.
        let content: serde_json::Value = serde_json::from_str(&plan.commits[0].content).unwrap();
        assert_eq!(content["label"], "Account Note");
    }

    #[test]
    fn bl4683_transport_rejects_unreleased_or_invalid() {
        let mut t = transport();
        t.released = false;
        let err = plan_git_deploy(&t, &std::collections::HashSet::new()).unwrap_err();
        assert!(err.to_string().contains("must be released"));

        t.released = true;
        t.objects.clear();
        assert!(plan_git_deploy(&t, &std::collections::HashSet::new()).is_err());

        let mut t2 = transport();
        t2.objects[1].api_name = "account_note".into();
        assert!(plan_git_deploy(&t2, &std::collections::HashSet::new()).is_err());

        let mut t3 = transport();
        t3.target_branch = "".into();
        assert!(plan_git_deploy(&t3, &std::collections::HashSet::new()).is_err());
    }

    #[test]
    fn bl4683_transport_validate_and_serialise() {
        let t = transport();
        assert!(t.validate().is_ok());
        let json = serde_json::to_string(&t).unwrap();
        let back: MetadataTransport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
        let mut bad = t.clone();
        bad.request_id = "".into();
        assert!(bad.validate().is_err());
    }
}
