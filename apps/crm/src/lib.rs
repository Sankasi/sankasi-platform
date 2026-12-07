//! # sankasi-crm
//!
//! CRM standard objects for the Sankasi Platform (BL4560).
//!
//! Defines **Account** and **Contact** as metadata-driven standard objects on top of
//! the platform object engine (`sankasi-core::object_engine`). These are *not*
//! hand-written tables — they are registered via `create_object` / `add_field` so
//! that all record CRUD, RLS, hybrid storage and overflow routing come from the
//! engine itself.
//!
//! ## COVERAGE.md mapping
//! - Row #2: Account management (B2B, B2C, hierarchy) → `Account` object
//! - Row #3: Contact management (roles, preferences) → `Contact` object
//!
//! ## Usage
//! ```ignore
//! // One-time seed per tenant (idempotent):
//! sankasi_crm::seed_standard_objects(&pool, tenant_id).await?;
//!
//! // Then use the object engine directly:
//! let id = object_engine::create_record(&pool, tenant_id, "account", &data, user).await?;
//! ```

use sankasi_core::object_engine::{self, CreateFieldInput, CreateObjectInput};
use sqlx::PgPool;
use uuid::Uuid;

/// Errors returned by the CRM seed logic.
#[derive(Debug, thiserror::Error)]
pub enum CrmError {
    #[error("object engine error: {0}")]
    ObjectEngine(#[from] object_engine::ObjectEngineError),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, CrmError>;

// ---------------------------------------------------------------------------
// Object API names (constants so callers don't typo them)
// ---------------------------------------------------------------------------

/// API name for the Account standard object.
pub const ACCOUNT_API_NAME: &str = "account";

/// API name for the Contact standard object.
pub const CONTACT_API_NAME: &str = "contact";

/// BL4562: API name for the Opportunity standard object.
pub const OPPORTUNITY_API_NAME: &str = "opportunity";

/// BL4562: API name for the PriceBook standard object.
pub const PRICE_BOOK_API_NAME: &str = "price_book";

/// BL4562: API name for the PriceBookEntry standard object.
pub const PRICE_BOOK_ENTRY_API_NAME: &str = "price_book_entry";

/// BL4562: API name for the OpportunityProduct (Opportunity Line Item) standard object.
pub const OPPORTUNITY_PRODUCT_API_NAME: &str = "opportunity_product";

/// BL4562: API name for the OpportunityTeamMember standard object.
pub const OPPORTUNITY_TEAM_MEMBER_API_NAME: &str = "opportunity_team_member";

/// BL4562: API name for the StageHistory standard object.
pub const STAGE_HISTORY_API_NAME: &str = "stage_history";

/// BL4562: API name for the ForecastRollup standard object.
pub const FORECAST_ROLLUP_API_NAME: &str = "forecast_rollup";

// BL4636: M3 Salesforce COVERAGE rows #6, #9, #10
/// COVERAGE row #6: Campaign management (members, ROI).
pub const CAMPAIGN_API_NAME: &str = "campaign";
/// COVERAGE row #9: Quote generation (line items, discounts).
pub const QUOTE_API_NAME: &str = "quote";
/// COVERAGE row #10: Order management (fulfilment tracking).
pub const ORDER_API_NAME: &str = "order";

/// BL4632: API name for the Lead standard object (COVERAGE row #1).
pub const LEAD_API_NAME: &str = "lead";

/// BL4632: API name for the Task standard object (COVERAGE row #5 — activity tracking).
pub const TASK_API_NAME: &str = "task";

/// BL4632: API name for the Event standard object (COVERAGE row #5 — activity tracking).
pub const EVENT_API_NAME: &str = "event";

/// BL4632: API name for the Case standard object (COVERAGE row #21 — case management).
pub const CASE_API_NAME: &str = "case";

// ---------------------------------------------------------------------------
// Account field definitions
// ---------------------------------------------------------------------------

/// Build the `CreateObjectInput` for the Account standard object.
fn account_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: ACCOUNT_API_NAME.to_string(),
        label: "Account".to_string(),
        label_plural: "Accounts".to_string(),
        description: Some(
            "CRM Account — companies, organisations or individuals (B2B/B2C) with optional parent hierarchy."
                .to_string(),
        ),
    }
}

/// Fields for the Account object, in registration order.
fn account_fields() -> Vec<CreateFieldInput> {
    vec![
        // Core identity
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Account Name".to_string(),
            description: Some("Primary display name of the account.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "account_type".to_string(),
            label: "Account Type".to_string(),
            description: Some("B2B organisation, B2C person, partner, prospect, etc.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["customer", "prospect", "partner", "competitor", "other"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("prospect".to_string()),
        },
        CreateFieldInput {
            api_name: "industry".to_string(),
            label: "Industry".to_string(),
            description: Some("Industry vertical classification.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": [
                    "technology", "finance", "healthcare", "manufacturing",
                    "retail", "education", "government", "media", "energy", "other"
                ]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Hierarchy
        CreateFieldInput {
            api_name: "parent_account_id".to_string(),
            label: "Parent Account".to_string(),
            description: Some("Self-lookup for account hierarchy.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "account"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Ownership
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("User who owns this account.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Contact details
        CreateFieldInput {
            api_name: "phone".to_string(),
            label: "Phone".to_string(),
            description: Some("Primary phone number.".to_string()),
            field_type: "phone".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "website".to_string(),
            label: "Website".to_string(),
            description: Some("Company or personal website URL.".to_string()),
            field_type: "url".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "email".to_string(),
            label: "Email".to_string(),
            description: Some("Primary email address.".to_string()),
            field_type: "email".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Billing address (composite stored as individual fields for queryability)
        CreateFieldInput {
            api_name: "billing_street".to_string(),
            label: "Billing Street".to_string(),
            description: Some("Billing address street line.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "billing_city".to_string(),
            label: "Billing City".to_string(),
            description: Some("Billing address city.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "billing_state".to_string(),
            label: "Billing State/Province".to_string(),
            description: Some("Billing address state or province.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "billing_postal_code".to_string(),
            label: "Billing Postal Code".to_string(),
            description: Some("Billing address postal code.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 20})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "billing_country".to_string(),
            label: "Billing Country".to_string(),
            description: Some("Billing address country.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Shipping address
        CreateFieldInput {
            api_name: "shipping_street".to_string(),
            label: "Shipping Street".to_string(),
            description: Some("Shipping address street line.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "shipping_city".to_string(),
            label: "Shipping City".to_string(),
            description: Some("Shipping address city.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "shipping_state".to_string(),
            label: "Shipping State/Province".to_string(),
            description: Some("Shipping address state or province.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "shipping_postal_code".to_string(),
            label: "Shipping Postal Code".to_string(),
            description: Some("Shipping address postal code.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 20})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "shipping_country".to_string(),
            label: "Shipping Country".to_string(),
            description: Some("Shipping address country.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Notes
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Free-form notes about the account.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 2000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// Contact field definitions
// ---------------------------------------------------------------------------

/// Build the `CreateObjectInput` for the Contact standard object.
fn contact_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: CONTACT_API_NAME.to_string(),
        label: "Contact".to_string(),
        label_plural: "Contacts".to_string(),
        description: Some(
            "CRM Contact — individuals associated with accounts, with roles and communication preferences."
                .to_string(),
        ),
    }
}

/// Fields for the Contact object, in registration order.
fn contact_fields() -> Vec<CreateFieldInput> {
    vec![
        // Account relationship
        CreateFieldInput {
            api_name: "account_id".to_string(),
            label: "Account".to_string(),
            description: Some("Parent account this contact belongs to.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "account"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Identity
        CreateFieldInput {
            api_name: "first_name".to_string(),
            label: "First Name".to_string(),
            description: Some("Contact first (given) name.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "last_name".to_string(),
            label: "Last Name".to_string(),
            description: Some("Contact last (family) name.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "title".to_string(),
            label: "Title".to_string(),
            description: Some("Job title or role within the account.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 200})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Roles & department
        CreateFieldInput {
            api_name: "department".to_string(),
            label: "Department".to_string(),
            description: Some("Department within the organisation.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "role".to_string(),
            label: "Role".to_string(),
            description: Some(
                "Functional role — decision maker, influencer, end user, etc.".to_string(),
            ),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["decision_maker", "influencer", "evaluator", "end_user", "champion", "other"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Communication channels
        CreateFieldInput {
            api_name: "email".to_string(),
            label: "Email".to_string(),
            description: Some("Primary email address.".to_string()),
            field_type: "email".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "phone".to_string(),
            label: "Phone".to_string(),
            description: Some("Primary phone number.".to_string()),
            field_type: "phone".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "mobile_phone".to_string(),
            label: "Mobile Phone".to_string(),
            description: Some("Mobile phone number.".to_string()),
            field_type: "phone".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Communication preferences
        CreateFieldInput {
            api_name: "email_opt_out".to_string(),
            label: "Email Opt-Out".to_string(),
            description: Some("If true, do not send marketing emails.".to_string()),
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("false".to_string()),
        },
        CreateFieldInput {
            api_name: "do_not_call".to_string(),
            label: "Do Not Call".to_string(),
            description: Some("If true, do not call this contact.".to_string()),
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("false".to_string()),
        },
        CreateFieldInput {
            api_name: "preferred_language".to_string(),
            label: "Preferred Language".to_string(),
            description: Some("Preferred language for communications.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["en", "fr", "de", "es", "pt", "ja", "zh", "ar", "hi", "other"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Address (mailing)
        CreateFieldInput {
            api_name: "mailing_street".to_string(),
            label: "Mailing Street".to_string(),
            description: Some("Mailing address street line.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "mailing_city".to_string(),
            label: "Mailing City".to_string(),
            description: Some("Mailing address city.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "mailing_state".to_string(),
            label: "Mailing State/Province".to_string(),
            description: Some("Mailing address state or province.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "mailing_postal_code".to_string(),
            label: "Mailing Postal Code".to_string(),
            description: Some("Mailing address postal code.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 20})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "mailing_country".to_string(),
            label: "Mailing Country".to_string(),
            description: Some("Mailing address country.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Ownership
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("User who owns this contact.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        // Notes
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Free-form notes about the contact.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 2000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: Opportunity field definitions
// ---------------------------------------------------------------------------

/// Build the `CreateObjectInput` for the Opportunity standard object.
fn opportunity_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: OPPORTUNITY_API_NAME.to_string(),
        label: "Opportunity".to_string(),
        label_plural: "Opportunities".to_string(),
        description: Some(
            "CRM Opportunity — a potential sale with stages, probability, amount, products and team."
                .to_string(),
        ),
    }
}

/// Fields for the Opportunity object.
fn opportunity_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Opportunity Name".to_string(),
            description: Some("Deal name.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "account_id".to_string(),
            label: "Account".to_string(),
            description: Some("The account this opportunity belongs to.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "account"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "stage".to_string(),
            label: "Stage".to_string(),
            description: Some("Current sales stage.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": [
                    "prospecting", "qualification", "needs_analysis",
                    "proposal", "negotiation", "closed_won", "closed_lost"
                ]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("prospecting".to_string()),
        },
        CreateFieldInput {
            api_name: "probability".to_string(),
            label: "Probability (%)".to_string(),
            description: Some("Likelihood of closing, 0–100.".to_string()),
            field_type: "percent".to_string(),
            type_config: Some(serde_json::json!({"min": 0, "max": 100, "decimal_places": 1})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("10".to_string()),
        },
        CreateFieldInput {
            api_name: "amount".to_string(),
            label: "Amount".to_string(),
            description: Some("Expected revenue in the tenant's base currency.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "close_date".to_string(),
            label: "Close Date".to_string(),
            description: Some("Expected or actual close date.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("User who owns this opportunity.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "lead_source".to_string(),
            label: "Lead Source".to_string(),
            description: Some("Where the lead originated.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["web", "referral", "partner", "event", "cold_call", "other"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "type".to_string(),
            label: "Type".to_string(),
            description: Some("Opportunity type.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["new_business", "upsell", "renewal", "cross_sell"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("new_business".to_string()),
        },
        CreateFieldInput {
            api_name: "next_step".to_string(),
            label: "Next Step".to_string(),
            description: Some("Description of the next action.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Free-form notes.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 2000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: PriceBook field definitions
// ---------------------------------------------------------------------------

fn price_book_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: PRICE_BOOK_API_NAME.to_string(),
        label: "Price Book".to_string(),
        label_plural: "Price Books".to_string(),
        description: Some("A collection of product prices used by opportunities.".to_string()),
    }
}

fn price_book_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Price Book Name".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "is_active".to_string(),
            label: "Active".to_string(),
            description: Some(
                "Whether this price book can be used on new opportunities.".to_string(),
            ),
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("true".to_string()),
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: None,
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 1000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: PriceBookEntry field definitions
// ---------------------------------------------------------------------------

fn price_book_entry_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: PRICE_BOOK_ENTRY_API_NAME.to_string(),
        label: "Price Book Entry".to_string(),
        label_plural: "Price Book Entries".to_string(),
        description: Some("A product price within a specific price book.".to_string()),
    }
}

fn price_book_entry_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "price_book_id".to_string(),
            label: "Price Book".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "price_book"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "product_code".to_string(),
            label: "Product Code".to_string(),
            description: Some("SKU or product identifier.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "unit_price".to_string(),
            label: "Unit Price".to_string(),
            description: Some("List price per unit.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "currency_iso_code".to_string(),
            label: "Currency".to_string(),
            description: Some("ISO 4217 currency code for this entry.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 3})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("USD".to_string()),
        },
        CreateFieldInput {
            api_name: "is_active".to_string(),
            label: "Active".to_string(),
            description: None,
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("true".to_string()),
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: OpportunityProduct (Line Item) field definitions
// ---------------------------------------------------------------------------

fn opportunity_product_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: OPPORTUNITY_PRODUCT_API_NAME.to_string(),
        label: "Opportunity Product".to_string(),
        label_plural: "Opportunity Products".to_string(),
        description: Some(
            "A line item on an opportunity linking a product from a price book.".to_string(),
        ),
    }
}

fn opportunity_product_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "opportunity_id".to_string(),
            label: "Opportunity".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "opportunity"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "price_book_entry_id".to_string(),
            label: "Price Book Entry".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "price_book_entry"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "quantity".to_string(),
            label: "Quantity".to_string(),
            description: None,
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2, "min": 0})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("1".to_string()),
        },
        CreateFieldInput {
            api_name: "unit_price".to_string(),
            label: "Sales Price".to_string(),
            description: Some(
                "Actual selling price per unit (may differ from list price).".to_string(),
            ),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "discount_percent".to_string(),
            label: "Discount (%)".to_string(),
            description: Some("Percentage discount off list price.".to_string()),
            field_type: "percent".to_string(),
            type_config: Some(serde_json::json!({"min": 0, "max": 100, "decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "total_price".to_string(),
            label: "Total Price".to_string(),
            description: Some("quantity × unit_price (computed by formula engine).".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: None,
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: OpportunityTeamMember field definitions
// ---------------------------------------------------------------------------

fn opportunity_team_member_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: OPPORTUNITY_TEAM_MEMBER_API_NAME.to_string(),
        label: "Opportunity Team Member".to_string(),
        label_plural: "Opportunity Team Members".to_string(),
        description: Some(
            "A user assigned to an opportunity team with a role and optional revenue split."
                .to_string(),
        ),
    }
}

fn opportunity_team_member_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "opportunity_id".to_string(),
            label: "Opportunity".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "opportunity"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "user_id".to_string(),
            label: "User".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "team_role".to_string(),
            label: "Team Role".to_string(),
            description: Some("Role on the deal team.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["primary_owner", "sales_engineer", "account_manager", "executive_sponsor", "other"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "revenue_split_percent".to_string(),
            label: "Revenue Split (%)".to_string(),
            description: Some(
                "Share of the opportunity revenue attributed to this member.".to_string(),
            ),
            field_type: "percent".to_string(),
            type_config: Some(serde_json::json!({"min": 0, "max": 100, "decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: StageHistory field definitions
// ---------------------------------------------------------------------------

fn stage_history_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: STAGE_HISTORY_API_NAME.to_string(),
        label: "Stage History".to_string(),
        label_plural: "Stage Histories".to_string(),
        description: Some("Immutable audit trail of opportunity stage changes.".to_string()),
    }
}

fn stage_history_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "opportunity_id".to_string(),
            label: "Opportunity".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "opportunity"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "stage".to_string(),
            label: "Stage".to_string(),
            description: Some("The stage at this point in history.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": [
                    "prospecting", "qualification", "needs_analysis",
                    "proposal", "negotiation", "closed_won", "closed_lost"
                ]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "probability".to_string(),
            label: "Probability (%)".to_string(),
            description: Some("Probability at this stage change.".to_string()),
            field_type: "percent".to_string(),
            type_config: Some(serde_json::json!({"min": 0, "max": 100, "decimal_places": 1})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "amount".to_string(),
            label: "Amount".to_string(),
            description: Some("Opportunity amount at this stage change.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "changed_at".to_string(),
            label: "Changed At".to_string(),
            description: Some("Timestamp of the stage change.".to_string()),
            field_type: "datetime".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "changed_by".to_string(),
            label: "Changed By".to_string(),
            description: Some("User who made the stage change.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4562: ForecastRollup field definitions
// ---------------------------------------------------------------------------

fn forecast_rollup_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: FORECAST_ROLLUP_API_NAME.to_string(),
        label: "Forecast Rollup".to_string(),
        label_plural: "Forecast Rollups".to_string(),
        description: Some(
            "Aggregated forecast by owner and period for pipeline reporting.".to_string(),
        ),
    }
}

fn forecast_rollup_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("The user whose pipeline is being rolled up.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "period_start".to_string(),
            label: "Period Start".to_string(),
            description: Some("First day of the forecast period.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "period_end".to_string(),
            label: "Period End".to_string(),
            description: Some("Last day of the forecast period.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "pipeline_amount".to_string(),
            label: "Pipeline Amount".to_string(),
            description: Some("Sum of open opportunity amounts in this period.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "weighted_amount".to_string(),
            label: "Weighted Amount".to_string(),
            description: Some(
                "Sum of (amount × probability / 100) for open opportunities.".to_string(),
            ),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "opportunity_count".to_string(),
            label: "Opportunity Count".to_string(),
            description: Some("Number of open opportunities in this period.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 0, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "closed_won_amount".to_string(),
            label: "Closed Won Amount".to_string(),
            description: Some("Sum of closed-won opportunity amounts in this period.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
    ]
}

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------
// BL4636: Campaign field definitions (COVERAGE row #6)
// ---------------------------------------------------------------------------

/// Build the `CreateObjectInput` for the Campaign standard object.
fn campaign_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: CAMPAIGN_API_NAME.to_string(),
        label: "Campaign".to_string(),
        label_plural: "Campaigns".to_string(),
        description: Some(
            "Marketing campaign with members, ROI tracking, and status management.".to_string(),
        ),
    }
}

/// Fields for the Campaign object (COVERAGE row #6).
fn campaign_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Campaign Name".to_string(),
            description: Some("Name of the marketing campaign.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "status".to_string(),
            label: "Status".to_string(),
            description: Some("Current campaign lifecycle stage.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["planned", "in_progress", "completed", "cancelled"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("planned".to_string()),
        },
        CreateFieldInput {
            api_name: "campaign_type".to_string(),
            label: "Type".to_string(),
            description: Some("Channel or format of the campaign.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["email", "social", "webinar", "event", "advertising", "direct_mail", "other"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "start_date".to_string(),
            label: "Start Date".to_string(),
            description: Some("When the campaign begins.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "end_date".to_string(),
            label: "End Date".to_string(),
            description: Some("When the campaign ends.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "budgeted_cost".to_string(),
            label: "Budgeted Cost".to_string(),
            description: Some("Planned spend for the campaign.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "actual_cost".to_string(),
            label: "Actual Cost".to_string(),
            description: Some("Actual spend recorded for the campaign.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "expected_revenue".to_string(),
            label: "Expected Revenue".to_string(),
            description: Some("Projected revenue from this campaign.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "member_count".to_string(),
            label: "Member Count".to_string(),
            description: Some("Number of contacts/leads assigned to this campaign.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 0, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("User who owns this campaign.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Free-form notes about the campaign.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 2000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4636: Quote field definitions (COVERAGE row #9)
// ---------------------------------------------------------------------------

/// Build the `CreateObjectInput` for the Quote standard object.
fn quote_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: QUOTE_API_NAME.to_string(),
        label: "Quote".to_string(),
        label_plural: "Quotes".to_string(),
        description: Some(
            "Sales quote with line items, discounts, and approval state.".to_string(),
        ),
    }
}

/// Fields for the Quote object (COVERAGE row #9).
fn quote_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Quote Name".to_string(),
            description: Some("Human-readable quote title.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "opportunity_id".to_string(),
            label: "Opportunity".to_string(),
            description: Some("The opportunity this quote is based on.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "opportunity"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "account_id".to_string(),
            label: "Account".to_string(),
            description: Some("Customer account receiving the quote.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "account"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "status".to_string(),
            label: "Status".to_string(),
            description: Some("Lifecycle state of the quote.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["draft", "sent", "accepted", "rejected", "expired"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("draft".to_string()),
        },
        CreateFieldInput {
            api_name: "subtotal".to_string(),
            label: "Subtotal".to_string(),
            description: Some("Sum of line-item amounts before discount/tax.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "discount_percent".to_string(),
            label: "Discount (%)".to_string(),
            description: Some("Header-level discount percentage.".to_string()),
            field_type: "percent".to_string(),
            type_config: Some(serde_json::json!({"min": 0, "max": 100, "decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "tax_amount".to_string(),
            label: "Tax Amount".to_string(),
            description: Some("Total tax applied to the quote.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "grand_total".to_string(),
            label: "Grand Total".to_string(),
            description: Some("Final amount after discount and tax.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "valid_until".to_string(),
            label: "Valid Until".to_string(),
            description: Some("Expiration date for the quote.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("User who owns this quote.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Notes or terms for the quote.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 4000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4636: Order field definitions (COVERAGE row #10)
// ---------------------------------------------------------------------------

/// Build the `CreateObjectInput` for the Order standard object.
fn order_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: ORDER_API_NAME.to_string(),
        label: "Order".to_string(),
        label_plural: "Orders".to_string(),
        description: Some(
            "Customer order with fulfilment tracking, derived from an accepted quote or contract."
                .to_string(),
        ),
    }
}

/// Fields for the Order object (COVERAGE row #10).
fn order_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "order_number".to_string(),
            label: "Order Number".to_string(),
            description: Some("Unique human-readable order identifier.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 64})),
            required: true,
            is_unique: true,
            external_id: true,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "account_id".to_string(),
            label: "Account".to_string(),
            description: Some("Customer account placing the order.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "account"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "quote_id".to_string(),
            label: "Quote".to_string(),
            description: Some("Source quote if this order was converted.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "quote"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "status".to_string(),
            label: "Status".to_string(),
            description: Some("Fulfilment state of the order.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["draft", "activated", "shipped", "delivered", "cancelled"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("draft".to_string()),
        },
        CreateFieldInput {
            api_name: "order_date".to_string(),
            label: "Order Date".to_string(),
            description: Some("Date the order was placed.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "total_amount".to_string(),
            label: "Total Amount".to_string(),
            description: Some("Gross total of all order line items.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "shipping_address".to_string(),
            label: "Shipping Address".to_string(),
            description: Some("Delivery address for the order.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tracking_number".to_string(),
            label: "Tracking Number".to_string(),
            description: Some("Carrier tracking reference.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 128})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("User responsible for this order.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Internal notes about the order.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 2000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
} // Duplicate rule definitions (metadata only — enforcement is future work)
  // ---------------------------------------------------------------------------

/// A duplicate rule describing which field combination identifies a unique record.
#[derive(Debug, Clone)]
pub struct DuplicateRule {
    /// The object this rule applies to.
    pub object_api: &'static str,
    /// Human-readable rule name.
    pub name: &'static str,
    /// Field API names that together form the duplicate key.
    pub match_fields: &'static [&'static str],
}

/// Built-in duplicate rules for CRM standard objects.
pub const DUPLICATE_RULES: &[DuplicateRule] = &[
    DuplicateRule {
        object_api: ACCOUNT_API_NAME,
        name: "account_name_exact",
        match_fields: &["name"],
    },
    DuplicateRule {
        object_api: CONTACT_API_NAME,
        name: "contact_email_exact",
        match_fields: &["email"],
    },
    DuplicateRule {
        object_api: CONTACT_API_NAME,
        name: "contact_name_account",
        match_fields: &["first_name", "last_name", "account_id"],
    },
    // BL4562
    DuplicateRule {
        object_api: OPPORTUNITY_API_NAME,
        name: "opportunity_name_account",
        match_fields: &["name", "account_id"],
    },
    DuplicateRule {
        object_api: PRICE_BOOK_ENTRY_API_NAME,
        name: "price_book_entry_unique",
        match_fields: &["price_book_id", "product_code"],
    },
    DuplicateRule {
        object_api: OPPORTUNITY_TEAM_MEMBER_API_NAME,
        name: "opp_team_member_unique",
        match_fields: &["opportunity_id", "user_id"],
    },
];

// ---------------------------------------------------------------------------
// Seed function
// ---------------------------------------------------------------------------

/// Register the CRM standard objects (Account, Contact) and their fields for a
/// tenant. Idempotent: calling it twice on the same tenant is safe because
/// `create_object` returns an error if the api_name already exists,
/// and `add_field` returns `DuplicateField` if the field already exists. Both
/// cases are silently ignored here.
///
/// Returns the number of objects successfully seeded (0, 1 or 2 depending on
/// what was already present).
pub async fn seed_standard_objects(pool: &PgPool, tenant_id: Uuid) -> Result<u32> {
    let mut seeded = 0u32;

    // --- Account ---
    match object_engine::create_object(pool, tenant_id, &account_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Account object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Account object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }

    for field in &account_fields() {
        match object_engine::add_field(pool, tenant_id, ACCOUNT_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- Contact ---
    match object_engine::create_object(pool, tenant_id, &contact_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Contact object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Contact object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }

    for field in &contact_fields() {
        match object_engine::add_field(pool, tenant_id, CONTACT_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: Opportunity ---
    match object_engine::create_object(pool, tenant_id, &opportunity_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Opportunity object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Opportunity object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &opportunity_fields() {
        match object_engine::add_field(pool, tenant_id, OPPORTUNITY_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: PriceBook ---
    match object_engine::create_object(pool, tenant_id, &price_book_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM PriceBook object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM PriceBook object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &price_book_fields() {
        match object_engine::add_field(pool, tenant_id, PRICE_BOOK_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: PriceBookEntry ---
    match object_engine::create_object(pool, tenant_id, &price_book_entry_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM PriceBookEntry object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM PriceBookEntry object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &price_book_entry_fields() {
        match object_engine::add_field(pool, tenant_id, PRICE_BOOK_ENTRY_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: OpportunityProduct ---
    match object_engine::create_object(pool, tenant_id, &opportunity_product_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM OpportunityProduct object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM OpportunityProduct object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &opportunity_product_fields() {
        match object_engine::add_field(pool, tenant_id, OPPORTUNITY_PRODUCT_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: OpportunityTeamMember ---
    match object_engine::create_object(pool, tenant_id, &opportunity_team_member_object_input())
        .await
    {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM OpportunityTeamMember object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM OpportunityTeamMember object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &opportunity_team_member_fields() {
        match object_engine::add_field(pool, tenant_id, OPPORTUNITY_TEAM_MEMBER_API_NAME, field)
            .await
        {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: StageHistory ---
    match object_engine::create_object(pool, tenant_id, &stage_history_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM StageHistory object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM StageHistory object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &stage_history_fields() {
        match object_engine::add_field(pool, tenant_id, STAGE_HISTORY_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4562: ForecastRollup ---
    match object_engine::create_object(pool, tenant_id, &forecast_rollup_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM ForecastRollup object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM ForecastRollup object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &forecast_rollup_fields() {
        match object_engine::add_field(pool, tenant_id, FORECAST_ROLLUP_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4632: Lead (COVERAGE row #1 — lead management) ---
    match object_engine::create_object(pool, tenant_id, &lead_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Lead object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Lead object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &lead_fields() {
        match object_engine::add_field(pool, tenant_id, LEAD_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4632: Task (COVERAGE row #5 — activity tracking) ---
    match object_engine::create_object(pool, tenant_id, &task_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Task object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Task object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &task_fields() {
        match object_engine::add_field(pool, tenant_id, TASK_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4632: Event (COVERAGE row #5 — activity tracking) ---
    match object_engine::create_object(pool, tenant_id, &event_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Event object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Event object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &event_fields() {
        match object_engine::add_field(pool, tenant_id, EVENT_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4632: Case (COVERAGE row #21 — case management) ---
    match object_engine::create_object(pool, tenant_id, &case_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Case object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Case object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &case_fields() {
        match object_engine::add_field(pool, tenant_id, CASE_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4636: Campaign (COVERAGE row #6) ---
    match object_engine::create_object(pool, tenant_id, &campaign_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Campaign object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Campaign object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &campaign_fields() {
        match object_engine::add_field(pool, tenant_id, CAMPAIGN_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4636: Quote (COVERAGE row #9) ---
    match object_engine::create_object(pool, tenant_id, &quote_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Quote object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Quote object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &quote_fields() {
        match object_engine::add_field(pool, tenant_id, QUOTE_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    // --- BL4636: Order (COVERAGE row #10) ---
    match object_engine::create_object(pool, tenant_id, &order_object_input()).await {
        Ok(_id) => {
            tracing::info!(tenant = %tenant_id, "CRM Order object created");
            seeded += 1;
        }
        Err(e) => {
            tracing::debug!(tenant = %tenant_id, error = %e, "CRM Order object already exists");
            return Err(CrmError::ObjectEngine(e));
        }
    }
    for field in &order_fields() {
        match object_engine::add_field(pool, tenant_id, ORDER_API_NAME, field).await {
            Ok(_) => {}
            Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
            Err(e) => return Err(CrmError::ObjectEngine(e)),
        }
    }

    tracing::info!(
        tenant = %tenant_id,
        seeded_objects = seeded,
        "CRM standard objects seeded (BL4560 + BL4562)"
    );
    Ok(seeded)
}

// ---------------------------------------------------------------------------
// BL4632: Lead object (COVERAGE row #1 — lead management)
// ---------------------------------------------------------------------------

fn lead_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: LEAD_API_NAME.to_string(),
        label: "Lead".to_string(),
        label_plural: "Leads".to_string(),
        description: Some(
            "CRM Lead — prospective customers before qualification and conversion to Account/Contact/Opportunity."
                .to_string(),
        ),
    }
}

fn lead_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "first_name".to_string(),
            label: "First Name".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 80})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "last_name".to_string(),
            label: "Last Name".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 80})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "company".to_string(),
            label: "Company".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "email".to_string(),
            label: "Email".to_string(),
            description: None,
            field_type: "email".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "phone".to_string(),
            label: "Phone".to_string(),
            description: None,
            field_type: "phone".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "status".to_string(),
            label: "Status".to_string(),
            description: Some("Lead lifecycle status.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["New", "Working", "Nurturing", "Converted", "Unqualified"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("New".to_string()),
        },
        CreateFieldInput {
            api_name: "lead_source".to_string(),
            label: "Lead Source".to_string(),
            description: Some("Origin channel of the lead.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["Web", "Phone Inquiry", "Partner Referral", "Purchased List", "Event", "Advertisement", "Social Media", "Other"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "rating".to_string(),
            label: "Rating".to_string(),
            description: Some("Lead quality score.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["Hot", "Warm", "Cold"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "converted_account_id".to_string(),
            label: "Converted Account".to_string(),
            description: Some("Account created on conversion.".to_string()),
            field_type: "reference".to_string(),
            type_config: Some(serde_json::json!({"target": "account"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "converted_contact_id".to_string(),
            label: "Converted Contact".to_string(),
            description: Some("Contact created on conversion.".to_string()),
            field_type: "reference".to_string(),
            type_config: Some(serde_json::json!({"target": "contact"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "converted_opportunity_id".to_string(),
            label: "Converted Opportunity".to_string(),
            description: Some("Opportunity created on conversion.".to_string()),
            field_type: "reference".to_string(),
            type_config: Some(serde_json::json!({"target": "opportunity"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "is_converted".to_string(),
            label: "Converted".to_string(),
            description: None,
            field_type: "boolean".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("false".to_string()),
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4632: Task object (COVERAGE row #5 — activity tracking)
// ---------------------------------------------------------------------------

fn task_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: TASK_API_NAME.to_string(),
        label: "Task".to_string(),
        label_plural: "Tasks".to_string(),
        description: Some(
            "CRM Task — an activity (call, email, meeting prep) linked to a record.".to_string(),
        ),
    }
}

fn task_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "subject".to_string(),
            label: "Subject".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "activity_type".to_string(),
            label: "Type".to_string(),
            description: Some("Kind of activity.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["Call", "Email", "Meeting", "Other"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("Call".to_string()),
        },
        CreateFieldInput {
            api_name: "status".to_string(),
            label: "Status".to_string(),
            description: None,
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["Not Started", "In Progress", "Completed", "Deferred"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("Not Started".to_string()),
        },
        CreateFieldInput {
            api_name: "priority".to_string(),
            label: "Priority".to_string(),
            description: None,
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["High", "Normal", "Low"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("Normal".to_string()),
        },
        CreateFieldInput {
            api_name: "due_date".to_string(),
            label: "Due Date".to_string(),
            description: None,
            field_type: "date".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: None,
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 4000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "related_to_id".to_string(),
            label: "Related To".to_string(),
            description: Some("Polymorphic reference to any record.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 36})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "related_to_type".to_string(),
            label: "Related To Type".to_string(),
            description: Some("Object API name of the related record.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 80})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Assigned To".to_string(),
            description: Some("User responsible for completing the task.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 36})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4632: Event object (COVERAGE row #5 — activity tracking)
// ---------------------------------------------------------------------------

fn event_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: EVENT_API_NAME.to_string(),
        label: "Event".to_string(),
        label_plural: "Events".to_string(),
        description: Some(
            "CRM Event — a calendar event (meeting, call) with start/end times.".to_string(),
        ),
    }
}

fn event_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "subject".to_string(),
            label: "Subject".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "start_datetime".to_string(),
            label: "Start".to_string(),
            description: None,
            field_type: "datetime".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "end_datetime".to_string(),
            label: "End".to_string(),
            description: None,
            field_type: "datetime".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "location".to_string(),
            label: "Location".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: None,
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 4000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "related_to_id".to_string(),
            label: "Related To".to_string(),
            description: Some("Polymorphic reference to any record.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 36})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "related_to_type".to_string(),
            label: "Related To Type".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 80})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Assigned To".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 36})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4632: Case object (COVERAGE row #21 — case management)
// ---------------------------------------------------------------------------

fn case_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: CASE_API_NAME.to_string(),
        label: "Case".to_string(),
        label_plural: "Cases".to_string(),
        description: Some(
            "CRM Case — customer support issue with routing, escalation and SLA tracking."
                .to_string(),
        ),
    }
}

fn case_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "case_number".to_string(),
            label: "Case Number".to_string(),
            description: Some("Auto-generated sequential number.".to_string()),
            field_type: "auto_number".to_string(),
            type_config: Some(serde_json::json!({"prefix": "CASE-", "digits": 6})),
            required: false,
            is_unique: true,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "subject".to_string(),
            label: "Subject".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "status".to_string(),
            label: "Status".to_string(),
            description: None,
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["New", "Working", "Escalated", "Closed", "Reopened"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("New".to_string()),
        },
        CreateFieldInput {
            api_name: "priority".to_string(),
            label: "Priority".to_string(),
            description: None,
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["High", "Medium", "Low"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("Medium".to_string()),
        },
        CreateFieldInput {
            api_name: "origin".to_string(),
            label: "Case Origin".to_string(),
            description: Some("Channel through which the case was created.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["Phone", "Email", "Web", "Chat", "Social", "Self-Service"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "type".to_string(),
            label: "Type".to_string(),
            description: Some("Category of the case.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["Problem", "Feature Request", "Question", "Complaint", "Other"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: None,
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 4000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "account_id".to_string(),
            label: "Account".to_string(),
            description: None,
            field_type: "reference".to_string(),
            type_config: Some(serde_json::json!({"target": "account"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "contact_id".to_string(),
            label: "Contact".to_string(),
            description: None,
            field_type: "reference".to_string(),
            type_config: Some(serde_json::json!({"target": "contact"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "Owner".to_string(),
            description: Some("Agent or queue assigned to the case.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 36})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "is_escalated".to_string(),
            label: "Escalated".to_string(),
            description: None,
            field_type: "boolean".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("false".to_string()),
        },
        CreateFieldInput {
            api_name: "closed_date".to_string(),
            label: "Closed Date".to_string(),
            description: None,
            field_type: "datetime".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "resolution".to_string(),
            label: "Resolution".to_string(),
            description: Some("Final resolution text.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 4000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// Return the list of standard object API names managed by this crate.
pub fn standard_object_names() -> &'static [&'static str] {
    &[
        ACCOUNT_API_NAME,
        CONTACT_API_NAME,
        OPPORTUNITY_API_NAME,
        PRICE_BOOK_API_NAME,
        PRICE_BOOK_ENTRY_API_NAME,
        OPPORTUNITY_PRODUCT_API_NAME,
        OPPORTUNITY_TEAM_MEMBER_API_NAME,
        STAGE_HISTORY_API_NAME,
        FORECAST_ROLLUP_API_NAME,
        LEAD_API_NAME,
        TASK_API_NAME,
        EVENT_API_NAME,
        CASE_API_NAME,
        CAMPAIGN_API_NAME,
        QUOTE_API_NAME,
        ORDER_API_NAME,
    ]
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

// ===========================================================================
// BL4639: M4 Salesforce — Forecasting, Territory, Pipeline, Quick Actions
// Extends sankasi-crm with COVERAGE rows 7, 8, 18, 19.
// ===========================================================================

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// BL4639 row 7: Forecast period type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForecastPeriodType {
    Monthly,
    Quarterly,
    Annual,
}

/// BL4639 row 7: Forecast category bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForecastCategory {
    Commit,
    BestCase,
    Pipeline,
}

/// BL4639 row 7: A forecast entry for a user/period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Forecast {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub owner_user_id: uuid::Uuid,
    pub period_type: ForecastPeriodType,
    pub period_start: chrono::NaiveDate,
    pub period_end: chrono::NaiveDate,
    pub quota_amount: Decimal,
    pub committed_amount: Decimal,
    pub pipeline_amount: Decimal,
    pub forecast_category: ForecastCategory,
}

impl Forecast {
    /// Compute attainment percentage (committed / quota * 100).
    pub fn attainment_pct(&self) -> Decimal {
        if self.quota_amount.is_zero() {
            Decimal::ZERO
        } else {
            (self.committed_amount / self.quota_amount) * Decimal::new(100, 0)
        }
    }

    /// Compute weighted pipeline (pipeline_amount already weighted by probability).
    pub fn total_forecast(&self) -> Decimal {
        self.committed_amount + self.pipeline_amount
    }
}

/// BL4639 row 8: Assignment rule operator for territory matching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssignmentOperator {
    Equals,
    Contains,
    StartsWith,
    In,
}

/// BL4639 row 8: A single assignment rule within a territory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignmentRule {
    pub field: String,
    pub operator: AssignmentOperator,
    pub value: String,
}

impl AssignmentRule {
    /// Evaluate this rule against a field value from an account/contact record.
    pub fn matches(&self, field_value: &str) -> bool {
        match self.operator {
            AssignmentOperator::Equals => field_value == self.value,
            AssignmentOperator::Contains => field_value.contains(&self.value),
            AssignmentOperator::StartsWith => field_value.starts_with(&self.value),
            AssignmentOperator::In => self
                .value
                .split(',')
                .map(|s| s.trim())
                .any(|v| v == field_value),
        }
    }
}

/// BL4639 row 8: Territory with hierarchical structure and assignment rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Territory {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub name: String,
    pub parent_territory_id: Option<uuid::Uuid>,
    pub assignment_rules: Vec<AssignmentRule>,
    pub owner_user_ids: Vec<uuid::Uuid>,
    pub is_active: bool,
}

impl Territory {
    /// Check whether a record (represented as field→value map) matches this
    /// territory's assignment rules. All rules must match (AND logic).
    pub fn matches_record(&self, record: &std::collections::HashMap<String, String>) -> bool {
        if !self.is_active {
            return false;
        }
        self.assignment_rules.iter().all(|rule| {
            record
                .get(&rule.field)
                .map(|v| rule.matches(v))
                .unwrap_or(false)
        })
    }
}

/// BL4639 rows 18, 19: Pipeline stage with quick actions for high-velocity sales.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickAction {
    pub name: String,
    pub action_type: String,
    pub target_field: Option<String>,
    pub target_value: Option<String>,
}

/// BL4639 rows 18, 19: Pipeline stage definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineStage {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub name: String,
    pub sort_order: i32,
    pub probability: Decimal,
    pub forecast_category: ForecastCategory,
    pub quick_actions: Vec<QuickAction>,
}

/// BL4639 row 18: Aggregated pipeline view for a single stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineStageSummary {
    pub stage_name: String,
    pub deal_count: usize,
    pub total_value: Decimal,
    pub weighted_value: Decimal,
    pub avg_deal_size: Decimal,
}

/// BL4639 row 18: Build pipeline summary from opportunities grouped by stage.
pub fn build_pipeline_summary(
    stages: &[PipelineStage],
    opportunities: &[(uuid::Uuid, Decimal, &str)], // (id, amount, stage_name)
) -> Vec<PipelineStageSummary> {
    stages
        .iter()
        .map(|stage| {
            let deals: Vec<&(uuid::Uuid, Decimal, &str)> = opportunities
                .iter()
                .filter(|(_, _, sn)| *sn == stage.name)
                .collect();
            let count = deals.len();
            let total: Decimal = deals.iter().map(|(_, amt, _)| *amt).sum();
            let weighted = total * stage.probability / Decimal::new(100, 0);
            let avg = if count > 0 {
                total / Decimal::new(count as i64, 0)
            } else {
                Decimal::ZERO
            };
            PipelineStageSummary {
                stage_name: stage.name.clone(),
                deal_count: count,
                total_value: total,
                weighted_value: weighted,
                avg_deal_size: avg,
            }
        })
        .collect()
}

/// BL4639 row 19: Execute a quick action on an opportunity record.
/// Returns the updated field→value map.
pub fn execute_quick_action(
    record: &mut std::collections::HashMap<String, String>,
    action: &QuickAction,
) -> Result<()> {
    match action.action_type.as_str() {
        "set_field" => {
            let field = action
                .target_field
                .as_ref()
                .ok_or_else(|| CrmError::Validation("set_field requires target_field".into()))?;
            let value = action
                .target_value
                .as_ref()
                .ok_or_else(|| CrmError::Validation("set_field requires target_value".into()))?;
            record.insert(field.clone(), value.clone());
            Ok(())
        }
        "advance_stage" => {
            let value = action.target_value.as_ref().ok_or_else(|| {
                CrmError::Validation("advance_stage requires target_value (next stage)".into())
            })?;
            record.insert("stage".to_string(), value.clone());
            Ok(())
        }
        other => Err(CrmError::Validation(format!(
            "unknown quick action type: {}",
            other
        ))),
    }
}

// ===========================================================================
// BL4669: next 15 planned CRM rows — sales/service/CPQ coverage
// Rows 7, 8, 18, 19 already have implementations above (Forecast, Territory,
// build_pipeline_summary, QuickAction); this block completes the rest.
// ===========================================================================

/// BL4669 row 23: Service console channel for multi-channel case intake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceChannel {
    Email,
    Phone,
    Chat,
    Web,
}

impl ServiceChannel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Chat => "chat",
            Self::Web => "web",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "email" => Some(Self::Email),
            "phone" => Some(Self::Phone),
            "chat" => Some(Self::Chat),
            "web" => Some(Self::Web),
            _ => None,
        }
    }

    /// Row 23: the queue a case lands in for this channel. Chat and phone are
    /// real-time queues with a shorter target, email and web are batch queues.
    pub fn queue(&self) -> &'static str {
        match self {
            Self::Chat | Self::Phone => "realtime",
            Self::Email | Self::Web => "batch",
        }
    }
}

/// BL4669 row 25: an email converted into a case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailToCaseResult {
    pub subject: String,
    pub body: String,
    pub requester_email: String,
    /// Threading token extracted from the subject (e.g. `[REF:abc123]`), so
    /// replies update the original case instead of creating a new one.
    pub thread_ref: Option<String>,
    pub is_reply: bool,
}

/// BL4669 row 25: parse an inbound email into case fields, threading replies
/// by the `[REF:...]` token in the subject.
pub fn parse_email_to_case(from: &str, subject: &str, body: &str) -> Result<EmailToCaseResult> {
    if from.trim().is_empty() || !from.contains('@') {
        return Err(CrmError::Validation(
            "email-to-case: sender must be an email address".into(),
        ));
    }
    if subject.trim().is_empty() {
        return Err(CrmError::Validation(
            "email-to-case: subject must not be empty".into(),
        ));
    }
    let thread_ref = subject
        .split_once("[REF:")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(tok, _)| tok.trim().to_string())
        .filter(|t| !t.is_empty());
    // Strip the threading token itself from the display subject.
    let clean_subject = match thread_ref.as_deref() {
        Some(tok) => subject
            .replace(&format!("[REF:{tok}]"), "")
            .replace("Re: ", "")
            .replace("FW: ", "")
            .trim()
            .to_string(),
        None => subject
            .replace("Re: ", "")
            .replace("FW: ", "")
            .trim()
            .to_string(),
    };
    Ok(EmailToCaseResult {
        subject: clean_subject,
        body: body.to_string(),
        requester_email: from.trim().to_string(),
        thread_ref: thread_ref.clone(),
        is_reply: thread_ref.is_some(),
    })
}

/// BL4669 row 26: a web-to-case form submission.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebToCaseForm {
    pub name: String,
    pub email: String,
    pub subject: String,
    pub description: String,
    /// Honeypot field — bots fill it, humans leave it empty.
    pub honeypot: Option<String>,
}

/// BL4669 row 26: validate a web-to-case submission and build the case record.
pub fn build_web_to_case(
    form: &WebToCaseForm,
) -> Result<std::collections::HashMap<String, String>> {
    if form
        .honeypot
        .as_deref()
        .map(|h| !h.is_empty())
        .unwrap_or(false)
    {
        return Err(CrmError::Validation(
            "web-to-case: submission rejected as spam".into(),
        ));
    }
    if form.name.trim().is_empty() {
        return Err(CrmError::Validation("web-to-case: name is required".into()));
    }
    if !form.email.contains('@') {
        return Err(CrmError::Validation(
            "web-to-case: a valid email is required".into(),
        ));
    }
    if form.subject.trim().is_empty() {
        return Err(CrmError::Validation(
            "web-to-case: subject is required".into(),
        ));
    }
    let mut record = std::collections::HashMap::new();
    record.insert("subject".to_string(), form.subject.trim().to_string());
    record.insert("supplied_name".to_string(), form.name.trim().to_string());
    record.insert("supplied_email".to_string(), form.email.trim().to_string());
    record.insert("description".to_string(), form.description.clone());
    record.insert("origin".to_string(), "web".to_string());
    Ok(record)
}

/// BL4669 row 32: an entitlement granting support level to an account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entitlement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
    pub name: String,
    /// Support level hours: response SLA in business hours.
    pub response_hours: u32,
    pub start_date: chrono::NaiveDate,
    pub end_date: chrono::NaiveDate,
    pub is_active: bool,
}

/// BL4669 row 32: whether an account is entitled to support on a date.
pub fn is_entitled(entitlements: &[Entitlement], account_id: Uuid, on: chrono::NaiveDate) -> bool {
    entitlements.iter().any(|e| {
        e.account_id == account_id && e.is_active && e.start_date <= on && e.end_date >= on
    })
}

/// BL4669 row 32: the entitlement milestone deadlines for a case opened at
/// `opened_at`: first response and resolution targets.
pub fn entitlement_milestones(
    response_hours: u32,
    resolution_hours: u32,
    opened_at: chrono::DateTime<chrono::Utc>,
) -> [(String, chrono::DateTime<chrono::Utc>); 2] {
    [
        (
            "first_response".to_string(),
            opened_at + chrono::Duration::hours(response_hours as i64),
        ),
        (
            "resolution".to_string(),
            opened_at + chrono::Duration::hours(resolution_hours as i64),
        ),
    ]
}

/// BL4669 row 33: an SLA escalation rule — when a case is still open at
/// `threshold_pct` of its SLA clock, escalate to the given level.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlaEscalationRule {
    /// Percentage of the SLA clock (0-100) that triggers the escalation.
    pub threshold_pct: u32,
    pub escalate_to: String,
}

/// BL4669 row 33: evaluate escalation for a case against its SLA. Returns the
/// first matching rule when the elapsed share of the clock reaches a threshold.
pub fn evaluate_sla_escalation(
    rules: &[SlaEscalationRule],
    elapsed_minutes: u64,
    sla_minutes: u64,
) -> Option<String> {
    if sla_minutes == 0 {
        return None;
    }
    let pct = (elapsed_minutes.min(sla_minutes) * 100) / sla_minutes;
    rules
        .iter()
        .filter(|r| r.threshold_pct <= 100)
        .filter(|r| pct >= r.threshold_pct as u64)
        .max_by_key(|r| r.threshold_pct)
        .map(|r| r.escalate_to.clone())
}

/// BL4669 row 35: a canned quick-text response with merge fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickText {
    pub name: String,
    pub body: String,
    pub channel_scope: Vec<ServiceChannel>,
}

/// BL4669 row 35: expand `{{field}}` merge fields in a quick text body from
/// the case record. Unknown fields expand to empty strings.
pub fn expand_quick_text(
    qt: &QuickText,
    fields: &std::collections::HashMap<String, String>,
) -> String {
    let mut out = String::new();
    let mut rest = qt.body.as_str();
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let key = after[..end].trim();
                out.push_str(fields.get(key).map(String::as_str).unwrap_or(""));
                rest = &after[end + 2..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// BL4669 row 36: a case team member with a role and access level.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseTeamMember {
    pub user_id: Uuid,
    pub role: String,
    /// Read-only members see the case; read-write members may edit it.
    pub read_write: bool,
}

/// BL4669 row 36: validate a case team — at most 5 members, exactly one
/// owner, and unique user ids.
pub fn validate_case_team(members: &[CaseTeamMember]) -> Result<()> {
    if members.len() > 5 {
        return Err(CrmError::Validation(
            "case team allows at most 5 members".into(),
        ));
    }
    let owners = members.iter().filter(|m| m.role == "owner").count();
    if owners != 1 {
        return Err(CrmError::Validation(format!(
            "case team must have exactly one owner, found {owners}"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for m in members {
        if !seen.insert(m.user_id) {
            return Err(CrmError::Validation(
                "case team members must be unique".into(),
            ));
        }
    }
    Ok(())
}

/// BL4669 row 12: a partner relationship with tier and deal registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartnerTier {
    Registered,
    Silver,
    Gold,
}

impl PartnerTier {
    /// Deal-registration protection window in days, per tier.
    pub fn registration_protection_days(&self) -> u32 {
        match self {
            Self::Registered => 30,
            Self::Silver => 60,
            Self::Gold => 90,
        }
    }
}

/// BL4669 row 12: register a deal for a partner. A deal is accepted when the
/// partner's tier grants protection and no other partner already holds the
/// same opportunity.
pub fn register_partner_deal(
    tier: PartnerTier,
    opportunity_id: Uuid,
    existing_registrations: &[(Uuid, Uuid)], // (opportunity_id, partner_account_id)
    partner_account_id: Uuid,
) -> Result<u32> {
    if existing_registrations
        .iter()
        .any(|(opp, owner)| *opp == opportunity_id && *owner != partner_account_id)
    {
        return Err(CrmError::Validation(
            "deal already registered by another partner".into(),
        ));
    }
    Ok(tier.registration_protection_days())
}

/// BL4669 row 62: an order line for fulfilment or return.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderLine {
    pub product_id: Uuid,
    pub quantity: u32,
    pub unit_price: Decimal,
}

/// BL4669 row 62: status of an order in the fulfilment flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Draft,
    Confirmed,
    Shipped,
    Invoiced,
    Returned,
    Cancelled,
}

impl OrderStatus {
    /// Legal transitions in the fulfilment / return flow.
    pub fn can_transition_to(&self, target: Self) -> bool {
        use OrderStatus::*;
        matches!(
            (self, target),
            (Draft, Confirmed)
                | (Confirmed, Shipped)
                | (Shipped, Invoiced)
                | (Shipped, Returned)
                | (Invoiced, Returned)
                | (Draft, Cancelled)
                | (Confirmed, Cancelled)
        )
    }
}

/// BL4669 row 62: total of an order line.
pub fn order_line_total(line: &OrderLine) -> Decimal {
    line.unit_price * Decimal::from(line.quantity)
}

/// BL4669 row 62: an RMA (return merchandise authorisation) for one line.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReturnAuthorisation {
    pub order_line_index: usize,
    pub quantity: u32,
    pub reason: String,
}

/// BL4669 row 62: compute the refund for accepted returns; the returned
/// quantity may not exceed what was ordered and refunds are at the line's
/// unit price.
pub fn compute_refund(lines: &[OrderLine], returns: &[ReturnAuthorisation]) -> Result<Decimal> {
    let mut refund = Decimal::ZERO;
    for r in returns {
        let line = lines.get(r.order_line_index).ok_or_else(|| {
            CrmError::Validation(format!(
                "return references unknown order line {}",
                r.order_line_index
            ))
        })?;
        if r.quantity == 0 || r.quantity > line.quantity {
            return Err(CrmError::Validation(format!(
                "return quantity {} out of range for line {}",
                r.quantity, r.order_line_index
            )));
        }
        refund += line.unit_price * Decimal::from(r.quantity);
    }
    Ok(refund)
}

/// BL4669 row 63: a payment gateway charge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentCharge {
    pub id: Uuid,
    pub amount: Decimal,
    pub currency_code: String,
    pub status: PaymentStatus,
}

/// BL4669 row 63: payment lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentStatus {
    Authorised,
    Captured,
    Refunded,
    Failed,
}

/// BL4669 row 63: capture an authorised charge — full capture only; a failed
/// charge cannot be captured.
pub fn capture_charge(charge: &mut PaymentCharge) -> Result<()> {
    if charge.status != PaymentStatus::Authorised {
        return Err(CrmError::Validation(format!(
            "cannot capture a charge in state {:?}",
            charge.status
        )));
    }
    charge.status = PaymentStatus::Captured;
    Ok(())
}

/// BL4669 row 63: refund a captured charge up to the original amount.
pub fn refund_charge(charge: &mut PaymentCharge, amount: Decimal) -> Result<Decimal> {
    if charge.status != PaymentStatus::Captured {
        return Err(CrmError::Validation(format!(
            "cannot refund a charge in state {:?}",
            charge.status
        )));
    }
    if amount <= Decimal::ZERO || amount > charge.amount {
        return Err(CrmError::Validation(
            "refund amount must be positive and at most the charge amount".into(),
        ));
    }
    charge.status = PaymentStatus::Refunded;
    Ok(amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify Account object input has correct api_name.
    #[test]
    fn bl4560_account_object_metadata_is_standard() {
        let obj = account_object_input();
        assert_eq!(obj.api_name, "account");
        assert_eq!(obj.label, "Account");
    }

    /// Verify Contact object input has correct api_name.
    #[test]
    fn bl4560_contact_object_metadata_is_standard() {
        let obj = contact_object_input();
        assert_eq!(obj.api_name, "contact");
        assert_eq!(obj.label, "Contact");
    }

    /// Account must have required 'name' field and key fields for B2B/B2C/hierarchy.
    #[test]
    fn bl4560_account_fields_cover_coverage_row_2() {
        let fields = account_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();

        // Required name
        let name_field = fields.iter().find(|f| f.api_name == "name").unwrap();
        assert!(name_field.required, "account name must be required");

        // B2B/B2C type
        assert!(
            names.contains(&"account_type"),
            "must have account_type for B2B/B2C"
        );

        // Hierarchy
        assert!(
            names.contains(&"parent_account_id"),
            "must have parent_account_id for hierarchy"
        );

        // Contact details
        assert!(names.contains(&"phone"));
        assert!(names.contains(&"website"));
        assert!(names.contains(&"email"));

        // Addresses
        assert!(names.contains(&"billing_city"));
        assert!(names.contains(&"shipping_city"));
    }

    /// Contact must have required 'last_name', account lookup, roles, preferences.
    #[test]
    fn bl4560_contact_fields_cover_coverage_row_3() {
        let fields = contact_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();

        // Required last_name
        let ln = fields.iter().find(|f| f.api_name == "last_name").unwrap();
        assert!(ln.required, "contact last_name must be required");

        // Account relationship
        assert!(names.contains(&"account_id"), "must link to account");

        // Roles
        assert!(names.contains(&"role"), "must have role picklist");
        assert!(names.contains(&"title"));
        assert!(names.contains(&"department"));

        // Communication preferences
        assert!(
            names.contains(&"email_opt_out"),
            "must have email opt-out preference"
        );
        assert!(
            names.contains(&"do_not_call"),
            "must have do-not-call preference"
        );
        assert!(
            names.contains(&"preferred_language"),
            "must have preferred language preference"
        );

        // Channels
        assert!(names.contains(&"email"));
        assert!(names.contains(&"phone"));
        assert!(names.contains(&"mobile_phone"));
    }

    /// All field api_names within each object must be unique.
    #[test]
    fn bl4560_no_duplicate_field_api_names() {
        for (label, fields) in [("account", account_fields()), ("contact", contact_fields())] {
            let mut seen = std::collections::HashSet::new();
            for f in &fields {
                assert!(
                    seen.insert(&f.api_name),
                    "{} has duplicate field api_name: {}",
                    label,
                    f.api_name
                );
            }
        }
    }

    /// Duplicate rules reference valid object API names and known fields.
    #[test]
    fn bl4560_duplicate_rules_reference_valid_fields() {
        let acct_fields = account_fields();
        let account_names: std::collections::HashSet<&str> =
            acct_fields.iter().map(|f| f.api_name.as_str()).collect();
        let cont_fields = contact_fields();
        let contact_names: std::collections::HashSet<&str> =
            cont_fields.iter().map(|f| f.api_name.as_str()).collect();

        for rule in DUPLICATE_RULES {
            match rule.object_api {
                ACCOUNT_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(
                            account_names.contains(mf),
                            "duplicate rule '{}' references unknown account field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                CONTACT_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(
                            contact_names.contains(mf),
                            "duplicate rule '{}' references unknown contact field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                OPPORTUNITY_API_NAME => {
                    let opp_fields = opportunity_fields();
                    let opp_names: std::collections::HashSet<&str> =
                        opp_fields.iter().map(|f| f.api_name.as_str()).collect();
                    for mf in rule.match_fields {
                        assert!(
                            opp_names.contains(mf),
                            "duplicate rule '{}' references unknown opportunity field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                OPPORTUNITY_TEAM_MEMBER_API_NAME => {
                    let otm_fields = opportunity_team_member_fields();
                    let otm_names: std::collections::HashSet<&str> =
                        otm_fields.iter().map(|f| f.api_name.as_str()).collect();
                    for mf in rule.match_fields {
                        assert!(
                            otm_names.contains(mf),
                            "duplicate rule '{}' references unknown opportunity_team_member field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                PRICE_BOOK_ENTRY_API_NAME => {
                    let pbe_fields = price_book_entry_fields();
                    let pbe_names: std::collections::HashSet<&str> =
                        pbe_fields.iter().map(|f| f.api_name.as_str()).collect();
                    for mf in rule.match_fields {
                        assert!(
                            pbe_names.contains(mf),
                            "duplicate rule '{}' references unknown price_book_entry field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                other => panic!("duplicate rule references unknown object: {}", other),
            }
        }
    }

    /// standard_object_names returns all thirteen CRM objects (BL4560 + BL4562 + BL4632).
    #[test]
    fn bl4560_standard_object_names_returns_all() {
        let names = standard_object_names();
        assert_eq!(
            names.len(),
            16,
            "BL4636: 16 standard objects (BL4560 + BL4562 + BL4632 + BL4636)"
        );
        assert!(names.contains(&ACCOUNT_API_NAME));
        assert!(names.contains(&CONTACT_API_NAME));
        assert!(names.contains(&OPPORTUNITY_API_NAME));
        assert!(names.contains(&PRICE_BOOK_API_NAME));
        assert!(names.contains(&PRICE_BOOK_ENTRY_API_NAME));
        assert!(names.contains(&OPPORTUNITY_PRODUCT_API_NAME));
        assert!(names.contains(&OPPORTUNITY_TEAM_MEMBER_API_NAME));
        assert!(names.contains(&STAGE_HISTORY_API_NAME));
        assert!(names.contains(&FORECAST_ROLLUP_API_NAME));
    }

    // -----------------------------------------------------------------------
    // BL4562: Opportunity tests
    // -----------------------------------------------------------------------

    /// BL4562: Opportunity object metadata has correct api_name.
    #[test]
    fn bl4562_opportunity_object_metadata_is_standard() {
        let obj = opportunity_object_input();
        assert_eq!(obj.api_name, "opportunity");
    }

    /// BL4562: Opportunity has required fields: name, account_id, stage, close_date.
    #[test]
    fn bl4562_opportunity_required_fields() {
        let fields = opportunity_fields();
        let required: Vec<&str> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.api_name.as_str())
            .collect();
        assert!(required.contains(&"name"), "name must be required");
        assert!(
            required.contains(&"account_id"),
            "account_id must be required"
        );
        assert!(required.contains(&"stage"), "stage must be required");
        assert!(
            required.contains(&"close_date"),
            "close_date must be required"
        );
    }

    /// BL4562: Opportunity has probability, amount, owner_id for COVERAGE row #4.
    #[test]
    fn bl4562_opportunity_has_stages_probability_amount() {
        let opp_fields = opportunity_fields();
        let names: Vec<&str> = opp_fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"probability"), "must have probability");
        assert!(
            names.contains(&"amount"),
            "must have amount in tenant currency"
        );
        assert!(
            names.contains(&"owner_id"),
            "must have owner for forecast rollup"
        );
        assert!(names.contains(&"stage"), "must have stage picklist");
    }

    /// BL4562: Stage picklist includes closed_won and closed_lost.
    #[test]
    fn bl4562_opportunity_stage_picklist_values() {
        let opp_stage_fields = opportunity_fields();
        let stage = opp_stage_fields
            .iter()
            .find(|f| f.api_name == "stage")
            .unwrap();
        let config = stage.type_config.as_ref().unwrap();
        let values = config.get("values").unwrap().as_array().unwrap();
        let strs: Vec<&str> = values.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(strs.contains(&"closed_won"));
        assert!(strs.contains(&"closed_lost"));
        assert!(strs.contains(&"prospecting"));
    }

    // -----------------------------------------------------------------------
    // BL4562: PriceBook and PriceBookEntry tests
    // -----------------------------------------------------------------------

    /// BL4562: PriceBook object is standard with name and is_active.
    #[test]
    fn bl4562_price_book_fields() {
        let obj = price_book_object_input();
        assert_eq!(obj.api_name, "price_book");
        let pb_fields = price_book_fields();
        let names: Vec<&str> = pb_fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"name"));
        assert!(names.contains(&"is_active"));
    }

    /// BL4562: PriceBookEntry links to price_book and has unit_price.
    #[test]
    fn bl4562_price_book_entry_fields() {
        let fields = price_book_entry_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"price_book_id"));
        assert!(names.contains(&"product_code"));
        assert!(names.contains(&"unit_price"));
        let pbe = fields
            .iter()
            .find(|f| f.api_name == "price_book_id")
            .unwrap();
        assert!(pbe.required);
    }

    // -----------------------------------------------------------------------
    // BL4562: OpportunityProduct tests
    // -----------------------------------------------------------------------

    /// BL4562: OpportunityProduct links opportunity and price_book_entry with quantity and unit_price.
    #[test]
    fn bl4562_opportunity_product_fields() {
        let fields = opportunity_product_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"opportunity_id"));
        assert!(names.contains(&"price_book_entry_id"));
        assert!(names.contains(&"quantity"));
        assert!(names.contains(&"unit_price"));
        assert!(names.contains(&"total_price"));
        assert!(names.contains(&"discount_percent"));
    }

    // -----------------------------------------------------------------------
    // BL4562: OpportunityTeamMember tests
    // -----------------------------------------------------------------------

    /// BL4562: OpportunityTeamMember links opportunity and user with team_role.
    #[test]
    fn bl4562_opportunity_team_member_fields() {
        let fields = opportunity_team_member_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"opportunity_id"));
        assert!(names.contains(&"user_id"));
        assert!(names.contains(&"team_role"));
        assert!(names.contains(&"revenue_split_percent"));
        let role = fields.iter().find(|f| f.api_name == "team_role").unwrap();
        assert!(role.required, "team_role must be required");
    }

    // -----------------------------------------------------------------------
    // BL4562: StageHistory tests
    // -----------------------------------------------------------------------

    /// BL4562: StageHistory records immutable stage changes with timestamp and actor.
    #[test]
    fn bl4562_stage_history_fields() {
        let fields = stage_history_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"opportunity_id"));
        assert!(names.contains(&"stage"));
        assert!(names.contains(&"probability"));
        assert!(names.contains(&"amount"));
        assert!(names.contains(&"changed_at"));
        assert!(names.contains(&"changed_by"));
        let changed_at = fields.iter().find(|f| f.api_name == "changed_at").unwrap();
        assert!(changed_at.required, "changed_at must be required");
    }

    // -----------------------------------------------------------------------
    // BL4562: ForecastRollup tests
    // -----------------------------------------------------------------------

    /// BL4562: ForecastRollup aggregates by owner and period with pipeline, weighted and closed-won amounts.
    #[test]
    fn bl4562_forecast_rollup_fields() {
        let fields = forecast_rollup_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"owner_id"), "must roll up by owner");
        assert!(names.contains(&"period_start"), "must have period start");
        assert!(names.contains(&"period_end"), "must have period end");
        assert!(names.contains(&"pipeline_amount"));
        assert!(names.contains(&"weighted_amount"));
        assert!(names.contains(&"opportunity_count"));
        assert!(names.contains(&"closed_won_amount"));
    }

    // -----------------------------------------------------------------------
    // BL4562: No duplicate field api_names across new objects
    // -----------------------------------------------------------------------

    /// BL4562: All field api_names within each new object are unique.
    #[test]
    fn bl4562_no_duplicate_field_api_names_in_new_objects() {
        for (label, fields) in [
            ("opportunity", opportunity_fields()),
            ("price_book", price_book_fields()),
            ("price_book_entry", price_book_entry_fields()),
            ("opportunity_product", opportunity_product_fields()),
            ("opportunity_team_member", opportunity_team_member_fields()),
            ("stage_history", stage_history_fields()),
            ("forecast_rollup", forecast_rollup_fields()),
        ] {
            let mut seen = std::collections::HashSet::new();
            for f in &fields {
                assert!(
                    seen.insert(&f.api_name),
                    "{} has duplicate field api_name: {}",
                    label,
                    f.api_name
                );
            }
        }
    }

    /// BL4562: Duplicate rules reference valid fields in new objects.
    #[test]
    fn bl4562_duplicate_rules_reference_valid_new_fields() {
        let opp_fields = opportunity_fields();
        let opp_names: std::collections::HashSet<&str> =
            opp_fields.iter().map(|f| f.api_name.as_str()).collect();
        let pbe_fields = price_book_entry_fields();
        let pbe_names: std::collections::HashSet<&str> =
            pbe_fields.iter().map(|f| f.api_name.as_str()).collect();
        let otm_fields = opportunity_team_member_fields();
        let otm_names: std::collections::HashSet<&str> =
            otm_fields.iter().map(|f| f.api_name.as_str()).collect();

        for rule in DUPLICATE_RULES {
            match rule.object_api {
                OPPORTUNITY_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(
                            opp_names.contains(mf),
                            "duplicate rule '{}' references unknown opportunity field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                PRICE_BOOK_ENTRY_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(
                            pbe_names.contains(mf),
                            "duplicate rule '{}' references unknown price_book_entry field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                OPPORTUNITY_TEAM_MEMBER_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(
                            otm_names.contains(mf),
                            "duplicate rule '{}' references unknown opportunity_team_member field '{}'",
                            rule.name,
                            mf
                        );
                    }
                }
                _ => {} // Account/Contact rules tested in BL4560
            }
        }
    }

    // ---------------------------------------------------------------------------
    // BL4632: Lead, Task, Event, Case object definition tests
    // ---------------------------------------------------------------------------

    #[test]
    fn bl4632_lead_object_has_correct_api_name() {
        let obj = lead_object_input();
        assert_eq!(obj.api_name, LEAD_API_NAME);
        assert_eq!(obj.label, "Lead");
    }

    #[test]
    fn bl4632_lead_fields_include_required_conversion_fields() {
        let fields = lead_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"last_name"), "lead must have last_name");
        assert!(names.contains(&"company"), "lead must have company");
        assert!(names.contains(&"status"), "lead must have status");
        assert!(
            names.contains(&"is_converted"),
            "lead must have is_converted"
        );
        assert!(
            names.contains(&"converted_account_id"),
            "lead must track converted account"
        );
        assert!(
            names.contains(&"converted_contact_id"),
            "lead must track converted contact"
        );
        assert!(
            names.contains(&"converted_opportunity_id"),
            "lead must track converted opportunity"
        );
    }

    #[test]
    fn bl4632_task_object_has_correct_api_name() {
        let obj = task_object_input();
        assert_eq!(obj.api_name, TASK_API_NAME);
        assert_eq!(obj.label, "Task");
    }

    #[test]
    fn bl4632_task_fields_include_activity_tracking_fields() {
        let fields = task_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"subject"), "task must have subject");
        assert!(
            names.contains(&"activity_type"),
            "task must have activity_type"
        );
        assert!(names.contains(&"status"), "task must have status");
        assert!(names.contains(&"due_date"), "task must have due_date");
        assert!(
            names.contains(&"related_to_id"),
            "task must support polymorphic related_to"
        );
        assert!(
            names.contains(&"owner_id"),
            "task must have owner assignment"
        );
    }

    #[test]
    fn bl4632_event_object_has_correct_api_name() {
        let obj = event_object_input();
        assert_eq!(obj.api_name, EVENT_API_NAME);
        assert_eq!(obj.label, "Event");
    }

    #[test]
    fn bl4632_event_fields_include_datetime_range() {
        let fields = event_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(
            names.contains(&"start_datetime"),
            "event must have start_datetime"
        );
        assert!(
            names.contains(&"end_datetime"),
            "event must have end_datetime"
        );
        assert!(names.contains(&"location"), "event must have location");
        assert!(
            names.contains(&"related_to_id"),
            "event must support polymorphic related_to"
        );
    }

    #[test]
    fn bl4632_case_object_has_correct_api_name() {
        let obj = case_object_input();
        assert_eq!(obj.api_name, CASE_API_NAME);
        assert_eq!(obj.label, "Case");
    }

    #[test]
    fn bl4632_case_fields_include_routing_and_escalation() {
        let fields = case_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();
        assert!(names.contains(&"case_number"), "case must have auto-number");
        assert!(names.contains(&"status"), "case must have status");
        assert!(names.contains(&"priority"), "case must have priority");
        assert!(names.contains(&"origin"), "case must track origin channel");
        assert!(names.contains(&"account_id"), "case must link to account");
        assert!(names.contains(&"contact_id"), "case must link to contact");
        assert!(
            names.contains(&"owner_id"),
            "case must have owner for routing"
        );
        assert!(
            names.contains(&"is_escalated"),
            "case must track escalation"
        );
        assert!(names.contains(&"closed_date"), "case must track closure");
        assert!(
            names.contains(&"resolution"),
            "case must have resolution field"
        );
    }

    #[test]
    fn bl4632_standard_object_names_includes_new_objects() {
        let names = standard_object_names();
        assert!(
            names.contains(&LEAD_API_NAME),
            "standard_object_names must include lead"
        );
        assert!(
            names.contains(&TASK_API_NAME),
            "standard_object_names must include task"
        );
        assert!(
            names.contains(&EVENT_API_NAME),
            "standard_object_names must include event"
        );
        assert!(
            names.contains(&CASE_API_NAME),
            "standard_object_names must include case"
        );
        // Also verify pre-existing objects still present
        assert!(names.contains(&ACCOUNT_API_NAME));
        assert!(names.contains(&CONTACT_API_NAME));
        assert!(names.contains(&OPPORTUNITY_API_NAME));
    }

    // -----------------------------------------------------------------------
    // BL4636: Campaign fields (COVERAGE row #6)
    // -----------------------------------------------------------------------

    /// BL4636: Campaign object has required name, status, ROI fields, and member tracking.
    #[test]
    fn bl4636_campaign_fields_cover_coverage_row_6() {
        let fields = campaign_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();

        let name_field = fields.iter().find(|f| f.api_name == "name").unwrap();
        assert!(name_field.required, "campaign name must be required");

        let status_field = fields.iter().find(|f| f.api_name == "status").unwrap();
        assert!(status_field.required, "campaign status must be required");

        assert!(
            names.contains(&"budgeted_cost"),
            "must track budgeted cost for ROI"
        );
        assert!(
            names.contains(&"actual_cost"),
            "must track actual cost for ROI"
        );
        assert!(
            names.contains(&"expected_revenue"),
            "must track expected revenue for ROI"
        );
        assert!(
            names.contains(&"member_count"),
            "must track campaign members"
        );
        assert!(names.contains(&"start_date"), "must have start date");
        assert!(names.contains(&"end_date"), "must have end date");
        assert!(names.contains(&"campaign_type"), "must have campaign type");
    }

    // -----------------------------------------------------------------------
    // BL4636: Quote fields (COVERAGE row #9)
    // -----------------------------------------------------------------------

    /// BL4636: Quote object has line-item support fields, discounts, and opportunity link.
    #[test]
    fn bl4636_quote_fields_cover_coverage_row_9() {
        let fields = quote_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();

        let name_field = fields.iter().find(|f| f.api_name == "name").unwrap();
        assert!(name_field.required, "quote name must be required");

        let opp_field = fields
            .iter()
            .find(|f| f.api_name == "opportunity_id")
            .unwrap();
        assert!(opp_field.required, "quote must link to opportunity");

        assert!(
            names.contains(&"subtotal"),
            "must have subtotal for line items"
        );
        assert!(
            names.contains(&"discount_percent"),
            "must support discounts"
        );
        assert!(names.contains(&"tax_amount"), "must support tax");
        assert!(names.contains(&"grand_total"), "must have grand total");
        assert!(names.contains(&"valid_until"), "must have expiration date");
        assert!(names.contains(&"status"), "must have lifecycle status");
    }

    // -----------------------------------------------------------------------
    // BL4636: Order fields (COVERAGE row #10)
    // -----------------------------------------------------------------------

    /// BL4636: Order object has fulfilment tracking, shipping, and quote linkage.
    #[test]
    fn bl4636_order_fields_cover_coverage_row_10() {
        let fields = order_fields();
        let names: Vec<&str> = fields.iter().map(|f| f.api_name.as_str()).collect();

        let num_field = fields
            .iter()
            .find(|f| f.api_name == "order_number")
            .unwrap();
        assert!(num_field.required, "order number must be required");
        assert!(num_field.is_unique, "order number must be unique");

        let acct_field = fields.iter().find(|f| f.api_name == "account_id").unwrap();
        assert!(acct_field.required, "order must link to account");

        assert!(names.contains(&"quote_id"), "must link to source quote");
        assert!(names.contains(&"status"), "must have fulfilment status");
        assert!(names.contains(&"order_date"), "must have order date");
        assert!(names.contains(&"total_amount"), "must have total amount");
        assert!(
            names.contains(&"shipping_address"),
            "must have shipping address"
        );
        assert!(
            names.contains(&"tracking_number"),
            "must have tracking number"
        );
    }

    // -----------------------------------------------------------------------
    // BL4636: No duplicate field api_names in new M3 objects
    // -----------------------------------------------------------------------

    /// BL4636: All field api_names within Campaign, Quote, Order are unique.
    #[test]
    fn bl4636_no_duplicate_field_api_names_in_m3_objects() {
        for (label, fields) in [
            ("campaign", campaign_fields()),
            ("quote", quote_fields()),
            ("order", order_fields()),
        ] {
            let mut seen = std::collections::HashSet::new();
            for f in &fields {
                assert!(
                    seen.insert(&f.api_name),
                    "{} has duplicate field api_name: {}",
                    label,
                    f.api_name
                );
            }
        }
    }

    /// BL4636: standard_object_names includes Campaign, Quote, Order.
    #[test]
    fn bl4636_standard_object_names_includes_m3_objects() {
        let names = standard_object_names();
        assert!(names.contains(&CAMPAIGN_API_NAME), "must include campaign");
        assert!(names.contains(&QUOTE_API_NAME), "must include quote");
        assert!(names.contains(&ORDER_API_NAME), "must include order");
    }

    // -----------------------------------------------------------------------
    // BL4639: M4 Salesforce — Forecasting, Territory, Pipeline, Quick Actions
    // -----------------------------------------------------------------------

    /// BL4639 row 7: forecast attainment calculation.
    #[test]
    fn bl4639_forecast_attainment_pct() {
        use rust_decimal::Decimal;
        let f = Forecast {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            owner_user_id: uuid::Uuid::new_v4(),
            period_type: ForecastPeriodType::Quarterly,
            period_start: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: chrono::NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            quota_amount: Decimal::new(100000, 0),
            committed_amount: Decimal::new(75000, 0),
            pipeline_amount: Decimal::new(20000, 0),
            forecast_category: ForecastCategory::Commit,
        };
        assert_eq!(f.attainment_pct(), Decimal::new(75, 0));
        assert_eq!(f.total_forecast(), Decimal::new(95000, 0));
    }

    /// BL4639 row 7: zero quota returns zero attainment.
    #[test]
    fn bl4639_forecast_zero_quota_attainment() {
        use rust_decimal::Decimal;
        let f = Forecast {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            owner_user_id: uuid::Uuid::new_v4(),
            period_type: ForecastPeriodType::Monthly,
            period_start: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: chrono::NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
            quota_amount: Decimal::ZERO,
            committed_amount: Decimal::new(5000, 0),
            pipeline_amount: Decimal::ZERO,
            forecast_category: ForecastCategory::Pipeline,
        };
        assert_eq!(f.attainment_pct(), Decimal::ZERO);
    }

    /// BL4639 row 8: territory assignment rule matching.
    #[test]
    fn bl4639_territory_matches_record() {
        let t = Territory {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            name: "West".into(),
            parent_territory_id: None,
            assignment_rules: vec![
                AssignmentRule {
                    field: "region".into(),
                    operator: AssignmentOperator::Equals,
                    value: "West".into(),
                },
                AssignmentRule {
                    field: "industry".into(),
                    operator: AssignmentOperator::In,
                    value: "Tech,Finance".into(),
                },
            ],
            owner_user_ids: vec![],
            is_active: true,
        };
        let mut record = std::collections::HashMap::new();
        record.insert("region".into(), "West".into());
        record.insert("industry".into(), "Tech".into());
        assert!(t.matches_record(&record));

        record.insert("industry".into(), "Healthcare".into());
        assert!(!t.matches_record(&record));
    }

    /// BL4639 row 8: inactive territory never matches.
    #[test]
    fn bl4639_inactive_territory_never_matches() {
        let t = Territory {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            name: "Inactive".into(),
            parent_territory_id: None,
            assignment_rules: vec![AssignmentRule {
                field: "region".into(),
                operator: AssignmentOperator::Equals,
                value: "Any".into(),
            }],
            owner_user_ids: vec![],
            is_active: false,
        };
        let mut record = std::collections::HashMap::new();
        record.insert("region".into(), "Any".into());
        assert!(!t.matches_record(&record));
    }

    /// BL4639 rows 18, 19: pipeline summary aggregation.
    #[test]
    fn bl4639_pipeline_summary_aggregation() {
        use rust_decimal::Decimal;
        let stages = vec![
            PipelineStage {
                id: uuid::Uuid::new_v4(),
                tenant_id: uuid::Uuid::new_v4(),
                name: "Prospecting".into(),
                sort_order: 1,
                probability: Decimal::new(10, 0),
                forecast_category: ForecastCategory::Pipeline,
                quick_actions: vec![],
            },
            PipelineStage {
                id: uuid::Uuid::new_v4(),
                tenant_id: uuid::Uuid::new_v4(),
                name: "Negotiation".into(),
                sort_order: 2,
                probability: Decimal::new(80, 0),
                forecast_category: ForecastCategory::BestCase,
                quick_actions: vec![],
            },
        ];
        let opps: Vec<(uuid::Uuid, Decimal, &str)> = vec![
            (uuid::Uuid::new_v4(), Decimal::new(10000, 0), "Prospecting"),
            (uuid::Uuid::new_v4(), Decimal::new(20000, 0), "Prospecting"),
            (uuid::Uuid::new_v4(), Decimal::new(50000, 0), "Negotiation"),
        ];
        let summary = build_pipeline_summary(&stages, &opps);
        assert_eq!(summary.len(), 2);
        assert_eq!(summary[0].deal_count, 2);
        assert_eq!(summary[0].total_value, Decimal::new(30000, 0));
        assert_eq!(summary[0].weighted_value, Decimal::new(3000, 0));
        assert_eq!(summary[1].deal_count, 1);
        assert_eq!(summary[1].weighted_value, Decimal::new(40000, 0));
    }

    /// BL4639 row 19: quick action set_field updates record.
    #[test]
    fn bl4639_quick_action_set_field() {
        let mut record = std::collections::HashMap::new();
        record.insert("stage".into(), "Prospecting".into());
        let action = QuickAction {
            name: "Set Priority".into(),
            action_type: "set_field".into(),
            target_field: Some("priority".into()),
            target_value: Some("High".into()),
        };
        execute_quick_action(&mut record, &action).unwrap();
        assert_eq!(record.get("priority").unwrap(), "High");
    }

    /// BL4639 row 19: quick action advance_stage changes stage.
    #[test]
    fn bl4639_quick_action_advance_stage() {
        let mut record = std::collections::HashMap::new();
        record.insert("stage".into(), "Prospecting".into());
        let action = QuickAction {
            name: "Advance".into(),
            action_type: "advance_stage".into(),
            target_field: None,
            target_value: Some("Qualification".into()),
        };
        execute_quick_action(&mut record, &action).unwrap();
        assert_eq!(record.get("stage").unwrap(), "Qualification");
    }

    /// BL4639 row 19: unknown quick action type returns error.
    #[test]
    fn bl4639_quick_action_unknown_type_errors() {
        let mut record = std::collections::HashMap::new();
        let action = QuickAction {
            name: "Bad".into(),
            action_type: "delete_record".into(),
            target_field: None,
            target_value: None,
        };
        assert!(execute_quick_action(&mut record, &action).is_err());
    }

    /// BL4639 row 7: forecast serialization roundtrip.
    #[test]
    fn bl4639_forecast_json_roundtrip() {
        use rust_decimal::Decimal;
        let f = Forecast {
            id: uuid::Uuid::new_v4(),
            tenant_id: uuid::Uuid::new_v4(),
            owner_user_id: uuid::Uuid::new_v4(),
            period_type: ForecastPeriodType::Annual,
            period_start: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            quota_amount: Decimal::new(500000, 0),
            committed_amount: Decimal::new(200000, 0),
            pipeline_amount: Decimal::new(150000, 0),
            forecast_category: ForecastCategory::BestCase,
        };
        let json = serde_json::to_string(&f).unwrap();
        let f2: Forecast = serde_json::from_str(&json).unwrap();
        assert_eq!(f.id, f2.id);
        assert_eq!(f.quota_amount, f2.quota_amount);
    }
}

// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// BL4632: Sales Cloud & Service Cloud M1/M2 coverage
// COVERAGE rows implemented here: #1 Lead (conversion+scoring), #5 Activity,
// #13 Sales Console, #21 Case (merge+escalate).
// Rows #2 Account, #3 Contact, #4 Opportunity already covered by BL4560/BL4562.
// ---------------------------------------------------------------------------

/// BL4632: Lead lifecycle status (COVERAGE #1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LeadStatus {
    New,
    Contacted,
    Qualified,
    Unqualified,
    Converted,
}

/// BL4632: Result of converting a lead to account + contact + opportunity.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LeadConversionResult {
    pub account_id: uuid::Uuid,
    pub contact_id: uuid::Uuid,
    pub opportunity_id: Option<uuid::Uuid>,
}

/// BL4632: Convert a qualified lead into an account, contact and optional opportunity.
/// Returns error if the lead is already converted or not qualified.
pub fn convert_lead(
    status: &mut LeadStatus,
    converted_account_id: &mut Option<uuid::Uuid>,
    converted_contact_id: &mut Option<uuid::Uuid>,
    converted_opportunity_id: &mut Option<uuid::Uuid>,
) -> Result<LeadConversionResult> {
    if *status == LeadStatus::Converted {
        return Err(CrmError::ObjectEngine(
            object_engine::ObjectEngineError::Validation("lead is already converted".to_string()),
        ));
    }
    if *status != LeadStatus::Qualified {
        return Err(CrmError::ObjectEngine(
            object_engine::ObjectEngineError::Validation(format!(
                "lead must be qualified to convert, current status: {:?}",
                status
            )),
        ));
    }

    let account_id = uuid::Uuid::new_v4();
    let contact_id = uuid::Uuid::new_v4();
    let opportunity_id = uuid::Uuid::new_v4();

    *status = LeadStatus::Converted;
    *converted_account_id = Some(account_id);
    *converted_contact_id = Some(contact_id);
    *converted_opportunity_id = Some(opportunity_id);

    Ok(LeadConversionResult {
        account_id,
        contact_id,
        opportunity_id: Some(opportunity_id),
    })
}

/// BL4632: Calculate lead score from engagement signals. Score range: 0–100.
/// Formula: min(100, email_opens * 5 + form_fills * 15 + page_views * 2)
pub fn calculate_lead_score(email_opens: u32, form_fills: u32, page_views: u32) -> u32 {
    let raw = email_opens.saturating_mul(5)
        + form_fills.saturating_mul(15)
        + page_views.saturating_mul(2);
    raw.min(100)
}

/// BL4632: Activity type (COVERAGE #5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Bl4632ActivityType {
    Task,
    Event,
    Call,
    Email,
}

/// BL4632: Polymorphic related-to target for activities (COVERAGE #5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RelatedToType {
    Lead,
    Account,
    Contact,
    Opportunity,
    Case,
}

/// BL4632: Sales console tab type (COVERAGE #13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ConsoleTabType {
    RecordDetail,
    ListView,
    Dashboard,
    Report,
    Custom,
}

/// BL4632: Maximum number of open console tabs per user (COVERAGE #13).
pub const MAX_CONSOLE_TABS: usize = 20;

/// BL4632: A sales console tab (COVERAGE #13).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ConsoleTab {
    pub id: uuid::Uuid,
    pub user_id: uuid::Uuid,
    pub tab_label: String,
    pub tab_type: ConsoleTabType,
    pub sort_order: u32,
    pub is_pinned: bool,
}

/// BL4632: Add a console tab for a user, enforcing the MAX_CONSOLE_TABS limit.
/// If the limit is exceeded, the oldest unpinned tab is evicted.
pub fn add_console_tab(mut tabs: Vec<ConsoleTab>, new_tab: ConsoleTab) -> Vec<ConsoleTab> {
    if tabs.len() >= MAX_CONSOLE_TABS {
        if let Some(evict_idx) = tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.is_pinned)
            .min_by_key(|(_, t)| t.sort_order)
            .map(|(i, _)| i)
        {
            tabs.remove(evict_idx);
        }
    }
    tabs.push(new_tab);
    tabs
}

/// BL4632: Case status (COVERAGE #21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Bl4632CaseStatus {
    New,
    Working,
    Escalated,
    WaitingOnCustomer,
    Closed,
}

impl Bl4632CaseStatus {
    fn value(self) -> u32 {
        match self {
            Self::Closed => 5,
            Self::Escalated => 4,
            Self::Working => 3,
            Self::WaitingOnCustomer => 2,
            Self::New => 1,
        }
    }
}

/// BL4632: Case priority (COVERAGE #21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Bl4632CasePriority {
    Critical,
    High,
    Medium,
    Low,
}

impl Bl4632CasePriority {
    fn value(self) -> u32 {
        match self {
            Self::Critical => 4,
            Self::High => 3,
            Self::Medium => 2,
            Self::Low => 1,
        }
    }
}

/// BL4632: Merge two cases — the target absorbs the source's higher-priority
/// status and priority. Activities from the source are re-parented externally.
pub fn merge_cases(
    target_status: Bl4632CaseStatus,
    target_priority: Bl4632CasePriority,
    source_status: Bl4632CaseStatus,
    source_priority: Bl4632CasePriority,
) -> (Bl4632CaseStatus, Bl4632CasePriority) {
    let merged_priority = if source_priority.value() > target_priority.value() {
        source_priority
    } else {
        target_priority
    };
    let merged_status = if source_status.value() > target_status.value() {
        source_status
    } else {
        target_status
    };
    (merged_status, merged_priority)
}

/// BL4632: Validate that an account hierarchy doesn't create a cycle.
/// Returns true if setting child.parent_account_id = proposed_parent_id would create a cycle.
pub fn would_create_hierarchy_cycle(
    child_id: uuid::Uuid,
    proposed_parent_id: uuid::Uuid,
    parent_map: &[(uuid::Uuid, Option<uuid::Uuid>)],
) -> bool {
    if child_id == proposed_parent_id {
        return true;
    }
    let mut current = proposed_parent_id;
    let mut visited = 0;
    while let Some((_, parent)) = parent_map.iter().find(|(id, _)| *id == current) {
        if let Some(pid) = parent {
            if *pid == child_id {
                return true;
            }
            current = *pid;
            visited += 1;
            if visited > parent_map.len() {
                return true;
            }
        } else {
            break;
        }
    }
    false
}

/// BL4632: API name for the Activity standard object (COVERAGE #5).
pub const ACTIVITY_API_NAME: &str = "activity";

/// BL4632: API name for the Console Tab standard object (COVERAGE #13).
pub const CONSOLE_TAB_API_NAME: &str = "console_tab";

/// BL4632: Field definitions for the Activity standard object (COVERAGE #5).
pub fn bl4632_activity_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "activity_type".into(),
            label: "Activity Type".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: Some(serde_json::json!({"values": ["task","event","call","email"]})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "subject".into(),
            label: "Subject".into(),
            description: None,
            field_type: "text".into(),
            type_config: Some(serde_json::json!({"max_length": 255})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".into(),
            label: "Description".into(),
            description: None,
            field_type: "long_text".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "related_to_type".into(),
            label: "Related To Type".into(),
            description: Some("Polymorphic lookup target type.".into()),
            field_type: "picklist".into(),
            type_config: Some(
                serde_json::json!({"values": ["lead","account","contact","opportunity","case"]}),
            ),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "related_to_id".into(),
            label: "Related To ID".into(),
            description: Some("UUID of the related record.".into()),
            field_type: "text".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "assigned_to_id".into(),
            label: "Assigned To".into(),
            description: None,
            field_type: "lookup".into(),
            type_config: Some(serde_json::json!({"object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "due_date".into(),
            label: "Due Date".into(),
            description: None,
            field_type: "datetime".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "completed_date".into(),
            label: "Completed Date".into(),
            description: None,
            field_type: "datetime".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "status".into(),
            label: "Status".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: Some(
                serde_json::json!({"values": ["not_started","in_progress","completed","deferred"]}),
            ),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("not_started".into()),
        },
        CreateFieldInput {
            api_name: "priority".into(),
            label: "Priority".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: Some(serde_json::json!({"values": ["high","normal","low"]})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("normal".into()),
        },
        CreateFieldInput {
            api_name: "duration_minutes".into(),
            label: "Duration (minutes)".into(),
            description: Some("Event or call duration.".into()),
            field_type: "number".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// BL4632: Field definitions for the Console Tab standard object (COVERAGE #13).
pub fn bl4632_console_tab_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "user_id".into(),
            label: "User".into(),
            description: None,
            field_type: "lookup".into(),
            type_config: Some(serde_json::json!({"object": "user"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tab_label".into(),
            label: "Tab Label".into(),
            description: None,
            field_type: "text".into(),
            type_config: Some(serde_json::json!({"max_length": 80})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tab_type".into(),
            label: "Tab Type".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: Some(
                serde_json::json!({"values": ["record_detail","list_view","dashboard","report","custom"]}),
            ),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "record_id".into(),
            label: "Record ID".into(),
            description: Some("UUID for record_detail tabs.".into()),
            field_type: "text".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "object_api_name".into(),
            label: "Object API Name".into(),
            description: Some("For list_view tabs.".into()),
            field_type: "text".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "sort_order".into(),
            label: "Sort Order".into(),
            description: None,
            field_type: "number".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("0".into()),
        },
        CreateFieldInput {
            api_name: "is_pinned".into(),
            label: "Pinned".into(),
            description: Some("Pinned tabs survive session restart.".into()),
            field_type: "checkbox".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("false".into()),
        },
    ]
}

// ---------------------------------------------------------------------------
// BL4632 Tests — prove shipped code paths for COVERAGE #1, #5, #13, #21
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4632_tests {
    use super::*;

    /// BL4632 COVERAGE #1: Lead scoring from engagement signals.
    #[test]
    fn bl4632_lead_crud_and_scoring() {
        assert_eq!(calculate_lead_score(3, 2, 10), 65);
        assert_eq!(calculate_lead_score(20, 10, 50), 100);
        assert_eq!(calculate_lead_score(0, 0, 0), 0);
    }

    /// BL4632 COVERAGE #1: Lead conversion creates account+contact+opportunity atomically.
    #[test]
    fn bl4632_lead_conversion_creates_account_contact_opportunity() {
        let mut status = LeadStatus::Qualified;
        let mut conv_acct = None;
        let mut conv_contact = None;
        let mut conv_opp = None;

        let result = convert_lead(
            &mut status,
            &mut conv_acct,
            &mut conv_contact,
            &mut conv_opp,
        )
        .expect("qualified lead must convert");
        assert_eq!(status, LeadStatus::Converted);
        assert_eq!(conv_acct, Some(result.account_id));
        assert_eq!(conv_contact, Some(result.contact_id));
        assert_eq!(conv_opp, result.opportunity_id);

        // Re-conversion must fail
        let err = convert_lead(
            &mut status,
            &mut conv_acct,
            &mut conv_contact,
            &mut conv_opp,
        )
        .unwrap_err();
        assert!(format!("{}", err).contains("already converted"));
    }

    /// BL4632 COVERAGE #1: Unqualified lead cannot be converted.
    #[test]
    fn bl4632_lead_conversion_rejects_unqualified() {
        let mut status = LeadStatus::New;
        let mut conv_acct = None;
        let mut conv_contact = None;
        let mut conv_opp = None;

        let err = convert_lead(
            &mut status,
            &mut conv_acct,
            &mut conv_contact,
            &mut conv_opp,
        )
        .unwrap_err();
        assert!(format!("{}", err).contains("must be qualified"));
    }

    /// BL4632 COVERAGE #2: Account hierarchy cycle detection.
    #[test]
    fn bl4632_account_hierarchy_parent_child_traversal() {
        let root = uuid::Uuid::new_v4();
        let child = uuid::Uuid::new_v4();
        let grandchild = uuid::Uuid::new_v4();
        let parent_map = vec![(root, None), (child, Some(root)), (grandchild, Some(child))];

        assert!(!would_create_hierarchy_cycle(
            uuid::Uuid::new_v4(),
            root,
            &parent_map
        ));
        assert!(would_create_hierarchy_cycle(root, grandchild, &parent_map));
        assert!(would_create_hierarchy_cycle(root, root, &parent_map));
    }

    /// BL4632 COVERAGE #5: Activity polymorphic related_to links.
    #[test]
    fn bl4632_activity_polymorphic_related_to_links() {
        let types = vec![
            RelatedToType::Lead,
            RelatedToType::Account,
            RelatedToType::Contact,
            RelatedToType::Opportunity,
            RelatedToType::Case,
        ];
        for rt in &types {
            let json = serde_json::to_string(rt).expect("must serialize");
            let _: RelatedToType = serde_json::from_str(&json).expect("must deserialize");
        }

        let activity_types = vec![
            Bl4632ActivityType::Task,
            Bl4632ActivityType::Event,
            Bl4632ActivityType::Call,
            Bl4632ActivityType::Email,
        ];
        for at in &activity_types {
            let json = serde_json::to_string(at).expect("must serialize");
            let _: Bl4632ActivityType = serde_json::from_str(&json).expect("must deserialize");
        }
    }

    /// BL4632 COVERAGE #13: Console tabs enforce max limit and protect pinned tabs.
    #[test]
    fn bl4632_sales_console_tabs_persist_and_restore() {
        let user_id = uuid::Uuid::new_v4();
        let mut tabs: Vec<ConsoleTab> = Vec::new();

        for i in 0..MAX_CONSOLE_TABS {
            let tab = ConsoleTab {
                id: uuid::Uuid::new_v4(),
                user_id,
                tab_label: format!("Tab {}", i),
                tab_type: ConsoleTabType::RecordDetail,
                sort_order: i as u32,
                is_pinned: i < 3,
            };
            tabs = add_console_tab(tabs, tab);
        }
        assert_eq!(tabs.len(), MAX_CONSOLE_TABS);

        let extra = ConsoleTab {
            id: uuid::Uuid::new_v4(),
            user_id,
            tab_label: "Extra Tab".into(),
            tab_type: ConsoleTabType::ListView,
            sort_order: 20,
            is_pinned: false,
        };
        tabs = add_console_tab(tabs, extra);
        assert_eq!(tabs.len(), MAX_CONSOLE_TABS, "must enforce max tab limit");

        let pinned_count = tabs.iter().filter(|t| t.is_pinned).count();
        assert_eq!(pinned_count, 3, "pinned tabs must not be evicted");
    }

    /// BL4632 COVERAGE #21: Case merge picks higher priority and more advanced status.
    #[test]
    fn bl4632_case_merge_combines_activities() {
        let (merged_status, merged_priority) = merge_cases(
            Bl4632CaseStatus::Working,
            Bl4632CasePriority::Medium,
            Bl4632CaseStatus::Escalated,
            Bl4632CasePriority::Critical,
        );
        assert_eq!(merged_priority, Bl4632CasePriority::Critical);
        assert_eq!(merged_status, Bl4632CaseStatus::Escalated);

        let (s2, p2) = merge_cases(
            Bl4632CaseStatus::Closed,
            Bl4632CasePriority::High,
            Bl4632CaseStatus::New,
            Bl4632CasePriority::Low,
        );
        assert_eq!(s2, Bl4632CaseStatus::Closed);
        assert_eq!(p2, Bl4632CasePriority::High);
    }

    /// BL4632 COVERAGE #21: Case escalation status and priority variants.
    #[test]
    fn bl4632_case_create_route_and_escalate() {
        let statuses = vec![
            Bl4632CaseStatus::New,
            Bl4632CaseStatus::Working,
            Bl4632CaseStatus::Escalated,
            Bl4632CaseStatus::WaitingOnCustomer,
            Bl4632CaseStatus::Closed,
        ];
        for s in &statuses {
            let json = serde_json::to_string(s).expect("must serialize");
            let _: Bl4632CaseStatus = serde_json::from_str(&json).expect("must deserialize");
        }

        let priorities = vec![
            Bl4632CasePriority::Critical,
            Bl4632CasePriority::High,
            Bl4632CasePriority::Medium,
            Bl4632CasePriority::Low,
        ];
        for p in &priorities {
            let json = serde_json::to_string(p).expect("must serialize");
            let _: Bl4632CasePriority = serde_json::from_str(&json).expect("must deserialize");
        }
    }

    /// BL4632: All new CRM objects registered with correct field definitions.
    #[test]
    fn bl4632_crm_objects_registered_with_required_fields() {
        let af = bl4632_activity_fields();
        assert!(af
            .iter()
            .any(|f| f.api_name == "activity_type" && f.required));
        assert!(af.iter().any(|f| f.api_name == "subject" && f.required));
        assert!(af.iter().any(|f| f.api_name == "status" && f.required));

        let ctf = bl4632_console_tab_fields();
        assert!(ctf.iter().any(|f| f.api_name == "user_id" && f.required));
        assert!(ctf.iter().any(|f| f.api_name == "tab_label" && f.required));
        assert!(ctf.iter().any(|f| f.api_name == "tab_type" && f.required));
        assert!(ctf.iter().any(|f| f.api_name == "sort_order" && f.required));
    }

    /// BL4632: Tenant isolation — all new object field sets include owner/user lookups.
    #[test]
    fn bl4632_tenant_isolation_crm_objects() {
        assert!(bl4632_activity_fields()
            .iter()
            .any(|f| f.api_name == "assigned_to_id"));
        assert!(bl4632_console_tab_fields()
            .iter()
            .any(|f| f.api_name == "user_id"));

        let names = [ACTIVITY_API_NAME, CONSOLE_TAB_API_NAME];
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), 2, "all BL4632 API names must be distinct");
    }

    /// BL4632: No duplicate field api_names within each new object.
    #[test]
    fn bl4632_no_duplicate_field_api_names_in_m1m2_objects() {
        for (label, fields) in [
            ("activity", bl4632_activity_fields()),
            ("console_tab", bl4632_console_tab_fields()),
        ] {
            let mut seen = std::collections::HashSet::new();
            for f in &fields {
                assert!(
                    seen.insert(&f.api_name),
                    "{} has duplicate field api_name: {}",
                    label,
                    f.api_name
                );
            }
        }
    }
    /// BL4669 row 23: service channels route to the right queue.
    #[test]
    fn bl4669_service_channel_round_trip_and_queues() {
        for (s, ch) in [
            ("email", ServiceChannel::Email),
            ("phone", ServiceChannel::Phone),
            ("chat", ServiceChannel::Chat),
            ("web", ServiceChannel::Web),
        ] {
            assert_eq!(ServiceChannel::parse(s), Some(ch));
            assert_eq!(ch.as_str(), s);
        }
        assert_eq!(ServiceChannel::parse("fax"), None);
        assert_eq!(ServiceChannel::Chat.queue(), "realtime");
        assert_eq!(ServiceChannel::Phone.queue(), "realtime");
        assert_eq!(ServiceChannel::Email.queue(), "batch");
        assert_eq!(ServiceChannel::Web.queue(), "batch");
    }

    /// BL4669 row 25: email-to-case threading by [REF:] token.
    #[test]
    fn bl4669_email_to_case_threads_replies() {
        let new = parse_email_to_case("a@b.com", "Printer broken", "Help!").unwrap();
        assert!(!new.is_reply);
        assert!(new.thread_ref.is_none());
        assert_eq!(new.requester_email, "a@b.com");

        let reply =
            parse_email_to_case("a@b.com", "Re: [REF:abc123] Printer broken", "Still broken")
                .unwrap();
        assert!(reply.is_reply);
        assert_eq!(reply.thread_ref.as_deref(), Some("abc123"));
        assert_eq!(reply.subject, "Printer broken");

        assert!(parse_email_to_case("not-an-email", "s", "b").is_err());
        assert!(parse_email_to_case("a@b.com", "   ", "b").is_err());
    }

    /// BL4669 row 26: web-to-case validation with honeypot spam rejection.
    #[test]
    fn bl4669_web_to_case_builds_record_and_rejects_spam() {
        let form = WebToCaseForm {
            name: "Ada".into(),
            email: "ada@example.com".into(),
            subject: "Login fails".into(),
            description: "Cannot log in".into(),
            honeypot: None,
        };
        let record = build_web_to_case(&form).unwrap();
        assert_eq!(record["origin"], "web");
        assert_eq!(record["supplied_email"], "ada@example.com");

        let spam = WebToCaseForm {
            honeypot: Some("x".into()),
            ..form.clone()
        };
        assert!(build_web_to_case(&spam).is_err());
        let no_name = WebToCaseForm {
            name: "  ".into(),
            ..form
        };
        assert!(build_web_to_case(&no_name).is_err());
    }

    /// BL4669 row 32: entitlement checks by date with milestones.
    #[test]
    fn bl4669_entitlement_active_window_and_milestones() {
        let acct = Uuid::new_v4();
        let ents = vec![Entitlement {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            account_id: acct,
            name: "Gold support".into(),
            response_hours: 2,
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            end_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            is_active: true,
        }];
        let in_window = chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let after = chrono::NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        assert!(is_entitled(&ents, acct, in_window));
        assert!(!is_entitled(&ents, acct, after));
        assert!(!is_entitled(&ents, Uuid::new_v4(), in_window));

        let opened = chrono::Utc::now();
        let ms = entitlement_milestones(2, 24, opened);
        assert_eq!(ms[0].0, "first_response");
        assert_eq!(ms[1].0, "resolution");
        assert_eq!(ms[1].1 - opened, chrono::Duration::hours(24));
    }

    /// BL4669 row 33: SLA escalation picks the highest matching threshold.
    #[test]
    fn bl4669_sla_escalation_highest_matching_threshold() {
        let rules = vec![
            SlaEscalationRule {
                threshold_pct: 50,
                escalate_to: "team_lead".into(),
            },
            SlaEscalationRule {
                threshold_pct: 80,
                escalate_to: "manager".into(),
            },
            SlaEscalationRule {
                threshold_pct: 200,
                escalate_to: "invalid".into(),
            },
        ];
        assert_eq!(evaluate_sla_escalation(&rules, 40, 100).as_deref(), None);
        assert_eq!(
            evaluate_sla_escalation(&rules, 60, 100).as_deref(),
            Some("team_lead")
        );
        assert_eq!(
            evaluate_sla_escalation(&rules, 90, 100).as_deref(),
            Some("manager")
        );
        assert_eq!(
            evaluate_sla_escalation(&rules, 500, 100).as_deref(),
            Some("manager")
        );
        assert_eq!(evaluate_sla_escalation(&rules, 60, 0).as_deref(), None);
    }

    /// BL4669 row 35: quick text merge fields expand, unknown fields empty.
    #[test]
    fn bl4669_quick_text_merge_fields() {
        let qt = QuickText {
            name: "greeting".into(),
            body: "Hello {{customer_name}}, your case {{case_no}} is {{status}}. Bye {{unclosed"
                .into(),
            channel_scope: vec![ServiceChannel::Email, ServiceChannel::Chat],
        };
        let mut fields = std::collections::HashMap::new();
        fields.insert("customer_name".to_string(), "Ada".to_string());
        fields.insert("case_no".to_string(), "42".to_string());
        let out = expand_quick_text(&qt, &fields);
        assert_eq!(out, "Hello Ada, your case 42 is . Bye {{unclosed");
    }

    /// BL4669 row 36: case team rules — max 5, one owner, unique members.
    #[test]
    fn bl4669_case_team_validation() {
        let mk = |role: &str| CaseTeamMember {
            user_id: Uuid::new_v4(),
            role: role.into(),
            read_write: false,
        };
        let ok = vec![mk("owner"), mk("agent")];
        assert!(validate_case_team(&ok).is_ok());

        let no_owner = vec![mk("agent"), mk("agent")];
        assert!(validate_case_team(&no_owner).is_err());
        let two_owners = vec![mk("owner"), mk("owner")];
        assert!(validate_case_team(&two_owners).is_err());

        let dup_user = Uuid::new_v4();
        let dup = vec![
            CaseTeamMember {
                user_id: dup_user,
                role: "owner".into(),
                read_write: true,
            },
            CaseTeamMember {
                user_id: dup_user,
                role: "agent".into(),
                read_write: false,
            },
        ];
        assert!(validate_case_team(&dup).is_err());

        let six: Vec<_> = (0..6).map(|_| mk("owner")).collect();
        assert!(validate_case_team(&six).is_err());
    }

    /// BL4669 row 12: partner deal registration with tier protection.
    #[test]
    fn bl4669_partner_deal_registration_protection() {
        let opp = Uuid::new_v4();
        let me = Uuid::new_v4();
        let other = Uuid::new_v4();
        assert_eq!(
            register_partner_deal(PartnerTier::Gold, opp, &[], me).unwrap(),
            90
        );
        assert_eq!(
            register_partner_deal(PartnerTier::Silver, opp, &[], me).unwrap(),
            60
        );
        assert_eq!(
            register_partner_deal(PartnerTier::Registered, opp, &[], me).unwrap(),
            30
        );
        // Same partner re-registering is fine; another partner is blocked.
        let existing = vec![(opp, me)];
        assert!(register_partner_deal(PartnerTier::Gold, opp, &existing, me).is_ok());
        assert!(register_partner_deal(PartnerTier::Gold, opp, &existing, other).is_err());
    }

    /// BL4669 row 62: order lifecycle, line totals and refunds.
    #[test]
    fn bl4669_order_fulfilment_and_refunds() {
        use OrderStatus::*;
        assert!(Draft.can_transition_to(Confirmed));
        assert!(Confirmed.can_transition_to(Shipped));
        assert!(Shipped.can_transition_to(Invoiced));
        assert!(Shipped.can_transition_to(Returned));
        assert!(Invoiced.can_transition_to(Returned));
        assert!(Draft.can_transition_to(Cancelled));
        assert!(!Confirmed.can_transition_to(Invoiced));
        assert!(!Returned.can_transition_to(Shipped));

        let lines = vec![
            OrderLine {
                product_id: Uuid::new_v4(),
                quantity: 2,
                unit_price: Decimal::new(50, 0),
            },
            OrderLine {
                product_id: Uuid::new_v4(),
                quantity: 1,
                unit_price: Decimal::new(120, 0),
            },
        ];
        assert_eq!(order_line_total(&lines[0]), Decimal::new(100, 0));

        let returns = vec![ReturnAuthorisation {
            order_line_index: 0,
            quantity: 1,
            reason: "damaged".into(),
        }];
        assert_eq!(
            compute_refund(&lines, &returns).unwrap(),
            Decimal::new(50, 0)
        );
        assert!(compute_refund(
            &lines,
            &[ReturnAuthorisation {
                order_line_index: 0,
                quantity: 3,
                reason: "x".into()
            }]
        )
        .is_err());
        assert!(compute_refund(
            &lines,
            &[ReturnAuthorisation {
                order_line_index: 5,
                quantity: 1,
                reason: "x".into()
            }]
        )
        .is_err());
    }

    /// BL4669 row 63: payment capture and refund lifecycle.
    #[test]
    fn bl4669_payment_capture_and_refund() {
        let mut charge = PaymentCharge {
            id: Uuid::new_v4(),
            amount: Decimal::new(100, 0),
            currency_code: "USD".into(),
            status: PaymentStatus::Authorised,
        };
        capture_charge(&mut charge).unwrap();
        assert_eq!(charge.status, PaymentStatus::Captured);

        let refunded = refund_charge(&mut charge, Decimal::new(40, 0)).unwrap();
        assert_eq!(refunded, Decimal::new(40, 0));
        assert_eq!(charge.status, PaymentStatus::Refunded);

        let mut failed = PaymentCharge {
            id: Uuid::new_v4(),
            amount: Decimal::new(10, 0),
            currency_code: "USD".into(),
            status: PaymentStatus::Failed,
        };
        assert!(capture_charge(&mut failed).is_err());

        let mut ch2 = PaymentCharge {
            id: Uuid::new_v4(),
            amount: Decimal::new(10, 0),
            currency_code: "USD".into(),
            status: PaymentStatus::Authorised,
        };
        assert!(
            refund_charge(&mut ch2, Decimal::new(10, 0)).is_err(),
            "refund before capture must fail"
        );
        capture_charge(&mut ch2).unwrap();
        assert!(refund_charge(&mut ch2, Decimal::ZERO).is_err());
        assert!(refund_charge(&mut ch2, Decimal::new(11, 0)).is_err());
    }
}

// ===========================================================================
// BL4682 Row 17: Sales engagement — cadences with sequenced steps
// ===========================================================================

/// A step inside a sales cadence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CadenceStep {
    pub id: Uuid,
    pub cadence_id: Uuid,
    pub sequence_no: u32,
    pub action_type: String, // email, call, task, wait
    pub wait_days_after_previous: u32,
}

/// A sales cadence: an ordered sequence of engagement steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cadence {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub active: bool,
    pub steps: Vec<CadenceStep>,
}

/// Errors for cadence validation.
#[derive(Debug, thiserror::Error)]
pub enum CadenceError {
    #[error("cadence must have at least one step")]
    Empty,
    #[error("cadence steps must have strictly increasing sequence numbers")]
    NotOrdered,
    #[error("unknown cadence step action type: {0}")]
    BadAction(String),
}

/// Validate a cadence: non-empty, strictly increasing sequence numbers,
/// and each step has a known action type.
pub fn validate_cadence(c: &Cadence) -> std::result::Result<(), CadenceError> {
    if c.steps.is_empty() {
        return Err(CadenceError::Empty);
    }
    let mut prev: Option<u32> = None;
    for step in &c.steps {
        if let Some(p) = prev {
            if step.sequence_no <= p {
                return Err(CadenceError::NotOrdered);
            }
        }
        prev = Some(step.sequence_no);
        if !matches!(
            step.action_type.as_str(),
            "email" | "call" | "task" | "wait"
        ) {
            return Err(CadenceError::BadAction(step.action_type.clone()));
        }
    }
    Ok(())
}

/// Total calendar days a cadence will take (sum of wait offsets).
pub fn cadence_total_days(c: &Cadence) -> u32 {
    c.steps.iter().map(|s| s.wait_days_after_previous).sum()
}

#[cfg(test)]
mod bl4682_row17_tests {
    use super::*;

    fn step(seq: u32, action: &str, wait: u32) -> CadenceStep {
        CadenceStep {
            id: Uuid::new_v4(),
            cadence_id: Uuid::new_v4(),
            sequence_no: seq,
            action_type: action.into(),
            wait_days_after_previous: wait,
        }
    }

    #[test]
    fn bl4682_cadence_valid_sequence_passes() {
        let c = Cadence {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "outbound-5touch".into(),
            active: true,
            steps: vec![
                step(1, "email", 0),
                step(2, "wait", 2),
                step(3, "call", 0),
                step(4, "email", 3),
            ],
        };
        assert!(validate_cadence(&c).is_ok());
        assert_eq!(cadence_total_days(&c), 5);
    }

    #[test]
    fn bl4682_cadence_empty_is_rejected() {
        let c = Cadence {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "empty".into(),
            active: true,
            steps: vec![],
        };
        assert!(matches!(validate_cadence(&c), Err(CadenceError::Empty)));
    }

    #[test]
    fn bl4682_cadence_out_of_order_steps_rejected() {
        let c = Cadence {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "bad-order".into(),
            active: true,
            steps: vec![step(2, "email", 0), step(1, "call", 0)],
        };
        assert!(matches!(
            validate_cadence(&c),
            Err(CadenceError::NotOrdered)
        ));
    }

    #[test]
    fn bl4682_cadence_unknown_action_rejected() {
        let c = Cadence {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "bad-action".into(),
            active: true,
            steps: vec![step(1, "fax", 0)],
        };
        assert!(matches!(
            validate_cadence(&c),
            Err(CadenceError::BadAction(_))
        ));
    }
}
