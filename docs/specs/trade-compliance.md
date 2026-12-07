# Trade Compliance Spec (BL4608)

**Status:** draft · **Milestone:** M2 · **Engine:** ERP
**Covers:** SAP GTS equivalent — HS codes on items, restricted-party screening against loaded lists (data files, no live calls), export licence determination, and India IEC / US EEI data needed for filings.

---

## 1. Scope and non-goals

This spec defines the **trade compliance** subsystem that classifies goods, screens parties against denied/restricted party lists, determines export licence requirements, and stores country-specific filing data (India IEC, US EEI).

**In scope:** HS code master data and item classification, restricted-party list loading from local data files, screening engine with fuzzy name matching, export licence determination rules, India IEC registration data, US EEI filing data model, audit trail of all screenings and determinations.

**Out of scope:** live API calls to government databases, automated filing submission, customs broker integration, dual-use item classification (EAR/ITAR), sanctions list real-time updates, trade agreement preference calculations.

---

## 2. Data Model

### 2.1 HS Code Master

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `code` | text | 6-10 digit HS code |
| `description` | text | Official description |
| `unit_of_measure` | text | Standard unit |
| `is_active` | bool | |
| `created_at` | timestamptz | |

### 2.2 Item HS Classification

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → inv_item |
| `hs_code_id` | uuid | FK → tc_hs_code |
| `classification_date` | date | |
| `classified_by` | uuid? | FK → user |
| `notes` | text? | |
| `created_at` | timestamptz | |

### 2.3 Restricted Party List

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `list_name` | text | e.g. "OFAC SDN" |
| `source_country` | text | Country issuing the list |
| `loaded_at` | timestamptz | When list was last loaded |
| `record_count` | int | Number of entries loaded |
| `is_active` | bool | |

### 2.4 Restricted Party Entry

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `list_id` | uuid | FK → tc_restricted_party_list |
| `name` | text | Primary name |
| `aliases` | jsonb | Array of alternate names |
| `entity_type` | text | individual, vessel, organization |
| `country` | text? | |
| `reference_number` | text? | |
| `program` | text? | |

### 2.5 Screening Result

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `screened_name` | text | |
| `match_score` | numeric(5,2) | 0-100 |
| `matched_entry_id` | uuid? | FK → tc_restricted_party_entry |
| `list_id` | uuid | FK → tc_restricted_party_list |
| `status` | enum | potential_match, cleared, confirmed_match, false_positive |
| `reviewed_by` | uuid? | |
| `created_at` | timestamptz | Immutable |

### 2.6 Export Licence Determination

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `item_id` | uuid | FK → inv_item |
| `destination_country` | text | ISO 3166-1 alpha-2 |
| `licence_required` | bool | |
| `licence_type` | text? | |
| `determination_reason` | text | |
| `created_at` | timestamptz | |

### 2.7 India IEC Registration

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `iec_number` | text | 10-digit |
| `holder_name` | text | |
| `pan_number` | text | |
| `issue_date` | date | |
| `expiry_date` | date? | |
| `is_active` | bool | |

### 2.8 US EEI Filing Data

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `usppi_name` | text | |
| `export_code` | text | |
| `quantity` | numeric(18,6) | |
| `value_usd` | numeric(18,2) | |
| `destination_country` | text | |
| `ultimate_consignee` | text | |
| `filing_status` | enum | draft, submitted, accepted, rejected |
| `aes_itn` | text? | |

---

## 3. Restricted Party Screening

Lists loaded from local data files. Jaro-Winkler fuzzy matching with configurable threshold (default 85%). Potential matches require compliance officer review.

## 5. API Surface

- `POST /api/v1/trade/screening/run` — screen a party against restricted-party lists
- `GET /api/v1/trade/screening/{id}` — retrieve screening result
- `POST /api/v1/trade/export-licence/determine` — determine export licence requirement for shipment
- `GET /api/v1/trade/export-licence/{id}` — retrieve licence determination
- `GET /api/v1/trade/hs-codes?q=` — search HS code catalogue

All endpoints respect tenant RLS and require authenticated sessions.

---

## 4. Export Licence Determination

Rules-based: checks destination country against embargo/restriction lists, HS code against control lists.

## 6. Test Plan

### Unit Tests (no database)
- bl4608_hs_code_format_validation
- bl4608_name_normalization
- bl4608_jaro_winkler_exact_match
- bl4608_jaro_winkler_partial_match
- bl4608_jaro_winkler_no_match
- bl4608_screening_threshold_filter
- bl4608_screening_empty_list_returns_cleared
- bl4608_export_licence_embargoed_country
- bl4608_export_licence_unrestricted
- bl4608_iec_number_validation
- bl4608_eei_value_positive
- bl4608_schema_sql_is_embedded
- bl4608_screening_status_round_trip
- bl4608_screening_alias_match
- bl4608_export_licence_restricted_country
- bl4608_jaro_winkler_empty_strings

## 7. Coverage

| Row | Test |
|-----|------|
| BL4608-COV-01 | bl4608_hs_code_format_validation |
| BL4608-COV-02 | bl4608_name_normalization |
| BL4608-COV-03 | bl4608_jaro_winkler_exact_match |
| BL4608-COV-04 | bl4608_jaro_winkler_partial_match |
| BL4608-COV-05 | bl4608_screening_threshold_filter |
| BL4608-COV-06 | bl4608_screening_empty_list_returns_cleared |
| BL4608-COV-07 | bl4608_export_licence_embargoed_country |
| BL4608-COV-08 | bl4608_iec_number_validation |

## 8. SQL Schema

Embedded in lib.rs as TRADE_COMPLIANCE_SCHEMA_SQL. All tables use IF NOT EXISTS, include tenant_id with RLS.