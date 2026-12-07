//! BL4578: HCM core — employees, positions, departments, employment history,
//! leave types/balances, and holiday calendars as metadata on the object engine.

use sankasi_core::object_engine::{self, CreateFieldInput, CreateObjectInput};
use sqlx::PgPool;
use uuid::Uuid;

/// Errors returned by the HR seed logic.
#[derive(Debug, thiserror::Error)]
pub enum HrError {
    #[error("object engine error: {0}")]
    ObjectEngine(#[from] object_engine::ObjectEngineError),
    #[error("sql error: {0}")]
    Sql(#[from] sqlx::Error),
}

pub type Result<T> = std::result::Result<T, HrError>;

// ---------------------------------------------------------------------------
// Object API names
// ---------------------------------------------------------------------------

pub const EMPLOYEE_API_NAME: &str = "employee";
pub const POSITION_API_NAME: &str = "position";
pub const DEPARTMENT_API_NAME: &str = "department";
pub const EMPLOYMENT_HISTORY_API_NAME: &str = "employment_history";
pub const LEAVE_TYPE_API_NAME: &str = "leave_type";
pub const LEAVE_BALANCE_API_NAME: &str = "leave_balance";
pub const HOLIDAY_CALENDAR_API_NAME: &str = "holiday_calendar";

/// Maximum org-chart traversal depth to prevent runaway recursion.
pub const MAX_ORG_CHART_DEPTH: usize = 20;

// ---------------------------------------------------------------------------
// Employee
// ---------------------------------------------------------------------------

fn employee_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: EMPLOYEE_API_NAME.to_string(),
        label: "Employee".to_string(),
        label_plural: "Employees".to_string(),
        description: Some(
            "HCM Employee — a party role linking a person to employment records.".to_string(),
        ),
    }
}

fn employee_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "party_id".to_string(),
            label: "Party".to_string(),
            description: Some("Links to the core party record.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "party"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "employee_number".to_string(),
            label: "Employee Number".to_string(),
            description: Some("Tenant-unique employee identifier.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 50})),
            required: true,
            is_unique: true,
            external_id: true,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "first_name".to_string(),
            label: "First Name".to_string(),
            description: Some("Given name.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "last_name".to_string(),
            label: "Last Name".to_string(),
            description: Some("Family name.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "email".to_string(),
            label: "Work Email".to_string(),
            description: Some("Work email address.".to_string()),
            field_type: "email".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "phone".to_string(),
            label: "Work Phone".to_string(),
            description: Some("Work phone number.".to_string()),
            field_type: "phone".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "department_id".to_string(),
            label: "Department".to_string(),
            description: Some("Current department assignment.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "department"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "position_id".to_string(),
            label: "Position".to_string(),
            description: Some("Current position assignment.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "position"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "manager_id".to_string(),
            label: "Manager".to_string(),
            description: Some("Direct manager (self-referential).".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "employee"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "hire_date".to_string(),
            label: "Hire Date".to_string(),
            description: Some("Date employment began.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "termination_date".to_string(),
            label: "Termination Date".to_string(),
            description: Some("Date employment ended (null = active).".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "employment_status".to_string(),
            label: "Employment Status".to_string(),
            description: Some("Current employment status.".to_string()),
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["active", "terminated", "suspended", "on_leave"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("active".to_string()),
        },
        CreateFieldInput {
            api_name: "job_title".to_string(),
            label: "Job Title".to_string(),
            description: Some("Display title (may differ from position).".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 200})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "work_location".to_string(),
            label: "Work Location".to_string(),
            description: Some("Office or remote location descriptor.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 200})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "owner_id".to_string(),
            label: "HR Representative".to_string(),
            description: Some("HR representative responsible.".to_string()),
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
// Position
// ---------------------------------------------------------------------------

fn position_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: POSITION_API_NAME.to_string(),
        label: "Position".to_string(),
        label_plural: "Positions".to_string(),
        description: Some("A job slot within a department.".to_string()),
    }
}

fn position_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Position Name".to_string(),
            description: Some("Position title.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 200})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "department_id".to_string(),
            label: "Department".to_string(),
            description: Some("Department this position belongs to.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "department"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "grade".to_string(),
            label: "Grade".to_string(),
            description: Some("Compensation grade or level.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 50})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "compensation_band_min".to_string(),
            label: "Comp Band Min".to_string(),
            description: Some("Minimum salary for this band.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "compensation_band_max".to_string(),
            label: "Comp Band Max".to_string(),
            description: Some("Maximum salary for this band.".to_string()),
            field_type: "currency".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "is_active".to_string(),
            label: "Active".to_string(),
            description: Some("Whether position is open for assignment.".to_string()),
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
            description: Some("Role description and responsibilities.".to_string()),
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
// Department
// ---------------------------------------------------------------------------

fn department_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: DEPARTMENT_API_NAME.to_string(),
        label: "Department".to_string(),
        label_plural: "Departments".to_string(),
        description: Some("Organisational unit with optional parent hierarchy.".to_string()),
    }
}

fn department_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Department Name".to_string(),
            description: None,
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 200})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "parent_department_id".to_string(),
            label: "Parent Department".to_string(),
            description: Some("Parent unit for org chart hierarchy.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "department"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "department_code".to_string(),
            label: "Department Code".to_string(),
            description: Some("Short code (e.g. ENG, HR).".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 20})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "manager_id".to_string(),
            label: "Department Head".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "employee"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "is_active".to_string(),
            label: "Active".to_string(),
            description: Some("Whether department is operational.".to_string()),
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
            description: Some("Purpose and scope.".to_string()),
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
// EmploymentHistory
// ---------------------------------------------------------------------------

fn employment_history_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: EMPLOYMENT_HISTORY_API_NAME.to_string(),
        label: "Employment History".to_string(),
        label_plural: "Employment Histories".to_string(),
        description: Some(
            "Immutable audit trail of hire, transfer, promotion, termination events.".to_string(),
        ),
    }
}

fn employment_history_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "employee_id".to_string(),
            label: "Employee".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "employee"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "event_type".to_string(),
            label: "Event Type".to_string(),
            description: None,
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": [
                    "hired", "transferred", "promoted", "demoted",
                    "terminated", "reinstated", "leave_start", "leave_end"
                ]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "effective_date".to_string(),
            label: "Effective Date".to_string(),
            description: Some("When the change took effect.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "from_department_id".to_string(),
            label: "From Department".to_string(),
            description: Some("Previous department (for transfers).".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "department"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "to_department_id".to_string(),
            label: "To Department".to_string(),
            description: Some("New department (for transfers).".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "department"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "from_position_id".to_string(),
            label: "From Position".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "position"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "to_position_id".to_string(),
            label: "To Position".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "position"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "reason".to_string(),
            label: "Reason".to_string(),
            description: Some("Human-readable reason.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 500})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "changed_by".to_string(),
            label: "Changed By".to_string(),
            description: Some("User who recorded the event.".to_string()),
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "notes".to_string(),
            label: "Notes".to_string(),
            description: Some("Additional context.".to_string()),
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
// LeaveType
// ---------------------------------------------------------------------------

fn leave_type_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: LEAVE_TYPE_API_NAME.to_string(),
        label: "Leave Type".to_string(),
        label_plural: "Leave Types".to_string(),
        description: Some("Configurable leave categories.".to_string()),
    }
}

fn leave_type_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Leave Type Name".to_string(),
            description: Some("Display name.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "code".to_string(),
            label: "Code".to_string(),
            description: Some("Machine-readable code (e.g. ANNUAL).".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 30})),
            required: true,
            is_unique: true,
            external_id: true,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "default_annual_days".to_string(),
            label: "Default Annual Days".to_string(),
            description: Some("Default annual entitlement in days.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 1, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "accrual_method".to_string(),
            label: "Accrual Method".to_string(),
            description: None,
            field_type: "picklist".to_string(),
            type_config: Some(serde_json::json!({
                "values": ["monthly", "quarterly", "annually", "none"]
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("monthly".to_string()),
        },
        CreateFieldInput {
            api_name: "carry_over_allowed".to_string(),
            label: "Carry Over Allowed".to_string(),
            description: Some("Whether unused days carry to next period.".to_string()),
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("false".to_string()),
        },
        CreateFieldInput {
            api_name: "max_carry_over_days".to_string(),
            label: "Max Carry Over Days".to_string(),
            description: Some("Cap on carried-over days.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 1, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "requires_approval".to_string(),
            label: "Requires Approval".to_string(),
            description: Some("Whether requests need manager approval.".to_string()),
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("true".to_string()),
        },
        CreateFieldInput {
            api_name: "is_paid".to_string(),
            label: "Paid Leave".to_string(),
            description: Some("Whether leave is paid.".to_string()),
            field_type: "checkbox".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("true".to_string()),
        },
        CreateFieldInput {
            api_name: "country_pack".to_string(),
            label: "Country Pack".to_string(),
            description: Some("Country pack this type applies to (null = all).".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 10})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Policy details.".to_string()),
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
// LeaveBalance
// ---------------------------------------------------------------------------

fn leave_balance_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: LEAVE_BALANCE_API_NAME.to_string(),
        label: "Leave Balance".to_string(),
        label_plural: "Leave Balances".to_string(),
        description: Some("Per-employee accrual tracking by leave type and period.".to_string()),
    }
}

fn leave_balance_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "employee_id".to_string(),
            label: "Employee".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "employee"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "leave_type_id".to_string(),
            label: "Leave Type".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "leave_type"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "period_start".to_string(),
            label: "Period Start".to_string(),
            description: Some("Start of the accrual period.".to_string()),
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
            description: Some("End of the accrual period.".to_string()),
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "entitled_days".to_string(),
            label: "Entitled Days".to_string(),
            description: Some("Total days entitled for this period.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 1, "min": 0})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "used_days".to_string(),
            label: "Used Days".to_string(),
            description: Some("Days already taken.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 1, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "pending_days".to_string(),
            label: "Pending Days".to_string(),
            description: Some("Days requested but not yet approved.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 1, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "carried_over_days".to_string(),
            label: "Carried Over Days".to_string(),
            description: Some("Days carried from previous period.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 1, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "available_days".to_string(),
            label: "Available Days".to_string(),
            description: Some("Computed: entitled + carried_over - used - pending.".to_string()),
            field_type: "formula".to_string(),
            type_config: Some(serde_json::json!({
                "expression": "entitled_days + carried_over_days - used_days - pending_days",
                "return_type": "number"
            })),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// HolidayCalendar
// ---------------------------------------------------------------------------

fn holiday_calendar_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: HOLIDAY_CALENDAR_API_NAME.to_string(),
        label: "Holiday Calendar".to_string(),
        label_plural: "Holiday Calendars".to_string(),
        description: Some("Country-pack-specific public holidays.".to_string()),
    }
}

fn holiday_calendar_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".to_string(),
            label: "Calendar Name".to_string(),
            description: Some("e.g. US Federal Holidays 2026.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 200})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "country_pack".to_string(),
            label: "Country Pack".to_string(),
            description: Some("Country pack code (e.g. us, in).".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 10})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "year".to_string(),
            label: "Year".to_string(),
            description: Some("Calendar year.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 0, "min": 1900, "max": 2200})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "holidays_json".to_string(),
            label: "Holidays JSON".to_string(),
            description: Some(r#"JSON array of {"date","name","half_day"} entries."#.to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 10000})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("[]".to_string()),
        },
        CreateFieldInput {
            api_name: "is_active".to_string(),
            label: "Active".to_string(),
            description: Some("Whether this calendar is in use.".to_string()),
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
// Duplicate rules
// ---------------------------------------------------------------------------

/// A duplicate rule describing which field combination identifies a unique record.
#[derive(Debug, Clone)]
pub struct DuplicateRule {
    pub object_api: &'static str,
    pub name: &'static str,
    pub match_fields: &'static [&'static str],
}

pub const DUPLICATE_RULES: &[DuplicateRule] = &[
    DuplicateRule {
        object_api: EMPLOYEE_API_NAME,
        name: "employee_number_unique",
        match_fields: &["employee_number"],
    },
    DuplicateRule {
        object_api: LEAVE_TYPE_API_NAME,
        name: "leave_type_code_unique",
        match_fields: &["code"],
    },
];

// ---------------------------------------------------------------------------
// Org chart depth validation
// ---------------------------------------------------------------------------

/// Validate that an org chart traversal does not exceed the maximum depth.
/// Returns an error if `depth > MAX_ORG_CHART_DEPTH`.
pub fn validate_org_chart_depth(depth: usize) -> std::result::Result<(), String> {
    if depth > MAX_ORG_CHART_DEPTH {
        Err(format!(
            "org chart depth {} exceeds maximum {}",
            depth, MAX_ORG_CHART_DEPTH
        ))
    } else {
        Ok(())
    }
}

/// Validate that a leave balance period is valid (end >= start).
pub fn validate_leave_balance_period(start: &str, end: &str) -> std::result::Result<(), String> {
    if end < start {
        Err(format!(
            "leave balance period_end ({}) must be >= period_start ({})",
            end, start
        ))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Seed function
// ---------------------------------------------------------------------------

/// Register all HCM standard objects and their fields for a tenant.
/// Idempotent: calling it twice on the same tenant is safe.
pub async fn seed_standard_objects(pool: &PgPool, tenant_id: Uuid) -> Result<u32> {
    let mut seeded = 0u32;

    let objects: &[(&str, CreateObjectInput, Vec<CreateFieldInput>)] = &[
        (
            EMPLOYEE_API_NAME,
            employee_object_input(),
            employee_fields(),
        ),
        (
            POSITION_API_NAME,
            position_object_input(),
            position_fields(),
        ),
        (
            DEPARTMENT_API_NAME,
            department_object_input(),
            department_fields(),
        ),
        (
            EMPLOYMENT_HISTORY_API_NAME,
            employment_history_object_input(),
            employment_history_fields(),
        ),
        (
            LEAVE_TYPE_API_NAME,
            leave_type_object_input(),
            leave_type_fields(),
        ),
        (
            LEAVE_BALANCE_API_NAME,
            leave_balance_object_input(),
            leave_balance_fields(),
        ),
        (
            HOLIDAY_CALENDAR_API_NAME,
            holiday_calendar_object_input(),
            holiday_calendar_fields(),
        ),
    ];

    for (api_name, obj_input, fields) in objects {
        match object_engine::create_object(pool, tenant_id, obj_input).await {
            Ok(_id) => {
                tracing::info!(tenant = %tenant_id, object = %api_name, "HCM object created");
                seeded += 1;
            }
            Err(_) => {
                tracing::debug!(tenant = %tenant_id, object = %api_name, "HCM object already exists");
            }
        }
        for field in fields {
            match object_engine::add_field(pool, tenant_id, api_name, field).await {
                Ok(_) => {}
                Err(object_engine::ObjectEngineError::DuplicateField(_)) => {}
                Err(e) => return Err(HrError::ObjectEngine(e)),
            }
        }
    }

    tracing::info!(
        tenant = %tenant_id,
        seeded_objects = seeded,
        "HCM standard objects seeded"
    );
    Ok(seeded)
}

/// Return the list of standard object API names managed by this crate.
pub fn standard_object_names() -> &'static [&'static str] {
    &[
        EMPLOYEE_API_NAME,
        POSITION_API_NAME,
        DEPARTMENT_API_NAME,
        EMPLOYMENT_HISTORY_API_NAME,
        LEAVE_TYPE_API_NAME,
        LEAVE_BALANCE_API_NAME,
        HOLIDAY_CALENDAR_API_NAME,
    ]
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4578_tests {
    use super::*;

    /// T1: Employee has required fields: party_id, employee_number, first_name,
    /// last_name, hire_date, employment_status.
    #[test]
    fn bl4578_employee_required_fields() {
        let fields = employee_fields();
        let required: Vec<&str> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.api_name.as_str())
            .collect();
        assert!(required.contains(&"party_id"));
        assert!(required.contains(&"employee_number"));
        assert!(required.contains(&"first_name"));
        assert!(required.contains(&"last_name"));
        assert!(required.contains(&"hire_date"));
        assert!(required.contains(&"employment_status"));
    }

    /// T2: Employee has self-referential manager_id lookup.
    #[test]
    fn bl4578_employee_has_manager_lookup() {
        let _emp_f = employee_fields();
        let mgr = _emp_f.iter().find(|f| f.api_name == "manager_id").unwrap();
        assert_eq!(mgr.field_type, "lookup");
        let config = mgr.type_config.as_ref().unwrap();
        assert_eq!(config["target_object"], "employee");
    }

    /// T3: Position links to department via required department_id lookup.
    #[test]
    fn bl4578_position_links_to_department() {
        let _pos_f = position_fields();
        let dept = _pos_f
            .iter()
            .find(|f| f.api_name == "department_id")
            .unwrap();
        assert!(dept.required);
        assert_eq!(dept.field_type, "lookup");
        let config = dept.type_config.as_ref().unwrap();
        assert_eq!(config["target_object"], "department");
    }

    /// T4: Department has self-referential parent_department_id lookup.
    #[test]
    fn bl4578_department_parent_hierarchy() {
        let _dep_f = department_fields();
        let parent = _dep_f
            .iter()
            .find(|f| f.api_name == "parent_department_id")
            .unwrap();
        assert_eq!(parent.field_type, "lookup");
        let config = parent.type_config.as_ref().unwrap();
        assert_eq!(config["target_object"], "department");
    }

    /// T5: EmploymentHistory has all 8 event_type picklist values.
    #[test]
    fn bl4578_employment_history_event_types() {
        let _eh_f = employment_history_fields();
        let et = _eh_f.iter().find(|f| f.api_name == "event_type").unwrap();
        let config = et.type_config.as_ref().unwrap();
        let values = config.get("values").unwrap().as_array().unwrap();
        let strs: Vec<&str> = values.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(strs.contains(&"hired"));
        assert!(strs.contains(&"transferred"));
        assert!(strs.contains(&"promoted"));
        assert!(strs.contains(&"demoted"));
        assert!(strs.contains(&"terminated"));
        assert!(strs.contains(&"reinstated"));
        assert!(strs.contains(&"leave_start"));
        assert!(strs.contains(&"leave_end"));
        assert_eq!(strs.len(), 8);
    }

    /// T6: EmploymentHistory immutable fields are required.
    #[test]
    fn bl4578_employment_history_immutable_fields() {
        let fields = employment_history_fields();
        let required: Vec<&str> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.api_name.as_str())
            .collect();
        assert!(required.contains(&"employee_id"));
        assert!(required.contains(&"event_type"));
        assert!(required.contains(&"effective_date"));
    }

    /// T7: LeaveType accrual_method has monthly, quarterly, annually, none.
    #[test]
    fn bl4578_leave_type_accrual_methods() {
        let _lt_f = leave_type_fields();
        let am = _lt_f
            .iter()
            .find(|f| f.api_name == "accrual_method")
            .unwrap();
        let config = am.type_config.as_ref().unwrap();
        let values = config.get("values").unwrap().as_array().unwrap();
        let strs: Vec<&str> = values.iter().map(|v| v.as_str().unwrap()).collect();
        assert!(strs.contains(&"monthly"));
        assert!(strs.contains(&"quarterly"));
        assert!(strs.contains(&"annually"));
        assert!(strs.contains(&"none"));
    }

    /// T8: LeaveBalance has computed available_days formula field.
    #[test]
    fn bl4578_leave_balance_computed_available() {
        let _lb_f = leave_balance_fields();
        let avail = _lb_f
            .iter()
            .find(|f| f.api_name == "available_days")
            .unwrap();
        assert_eq!(avail.field_type, "formula");
        let config = avail.type_config.as_ref().unwrap();
        let expr = config["expression"].as_str().unwrap();
        assert!(expr.contains("entitled_days"));
        assert!(expr.contains("carried_over_days"));
        assert!(expr.contains("used_days"));
        assert!(expr.contains("pending_days"));
    }

    /// T9: HolidayCalendar has holidays_json textarea field.
    #[test]
    fn bl4578_holiday_calendar_json_structure() {
        let _hc_f = holiday_calendar_fields();
        let hj = _hc_f
            .iter()
            .find(|f| f.api_name == "holidays_json")
            .unwrap();
        assert_eq!(hj.field_type, "textarea");
        assert!(hj.required);
    }

    /// T10: All field api_names within each object are unique.
    #[test]
    fn bl4578_no_duplicate_field_api_names() {
        for (label, fields) in [
            ("employee", employee_fields()),
            ("position", position_fields()),
            ("department", department_fields()),
            ("employment_history", employment_history_fields()),
            ("leave_type", leave_type_fields()),
            ("leave_balance", leave_balance_fields()),
            ("holiday_calendar", holiday_calendar_fields()),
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

    /// T11: standard_object_names returns all 7 HCM objects.
    #[test]
    fn bl4578_standard_object_names_returns_all() {
        let names = standard_object_names();
        assert_eq!(names.len(), 7);
        assert!(names.contains(&EMPLOYEE_API_NAME));
        assert!(names.contains(&POSITION_API_NAME));
        assert!(names.contains(&DEPARTMENT_API_NAME));
        assert!(names.contains(&EMPLOYMENT_HISTORY_API_NAME));
        assert!(names.contains(&LEAVE_TYPE_API_NAME));
        assert!(names.contains(&LEAVE_BALANCE_API_NAME));
        assert!(names.contains(&HOLIDAY_CALENDAR_API_NAME));
    }

    /// T12: Duplicate rules reference valid fields.
    #[test]
    fn bl4578_duplicate_rules_valid() {
        let emp_fields = employee_fields();
        let emp_names: std::collections::HashSet<&str> =
            emp_fields.iter().map(|f| f.api_name.as_str()).collect();
        let lt_fields = leave_type_fields();
        let lt_names: std::collections::HashSet<&str> =
            lt_fields.iter().map(|f| f.api_name.as_str()).collect();

        for rule in DUPLICATE_RULES {
            match rule.object_api {
                EMPLOYEE_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(emp_names.contains(mf));
                    }
                }
                LEAVE_TYPE_API_NAME => {
                    for mf in rule.match_fields {
                        assert!(lt_names.contains(mf));
                    }
                }
                other => panic!("unknown object in duplicate rule: {}", other),
            }
        }
    }

    /// T14: Org chart depth > 20 is rejected.
    #[test]
    fn bl4578_org_chart_depth_limit() {
        assert!(validate_org_chart_depth(20).is_ok());
        assert!(validate_org_chart_depth(21).is_err());
        assert!(validate_org_chart_depth(0).is_ok());
    }

    /// T15: Leave balance period validation rejects end < start.
    #[test]
    fn bl4578_leave_balance_period_validation() {
        assert!(validate_leave_balance_period("2026-01-01", "2026-12-31").is_ok());
        assert!(validate_leave_balance_period("2026-01-01", "2026-01-01").is_ok());
        assert!(validate_leave_balance_period("2026-12-31", "2026-01-01").is_err());
    }
}

// ---------------------------------------------------------------------------
// BL4644: Time Management (COVERAGE row 288)
// ---------------------------------------------------------------------------

pub const TIME_ENTRY_API_NAME: &str = "time_entry";
pub const SHIFT_SCHEDULE_API_NAME: &str = "shift_schedule";
pub const ABSENCE_REQUEST_API_NAME: &str = "absence_request";

/// Fields for the time_entry object.
pub fn time_entry_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "employee_id".into(),
            label: "Employee".into(),
            description: None,
            field_type: "reference".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "entry_date".into(),
            label: "Date".into(),
            description: None,
            field_type: "date".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "clock_in".into(),
            label: "Clock In".into(),
            description: None,
            field_type: "time".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "clock_out".into(),
            label: "Clock Out".into(),
            description: None,
            field_type: "time".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "hours_worked".into(),
            label: "Hours Worked".into(),
            description: None,
            field_type: "number".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "overtime_hours".into(),
            label: "Overtime Hours".into(),
            description: None,
            field_type: "number".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "entry_type".into(),
            label: "Type".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "approved".into(),
            label: "Approved".into(),
            description: None,
            field_type: "boolean".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".into(),
            label: "Tenant".into(),
            description: None,
            field_type: "uuid".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// Fields for the shift_schedule object.
pub fn shift_schedule_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".into(),
            label: "Shift Name".into(),
            description: None,
            field_type: "text".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "start_time".into(),
            label: "Start Time".into(),
            description: None,
            field_type: "time".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "end_time".into(),
            label: "End Time".into(),
            description: None,
            field_type: "time".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "break_minutes".into(),
            label: "Break (min)".into(),
            description: None,
            field_type: "number".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "days_of_week".into(),
            label: "Days".into(),
            description: None,
            field_type: "text".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".into(),
            label: "Tenant".into(),
            description: None,
            field_type: "uuid".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// Fields for the absence_request object.
pub fn absence_request_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "employee_id".into(),
            label: "Employee".into(),
            description: None,
            field_type: "reference".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "absence_type".into(),
            label: "Type".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "start_date".into(),
            label: "Start Date".into(),
            description: None,
            field_type: "date".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "end_date".into(),
            label: "End Date".into(),
            description: None,
            field_type: "date".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "reason".into(),
            label: "Reason".into(),
            description: None,
            field_type: "textarea".into(),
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
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".into(),
            label: "Tenant".into(),
            description: None,
            field_type: "uuid".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// Validate that a time entry has non-negative hours.
pub fn validate_time_entry_hours(hours: f64, overtime: f64) -> std::result::Result<(), String> {
    if hours < 0.0 {
        return Err("hours_worked must be non-negative".into());
    }
    if overtime < 0.0 {
        return Err("overtime_hours must be non-negative".into());
    }
    if overtime > hours {
        return Err("overtime_hours cannot exceed hours_worked".into());
    }
    Ok(())
}

/// Validate that an absence request has end >= start.
pub fn validate_absence_period(start: &str, end: &str) -> std::result::Result<(), String> {
    if end < start {
        return Err("end_date must be on or after start_date".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4644: Benefits Administration (COVERAGE row 289)
// ---------------------------------------------------------------------------

pub const BENEFIT_PLAN_API_NAME: &str = "benefit_plan";
pub const BENEFIT_ENROLMENT_API_NAME: &str = "benefit_enrolment";

/// Fields for the benefit_plan object.
pub fn benefit_plan_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "name".into(),
            label: "Plan Name".into(),
            description: None,
            field_type: "text".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "plan_type".into(),
            label: "Type".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "provider".into(),
            label: "Provider".into(),
            description: None,
            field_type: "text".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "employer_contribution_pct".into(),
            label: "Employer %".into(),
            description: None,
            field_type: "number".into(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "effective_date".into(),
            label: "Effective Date".into(),
            description: None,
            field_type: "date".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "is_active".into(),
            label: "Active".into(),
            description: None,
            field_type: "boolean".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".into(),
            label: "Tenant".into(),
            description: None,
            field_type: "uuid".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

// BL4642 Row 88: Time Sheet Tracking
// ---------------------------------------------------------------------------

pub const TIME_SHEET_API_NAME: &str = "time_sheet";
pub const TIME_SHEET_ENTRY_API_NAME: &str = "time_sheet_entry";

/// Status of a time sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TimeSheetStatus {
    Draft,
    Submitted,
    Approved,
    Rejected,
}

impl TimeSheetStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Submitted => "submitted",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "draft" => Some(Self::Draft),
            "submitted" => Some(Self::Submitted),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

/// A weekly or daily time sheet for an employee.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TimeSheet {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub employee_id: uuid::Uuid,
    pub period_start: String,
    pub period_end: String,
    pub status: TimeSheetStatus,
    pub total_hours: f64,
    pub submitted_at: Option<String>,
    pub approved_by: Option<uuid::Uuid>,
    pub approved_at: Option<String>,
    pub created_at: String,
}

/// Input for creating a time sheet.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewTimeSheet {
    pub employee_id: uuid::Uuid,
    pub period_start: String,
    pub period_end: String,
}

/// A single entry within a time sheet.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TimeSheetEntry {
    pub id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub time_sheet_id: uuid::Uuid,
    pub work_date: String,
    pub hours: f64,
    pub description: Option<String>,
    pub project_id: Option<uuid::Uuid>,
    pub task_type: Option<String>,
}

/// Input for creating a time sheet entry.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewTimeSheetEntry {
    pub time_sheet_id: uuid::Uuid,
    pub work_date: String,
    pub hours: f64,
    pub description: Option<String>,
    pub project_id: Option<uuid::Uuid>,
    pub task_type: Option<String>,
}

/// Maximum hours allowed in a single time sheet entry (24).
pub const MAX_ENTRY_HOURS: f64 = 24.0;

/// Validate that time sheet entry hours are positive and within bounds.
pub fn validate_time_sheet_entry_hours(hours: f64) -> std::result::Result<(), String> {
    if hours <= 0.0 {
        Err(format!(
            "time sheet entry hours must be positive, got {}",
            hours
        ))
    } else if hours > MAX_ENTRY_HOURS {
        Err(format!(
            "time sheet entry hours ({}) exceed maximum ({})",
            hours, MAX_ENTRY_HOURS
        ))
    } else {
        Ok(())
    }
}

/// Validate that a time sheet period is valid (end >= start).
pub fn validate_time_sheet_period(start: &str, end: &str) -> std::result::Result<(), String> {
    if end < start {
        Err(format!(
            "time sheet period_end ({}) must be >= period_start ({})",
            end, start
        ))
    } else {
        Ok(())
    }
}

/// Calculate total hours from a list of entries.
pub fn calculate_total_hours(entries: &[TimeSheetEntry]) -> f64 {
    entries.iter().map(|e| e.hours).sum()
}

/// SQL schema for time sheet tables. Idempotent.
pub const TIME_SHEET_SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS hr_time_sheet (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    period_start DATE NOT NULL,
    period_end DATE NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft',
    total_hours NUMERIC(8,2) NOT NULL DEFAULT 0,
    submitted_at TIMESTAMPTZ,
    approved_by UUID,
    approved_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_hr_time_sheet_tenant ON hr_time_sheet(tenant_id);
CREATE INDEX IF NOT EXISTS idx_hr_time_sheet_employee ON hr_time_sheet(employee_id);
CREATE INDEX IF NOT EXISTS idx_hr_time_sheet_status ON hr_time_sheet(status);

CREATE TABLE IF NOT EXISTS hr_time_sheet_entry (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    time_sheet_id UUID NOT NULL REFERENCES hr_time_sheet(id),
    work_date DATE NOT NULL,
    hours NUMERIC(6,2) NOT NULL,
    description TEXT,
    project_id UUID,
    task_type TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_hr_ts_entry_sheet ON hr_time_sheet_entry(time_sheet_id);
CREATE INDEX IF NOT EXISTS idx_hr_ts_entry_tenant ON hr_time_sheet_entry(tenant_id);
"#;

#[allow(dead_code)]
fn time_sheet_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: TIME_SHEET_API_NAME.to_string(),
        label: "Time Sheet".to_string(),
        label_plural: "Time Sheets".to_string(),
        description: Some("Weekly or daily time tracking for employees.".to_string()),
    }
}

#[allow(dead_code)]
fn time_sheet_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "employee_id".to_string(),
            label: "Employee".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "employee"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "period_start".to_string(),
            label: "Period Start".to_string(),
            description: None,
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
            description: None,
            field_type: "date".to_string(),
            type_config: None,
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
                "values": ["draft", "submitted", "approved", "rejected"]
            })),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: Some("draft".to_string()),
        },
        CreateFieldInput {
            api_name: "total_hours".to_string(),
            label: "Total Hours".to_string(),
            description: Some("Sum of all entry hours.".to_string()),
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2, "min": 0})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: Some("0".to_string()),
        },
        CreateFieldInput {
            api_name: "submitted_at".to_string(),
            label: "Submitted At".to_string(),
            description: None,
            field_type: "datetime".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "approved_by".to_string(),
            label: "Approved By".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "user"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "approved_at".to_string(),
            label: "Approved At".to_string(),
            description: None,
            field_type: "datetime".to_string(),
            type_config: None,
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".to_string(),
            label: "Tenant".to_string(),
            description: None,
            field_type: "uuid".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// Fields for the benefit_enrolment object.
pub fn benefit_enrolment_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "employee_id".into(),
            label: "Employee".into(),
            description: None,
            field_type: "reference".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "benefit_plan_id".into(),
            label: "Plan".into(),
            description: None,
            field_type: "reference".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "enrolment_date".into(),
            label: "Enrolment Date".into(),
            description: None,
            field_type: "date".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "coverage_level".into(),
            label: "Coverage Level".into(),
            description: None,
            field_type: "picklist".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "employee_contribution".into(),
            label: "Employee Contribution".into(),
            description: None,
            field_type: "currency".into(),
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
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".into(),
            label: "Tenant".into(),
            description: None,
            field_type: "uuid".into(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

#[allow(dead_code)]
fn time_sheet_entry_object_input() -> CreateObjectInput {
    CreateObjectInput {
        api_name: TIME_SHEET_ENTRY_API_NAME.to_string(),
        label: "Time Sheet Entry".to_string(),
        label_plural: "Time Sheet Entries".to_string(),
        description: Some("Individual work log entry within a time sheet.".to_string()),
    }
}

#[allow(dead_code)]
fn time_sheet_entry_fields() -> Vec<CreateFieldInput> {
    vec![
        CreateFieldInput {
            api_name: "time_sheet_id".to_string(),
            label: "Time Sheet".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "time_sheet"})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "work_date".to_string(),
            label: "Work Date".to_string(),
            description: None,
            field_type: "date".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "hours".to_string(),
            label: "Hours".to_string(),
            description: None,
            field_type: "number".to_string(),
            type_config: Some(serde_json::json!({"decimal_places": 2, "min": 0, "max": 24})),
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "description".to_string(),
            label: "Description".to_string(),
            description: Some("Work performed.".to_string()),
            field_type: "textarea".to_string(),
            type_config: Some(serde_json::json!({"max_length": 2000})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "project_id".to_string(),
            label: "Project".to_string(),
            description: None,
            field_type: "lookup".to_string(),
            type_config: Some(serde_json::json!({"target_object": "project"})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "task_type".to_string(),
            label: "Task Type".to_string(),
            description: Some("Category of work.".to_string()),
            field_type: "text".to_string(),
            type_config: Some(serde_json::json!({"max_length": 100})),
            required: false,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
        CreateFieldInput {
            api_name: "tenant_id".to_string(),
            label: "Tenant".to_string(),
            description: None,
            field_type: "uuid".to_string(),
            type_config: None,
            required: true,
            is_unique: false,
            external_id: false,
            default_value: None,
        },
    ]
}

/// Validate benefit plan employer contribution percentage is 0-100.
pub fn validate_employer_contribution(pct: f64) -> std::result::Result<(), String> {
    if !(0.0..=100.0).contains(&pct) {
        return Err("employer_contribution_pct must be between 0 and 100".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BL4644: Time Management & Benefits tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4644_tests {
    use super::*;

    /// BL4644 row 288: time entry hours validation rejects negative.
    #[test]
    fn bl4644_time_entry_rejects_negative_hours() {
        assert!(validate_time_entry_hours(-1.0, 0.0).is_err());
        assert!(validate_time_entry_hours(8.0, -1.0).is_err());
    }

    /// BL4644 row 288: overtime cannot exceed hours worked.
    #[test]
    fn bl4644_overtime_cannot_exceed_hours() {
        assert!(validate_time_entry_hours(8.0, 9.0).is_err());
        assert!(validate_time_entry_hours(8.0, 8.0).is_ok());
        assert!(validate_time_entry_hours(8.0, 2.0).is_ok());
    }

    /// BL4644 row 288: absence period validation rejects end < start.
    #[test]
    fn bl4644_absence_period_validation() {
        assert!(validate_absence_period("2026-01-01", "2026-01-05").is_ok());
        assert!(validate_absence_period("2026-01-05", "2026-01-01").is_err());
        assert!(validate_absence_period("2026-06-01", "2026-06-01").is_ok());
    }

    /// BL4644 row 288: time_entry_fields returns expected count with tenant_id.
    #[test]
    fn bl4644_time_entry_fields_complete() {
        let fields = time_entry_fields();
        assert_eq!(fields.len(), 9);
        assert!(fields.iter().any(|f| f.api_name == "tenant_id"));
        assert!(fields.iter().any(|f| f.api_name == "entry_date"));
    }

    /// BL4644 row 288: shift_schedule_fields returns expected count.
    #[test]
    fn bl4644_shift_schedule_fields_complete() {
        let fields = shift_schedule_fields();
        assert_eq!(fields.len(), 6);
        assert!(fields.iter().any(|f| f.api_name == "tenant_id"));
    }

    /// BL4644 row 288: absence_request_fields returns expected count.
    #[test]
    fn bl4644_absence_request_fields_complete() {
        let fields = absence_request_fields();
        assert_eq!(fields.len(), 7);
        assert!(fields.iter().any(|f| f.api_name == "status"));
    }

    /// BL4644 row 289: benefit plan employer contribution validation.
    #[test]
    fn bl4644_employer_contribution_validation() {
        assert!(validate_employer_contribution(0.0).is_ok());
        assert!(validate_employer_contribution(50.0).is_ok());
        assert!(validate_employer_contribution(100.0).is_ok());
        assert!(validate_employer_contribution(-1.0).is_err());
        assert!(validate_employer_contribution(101.0).is_err());
    }

    /// BL4644 row 289: benefit_plan_fields returns expected count with tenant_id.
    #[test]
    fn bl4644_benefit_plan_fields_complete() {
        let fields = benefit_plan_fields();
        assert_eq!(fields.len(), 7);
        assert!(fields.iter().any(|f| f.api_name == "tenant_id"));
        assert!(fields.iter().any(|f| f.api_name == "plan_type"));
    }

    /// BL4644 row 289: benefit_enrolment_fields returns expected count.
    #[test]
    fn bl4644_benefit_enrolment_fields_complete() {
        let fields = benefit_enrolment_fields();
        assert_eq!(fields.len(), 7);
        assert!(fields.iter().any(|f| f.api_name == "employee_id"));
        assert!(fields.iter().any(|f| f.api_name == "coverage_level"));
    }
}

// ---------------------------------------------------------------------------
// BL4642 Row 88 Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod bl4642_time_sheet_tests {
    use super::*;

    #[test]
    fn bl4642_time_sheet_status_round_trip() {
        for status in [
            TimeSheetStatus::Draft,
            TimeSheetStatus::Submitted,
            TimeSheetStatus::Approved,
            TimeSheetStatus::Rejected,
        ] {
            let s = status.as_str();
            assert_eq!(TimeSheetStatus::parse(s), Some(status));
        }
        assert_eq!(TimeSheetStatus::parse("unknown"), None);
    }

    #[test]
    fn bl4642_validate_entry_hours_rejects_zero_and_negative() {
        assert!(validate_time_sheet_entry_hours(0.0).is_err());
        assert!(validate_time_sheet_entry_hours(-1.0).is_err());
    }

    #[test]
    fn bl4642_validate_entry_hours_accepts_valid() {
        assert!(validate_time_sheet_entry_hours(0.5).is_ok());
        assert!(validate_time_sheet_entry_hours(8.0).is_ok());
        assert!(validate_time_sheet_entry_hours(24.0).is_ok());
    }

    #[test]
    fn bl4642_validate_entry_hours_rejects_over_max() {
        assert!(validate_time_sheet_entry_hours(24.1).is_err());
        assert!(validate_time_sheet_entry_hours(100.0).is_err());
    }

    #[test]
    fn bl4642_validate_time_sheet_period_rejects_end_before_start() {
        assert!(validate_time_sheet_period("2026-01-01", "2026-01-07").is_ok());
        assert!(validate_time_sheet_period("2026-01-01", "2026-01-01").is_ok());
        assert!(validate_time_sheet_period("2026-01-07", "2026-01-01").is_err());
    }

    #[test]
    fn bl4642_calculate_total_hours_sums_entries() {
        let entries = vec![
            TimeSheetEntry {
                id: uuid::Uuid::nil(),
                tenant_id: uuid::Uuid::nil(),
                time_sheet_id: uuid::Uuid::nil(),
                work_date: "2026-01-01".into(),
                hours: 8.0,
                description: None,
                project_id: None,
                task_type: None,
            },
            TimeSheetEntry {
                id: uuid::Uuid::nil(),
                tenant_id: uuid::Uuid::nil(),
                time_sheet_id: uuid::Uuid::nil(),
                work_date: "2026-01-02".into(),
                hours: 7.5,
                description: None,
                project_id: None,
                task_type: None,
            },
        ];
        let total = calculate_total_hours(&entries);
        assert!((total - 15.5).abs() < f64::EPSILON);
    }

    #[test]
    fn bl4642_time_sheet_schema_sql_is_embedded() {
        assert!(TIME_SHEET_SCHEMA_SQL.contains("hr_time_sheet"));
        assert!(TIME_SHEET_SCHEMA_SQL.contains("hr_time_sheet_entry"));
        assert!(TIME_SHEET_SCHEMA_SQL.contains("IF NOT EXISTS"));
    }

    #[test]
    fn bl4642_time_sheet_object_has_required_fields() {
        let fields = time_sheet_fields();
        let required: Vec<&str> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.api_name.as_str())
            .collect();
        assert!(required.contains(&"employee_id"));
        assert!(required.contains(&"period_start"));
        assert!(required.contains(&"period_end"));
        assert!(required.contains(&"status"));
    }

    #[test]
    fn bl4642_time_sheet_entry_requires_sheet_and_date_and_hours() {
        let fields = time_sheet_entry_fields();
        let required: Vec<&str> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.api_name.as_str())
            .collect();
        assert!(required.contains(&"time_sheet_id"));
        assert!(required.contains(&"work_date"));
        assert!(required.contains(&"hours"));
    }
}

// ---------------------------------------------------------------------------
// BL4647: COVERAGE M6 — HCM People Analytics (row #298)
// ---------------------------------------------------------------------------

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// A workforce metric data point for people analytics reporting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkforceMetric {
    pub tenant_id: Uuid,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub department: String,
    pub headcount: u32,
    pub hires: u32,
    pub terminations: u32,
    pub avg_tenure_days: u32,
}

/// Compute turnover rate as a percentage: terminations / headcount × 100.
/// Returns None if headcount is zero. Pure function.
pub fn turnover_rate(headcount: u32, terminations: u32) -> Option<f64> {
    let avg = headcount as f64;
    if avg == 0.0 {
        None
    } else {
        Some((terminations as f64 / avg) * 100.0)
    }
}

/// Compute retention rate as a percentage. Returns None if headcount is zero.
/// Pure function.
pub fn retention_rate(headcount: u32, terminations: u32) -> Option<f64> {
    if headcount == 0 {
        None
    } else {
        Some(((headcount - terminations.min(headcount)) as f64 / headcount as f64) * 100.0)
    }
}

/// Compute net headcount change: hires minus terminations. Pure function.
pub fn net_headcount_change(hires: u32, terminations: u32) -> i64 {
    hires as i64 - terminations as i64
}

/// Aggregate workforce metrics across multiple departments or periods.
/// Pure function. Sums headcount, hires, terminations; averages tenure.
pub fn aggregate_metrics(metrics: &[WorkforceMetric]) -> WorkforceMetric {
    if metrics.is_empty() {
        return WorkforceMetric {
            tenant_id: Uuid::nil(),
            period_start: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
            period_end: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
            department: "AGGREGATE".into(),
            headcount: 0,
            hires: 0,
            terminations: 0,
            avg_tenure_days: 0,
        };
    }
    let total_hc: u32 = metrics.iter().map(|m| m.headcount).sum();
    let total_hires: u32 = metrics.iter().map(|m| m.hires).sum();
    let total_terms: u32 = metrics.iter().map(|m| m.terminations).sum();
    let avg_tenure = metrics
        .iter()
        .map(|m| m.avg_tenure_days as u64)
        .sum::<u64>() as u32
        / metrics.len() as u32;
    WorkforceMetric {
        tenant_id: metrics[0].tenant_id,
        period_start: metrics.iter().map(|m| m.period_start).min().unwrap(),
        period_end: metrics.iter().map(|m| m.period_end).max().unwrap(),
        department: "AGGREGATE".into(),
        headcount: total_hc,
        hires: total_hires,
        terminations: total_terms,
        avg_tenure_days: avg_tenure,
    }
}

#[cfg(test)]
mod bl4647_tests {
    use super::*;

    fn sample_metric(dept: &str, hc: u32, hires: u32, terms: u32, tenure: u32) -> WorkforceMetric {
        WorkforceMetric {
            tenant_id: Uuid::new_v4(),
            period_start: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            period_end: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            department: dept.into(),
            headcount: hc,
            hires,
            terminations: terms,
            avg_tenure_days: tenure,
        }
    }

    #[test]
    fn bl4647_turnover_rate_computes_correctly() {
        let rate = turnover_rate(100, 15).unwrap();
        assert!((rate - 15.0).abs() < 0.01);
    }

    #[test]
    fn bl4647_turnover_rate_none_when_zero_headcount() {
        assert!(turnover_rate(0, 5).is_none());
    }

    #[test]
    fn bl4647_retention_rate_computes_correctly() {
        let rate = retention_rate(100, 15).unwrap();
        assert!((rate - 85.0).abs() < 0.01);
    }

    #[test]
    fn bl4647_retention_rate_clamps_terminations_to_headcount() {
        let rate = retention_rate(50, 60).unwrap();
        assert!((rate - 0.0).abs() < 0.01);
    }

    #[test]
    fn bl4647_retention_rate_none_when_zero_headcount() {
        assert!(retention_rate(0, 0).is_none());
    }

    #[test]
    fn bl4647_net_headcount_change_positive_when_growing() {
        assert_eq!(net_headcount_change(20, 10), 10);
    }

    #[test]
    fn bl4647_net_headcount_change_negative_when_shrinking() {
        assert_eq!(net_headcount_change(5, 15), -10);
    }

    #[test]
    fn bl4647_aggregate_metrics_sums_and_averages() {
        let metrics = vec![
            sample_metric("Engineering", 100, 10, 5, 365),
            sample_metric("Sales", 50, 8, 12, 180),
        ];
        let agg = aggregate_metrics(&metrics);
        assert_eq!(agg.headcount, 150);
        assert_eq!(agg.hires, 18);
        assert_eq!(agg.terminations, 17);
        assert_eq!(agg.avg_tenure_days, 272);
        assert_eq!(agg.department, "AGGREGATE");
    }

    #[test]
    fn bl4647_aggregate_metrics_empty_returns_zero() {
        let agg = aggregate_metrics(&[]);
        assert_eq!(agg.headcount, 0);
        assert_eq!(agg.hires, 0);
        assert_eq!(agg.terminations, 0);
    }
}

// ---------------------------------------------------------------------------
// BL4666 COVERAGE row 73: employee portal (HR, onboarding) — HR-side self-service
// objects; the portal crate serves them to external users.
// ---------------------------------------------------------------------------

/// BL4666 row 73: the self-service objects an employee portal exposes, as
/// object-engine field seeds. Onboarding uses the checklist template below.
pub fn employee_portal_objects() -> Vec<(String, String, Vec<CreateFieldInput>)> {
    vec![
        (
            "employee_request".into(),
            "Employee Request".into(),
            employee_request_fields(),
        ),
        (
            "onboarding_checklist".into(),
            "Onboarding Checklist".into(),
            onboarding_checklist_fields(),
        ),
    ]
}

/// BL4666 row 73: fields of a self-service employee request (leave, expense,
/// IT access ...): who asked, what kind, the payload and its approval state.
pub fn employee_request_fields() -> Vec<CreateFieldInput> {
    vec![
        field("employee_id", "Employee", "reference", true),
        field("request_type", "Request Type", "picklist", true),
        field("payload", "Request Payload", "long_text_area", false),
        field("status", "Status", "picklist", true),
    ]
}

/// BL4666 row 73: fields of an onboarding checklist for a new hire.
pub fn onboarding_checklist_fields() -> Vec<CreateFieldInput> {
    vec![
        field("employee_id", "Employee", "reference", true),
        field("item", "Checklist Item", "text", true),
        field("due_date", "Due Date", "date", false),
        field("completed", "Completed", "checkbox", false),
    ]
}

fn field(api_name: &str, label: &str, field_type: &str, required: bool) -> CreateFieldInput {
    CreateFieldInput {
        api_name: api_name.into(),
        label: label.into(),
        description: None,
        field_type: field_type.into(),
        type_config: None,
        required,
        is_unique: false,
        external_id: false,
        default_value: None,
    }
}

/// BL4666 row 73: an onboarding checklist item is complete when its flag is
/// set; a checklist with no items cannot be marked complete.
pub fn onboarding_complete(items: &[bool]) -> bool {
    !items.is_empty() && items.iter().all(|done| *done)
}

#[cfg(test)]
mod bl4666_tests {
    use super::*;

    #[test]
    fn bl4666_employee_portal_objects_expose_request_and_checklist() {
        let objects = employee_portal_objects();
        assert_eq!(objects.len(), 2);
        assert_eq!(objects[0].0, "employee_request");
        assert!(objects[0].2.iter().any(|f| f.api_name == "request_type"));
        assert!(objects[1].2.iter().any(|f| f.api_name == "completed"));
    }

    #[test]
    fn bl4666_onboarding_complete_requires_all_items_done() {
        assert!(!onboarding_complete(&[]));
        assert!(!onboarding_complete(&[true, false]));
        assert!(onboarding_complete(&[true, true]));
    }
}

// BL4668 — Row #285: Organizational management — position fill and org-unit rollups
// ---------------------------------------------------------------------------

/// Fill state of one position slot inside an org unit (department).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PositionSlot {
    pub position_id: Uuid,
    pub department_id: Uuid,
    pub headcount: u32,
    pub filled: u32,
}

/// Roll-up of position fill for one org unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrgUnitFill {
    pub department_id: Uuid,
    pub headcount: u32,
    pub filled: u32,
    pub vacant: u32,
    pub fill_rate: Option<f64>,
}

/// Validate one position slot: filled headcount cannot exceed the slot size.
pub fn validate_position_slot(slot: &PositionSlot) -> std::result::Result<(), String> {
    if slot.headcount == 0 {
        return Err("headcount must be at least one".to_string());
    }
    if slot.filled > slot.headcount {
        return Err(format!(
            "position {} overfilled: {} of {}",
            slot.position_id, slot.filled, slot.headcount
        ));
    }
    Ok(())
}

/// Aggregate position slots into per-department fill roll-ups.
pub fn org_unit_position_fill(slots: &[PositionSlot]) -> Vec<OrgUnitFill> {
    let mut order: Vec<Uuid> = Vec::new();
    let mut acc: std::collections::HashMap<Uuid, (u32, u32)> = std::collections::HashMap::new();
    for s in slots {
        if !acc.contains_key(&s.department_id) {
            order.push(s.department_id);
        }
        let e = acc.entry(s.department_id).or_insert((0, 0));
        e.0 += s.headcount;
        e.1 += s.filled;
    }
    order
        .into_iter()
        .filter_map(|dep| {
            acc.remove(&dep).map(|(headcount, filled)| OrgUnitFill {
                department_id: dep,
                headcount,
                filled,
                vacant: headcount - filled,
                fill_rate: if headcount == 0 {
                    None
                } else {
                    Some(filled as f64 / headcount as f64)
                },
            })
        })
        .collect()
}

/// One node of the org chart: a department and its optional parent.
#[derive(Debug, Clone)]
pub struct OrgUnitNode {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
}

/// Collect `root` and every unit below it by walking parent links.
pub fn org_unit_subtree(units: &[OrgUnitNode], root: Uuid) -> Vec<Uuid> {
    let mut children: std::collections::HashMap<Uuid, Vec<Uuid>> = std::collections::HashMap::new();
    for u in units {
        if let Some(p) = u.parent_id {
            children.entry(p).or_default().push(u.id);
        }
    }
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        if let Some(kids) = children.get(&out[i]) {
            out.extend(kids.iter().copied());
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod bl4668_org_unit_tests {
    use super::*;

    #[test]
    fn bl4668_slot_validation_rejects_overfill() {
        let slot = PositionSlot {
            position_id: Uuid::new_v4(),
            department_id: Uuid::new_v4(),
            headcount: 2,
            filled: 2,
        };
        assert!(validate_position_slot(&slot).is_ok());
        let over = PositionSlot {
            filled: 3,
            ..slot.clone()
        };
        assert!(validate_position_slot(&over).is_err());
        let empty = PositionSlot {
            headcount: 0,
            filled: 0,
            ..slot
        };
        assert!(validate_position_slot(&empty).is_err());
    }

    #[test]
    fn bl4668_org_unit_rollup_aggregates_by_department() {
        let dep = Uuid::new_v4();
        let slots = vec![
            PositionSlot {
                position_id: Uuid::new_v4(),
                department_id: dep,
                headcount: 2,
                filled: 1,
            },
            PositionSlot {
                position_id: Uuid::new_v4(),
                department_id: dep,
                headcount: 3,
                filled: 3,
            },
        ];
        let fills = org_unit_position_fill(&slots);
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].headcount, 5);
        assert_eq!(fills[0].filled, 4);
        assert_eq!(fills[0].vacant, 1);
        assert!((fills[0].fill_rate.unwrap() - 0.8).abs() < 1e-9);
    }

    #[test]
    fn bl4668_subtree_walks_parent_links() {
        let root = Uuid::new_v4();
        let eng = Uuid::new_v4();
        let qa = Uuid::new_v4();
        let other = Uuid::new_v4();
        let units = vec![
            OrgUnitNode {
                id: root,
                parent_id: None,
            },
            OrgUnitNode {
                id: eng,
                parent_id: Some(root),
            },
            OrgUnitNode {
                id: qa,
                parent_id: Some(eng),
            },
            OrgUnitNode {
                id: other,
                parent_id: None,
            },
        ];
        let sub = org_unit_subtree(&units, root);
        assert_eq!(sub, vec![root, eng, qa]);
    }
}
