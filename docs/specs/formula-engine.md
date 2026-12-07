# Formula Engine Spec (BL4554)

**Status:** draft · **Milestone:** M1 · **Engine:** Core  
**Covers:** Lexer, parser, type checker, Rust evaluator, and SQL compilation for the platform formula language.

---

## 1. Overview

The formula engine lets tenants define computed fields, validation rules, and automation conditions using a safe expression language. Formulas reference fields on the current record and related records through a typed cross-object reference trait. Simple formulas compile to SQL for efficient bulk evaluation; complex formulas fall back to the Rust evaluator.

### 1.1 Design Principles

- **Type-safe.** Every expression has a static type resolved at parse time. Type errors are caught before evaluation.
- **Sandboxed.** No arbitrary code execution. Only built-in functions and field references are allowed.
- **SQL-compilable.** A subset of formulas compiles to parameterised SQL expressions for use in queries, views, and roll-ups.
- **Cross-object.** Field references traverse relationships through a `FieldResolver` trait, decoupled from any specific object store.

---

## 2. Language Grammar

```
expr       = logic_or
logic_or   = logic_and ( "||" logic_and )*
logic_and  = comparison ( "&&" comparison )*
comparison = add ( ( "==" | "!=" | "<" | ">" | "<=" | ">=" ) add )*
add        = mul ( ( "+" | "-" ) mul )*
mul        = unary ( ( "*" | "/" | "%" ) unary )*
unary      = "!" unary | "-" unary | call
call       = IDENT "(" ( expr ( "," expr )* )? ")" | primary
primary    = NUMBER | STRING | "true" | "false" | "null"
           | "(" expr ")"
           | field_ref
field_ref  = IDENT ( "." IDENT )*
```

### 2.1 Literals

| Token | Type | Example |
|-------|------|---------|
| Integer | `Int` | `42`, `-7` |
| Float | `Float` | `3.14`, `-0.5` |
| String | `Text` | `"hello"`, `'world'` |
| Boolean | `Bool` | `true`, `false` |
| Null | `Null` | `null` |

### 2.2 Operators

| Operator | Left | Right | Result | Notes |
|----------|------|-------|--------|-------|
| `+` | Int/Float | Int/Float | Int/Float | Numeric addition; Text+Text = concat |
| `-` | Int/Float | Int/Float | Int/Float | Subtraction |
| `*` | Int/Float | Int/Float | Int/Float | Multiplication |
| `/` | Int/Float | Int/Float | Float | Division (always float) |
| `%` | Int | Int | Int | Modulo |
| `==` | Any | Any | Bool | Equality |
| `!=` | Any | Any | Bool | Inequality |
| `<`, `>`, `<=`, `>=` | Int/Float/Date | Int/Float/Date | Bool | Ordering |
| `&&` | Bool | Bool | Bool | Logical AND |
| `\|\|` | Bool | Bool | Bool | Logical OR |
| `!` | Bool | — | Bool | Logical NOT |
| `-` (unary) | Int/Float | — | Int/Float | Negation |

---

## 3. Built-in Functions

### 3.1 Math

| Function | Args | Return | Description |
|----------|------|--------|-------------|
| `ABS(x)` | Number | Number | Absolute value |
| `CEIL(x)` | Number | Int | Ceiling |
| `FLOOR(x)` | Number | Int | Floor |
| `ROUND(x, n?)` | Number, Int? | Number | Round to n decimals (default 0) |
| `SQRT(x)` | Number | Float | Square root |
| `MIN(a, b)` | Number, Number | Number | Minimum |
| `MAX(a, b)` | Number, Number | Number | Maximum |
| `MOD(a, b)` | Int, Int | Int | Modulo (function form) |
| `POWER(base, exp)` | Number, Number | Float | Exponentiation |
| `LN(x)` | Number | Float | Natural log |
| `LOG10(x)` | Number | Float | Base-10 log |

### 3.2 Text

| Function | Args | Return | Description |
|----------|------|--------|-------------|
| `LEN(s)` | Text | Int | String length |
| `UPPER(s)` | Text | Text | Uppercase |
| `LOWER(s)` | Text | Text | Lowercase |
| `TRIM(s)` | Text | Text | Strip whitespace |
| `LEFT(s, n)` | Text, Int | Text | First n characters |
| `RIGHT(s, n)` | Text, Int | Text | Last n characters |
| `SUBSTR(s, start, len?)` | Text, Int, Int? | Text | Substring (1-indexed) |
| `CONTAINS(haystack, needle)` | Text, Text | Bool | Substring search |
| `STARTSWITH(s, prefix)` | Text, Text | Bool | Prefix check |
| `ENDSWITH(s, suffix)` | Text, Text | Bool | Suffix check |
| `CONCAT(a, b, ...)` | Text... | Text | Concatenation |
| `REPLACE(s, old, new)` | Text, Text, Text | Text | Replace all occurrences |

### 3.3 Date

| Function | Args | Return | Description |
|----------|------|--------|-------------|
| `NOW()` | — | DateTime | Current timestamp |
| `TODAY()` | — | Date | Current date |
| `YEAR(d)` | Date/DateTime | Int | Year component |
| `MONTH(d)` | Date/DateTime | Int | Month (1–12) |
| `DAY(d)` | Date/DateTime | Int | Day of month |
| `HOUR(d)` | DateTime | Int | Hour (0–23) |
| `MINUTE(d)` | DateTime | Int | Minute (0–59) |
| `DATEADD(d, n, unit)` | Date, Int, Text | Date | Add n units (day/month/year) |
| `DATEDIFF(a, b, unit)` | Date, Date, Text | Int | Difference in units |
| `ISBLANK(v)` | Any | Bool | True if null or empty string |

### 3.4 Logical

| Function | Args | Return | Description |
|----------|------|--------|-------------|
| `IF(cond, then, else)` | Bool, Any, Any | Any | Conditional |
| `AND(a, b, ...)` | Bool... | Bool | All true |
| `OR(a, b, ...)` | Bool... | Bool | Any true |
| `NOT(a)` | Bool | Bool | Negation |
| `ISNULL(v)` | Any | Bool | True if null |
| `COALESCE(a, b, ...)` | Any... | Any | First non-null |
| `CASEWHEN(cond, val, ..., default)` | Bool, Any... | Any | Multi-branch conditional |

---

## 4. Type System

### 4.1 Types

```rust
pub enum Type {
    Int,
    Float,
    Text,
    Bool,
    Date,
    DateTime,
    Null,
}
```

### 4.2 Coercion Rules

- `Int` promotes to `Float` in mixed arithmetic.
- `Date` promotes to `DateTime` when compared with `DateTime`.
- `Null` is assignable to any type; operations on `Null` produce `Null` (except `ISNULL`/`ISBLANK`/`COALESCE`).
- No implicit Text↔Number conversion; use explicit functions (`TEXT()`, `INT()`, `FLOAT()`).

### 4.3 Type Checking

The type checker walks the AST bottom-up, resolving each node's type against a `FieldResolver` that provides field types for identifiers. Errors include:
- Unknown field reference
- Type mismatch in operator/function arguments
- Arity mismatch in function calls
- Non-boolean condition in `IF`/`&&`/`||`

---

## 5. Cross-Object References

### 5.1 FieldResolver Trait

```rust
pub trait FieldResolver {
    /// Resolve a dotted field path (e.g., "Account.Owner.Name") to its type.
    fn resolve(&self, path: &[&str]) -> Result<Type, FormulaError>;
    
    /// Check if a relationship traversal is valid.
    fn has_relationship(&self, from_object: &str, field: &str) -> bool;
}
```

The trait decouples the formula engine from any specific metadata/object store. The platform core implements it against the object engine's schema registry.

### 5.2 Reference Syntax

- Simple field: `Amount` → resolves against current object
- Dotted traversal: `Account.Name` → follows lookup/master-detail relationship
- Deep traversal: `Opportunity.Account.Owner.Email` → chain of relationships

Each dot segment must be a valid relationship field on the preceding object. The type checker validates the full chain at parse time.

---

## 6. Evaluator

### 6.1 Value Representation

```rust
pub enum Value {
    Int(i64),
    Float(f64),
    Text(String),
    Bool(bool),
    Date(chrono::NaiveDate),
    DateTime(chrono::NaiveDateTime),
    Null,
}
```

### 6.2 Evaluation Context

```rust
pub struct EvalContext<'a> {
    pub resolver: &'a dyn FieldResolver,
    pub record: &'a dyn RecordAccess,
}

pub trait RecordAccess {
    fn get(&self, path: &[&str]) -> Result<Value, FormulaError>;
}
```

### 6.3 Error Handling

Evaluation errors are typed (`FormulaError`) and never panic:
- `DivisionByZero` → returns `Null` with warning
- `TypeMismatch` → caught at type-check time; runtime fallback for dynamic values
- `UnknownField` → caught at type-check time
- `Overflow` → saturating arithmetic for Int, IEEE 754 for Float

---

## 7. SQL Compilation

### 7.1 Compilable Subset

A formula compiles to SQL if it uses only:
- Field references (simple and dotted, mapped to JOIN paths)
- Arithmetic operators (`+`, `-`, `*`, `/`, `%`)
- Comparison operators
- Logical operators (`AND`, `OR`, `NOT`)
- SQL-mappable functions: `ABS`, `CEIL`, `FLOOR`, `ROUND`, `UPPER`, `LOWER`, `TRIM`, `LEN`, `SUBSTR`, `CONCAT`, `COALESCE`, `ISNULL`, `IF` (→ CASE WHEN), `NOW`, `TODAY`, `YEAR`, `MONTH`, `DAY`

Non-compilable formulas (e.g., `SQRT`, `POWER`, user-defined logic) fall back to the Rust evaluator.

### 7.2 Output Format

```rust
pub struct CompiledSql {
    /// Parameterised SQL expression fragment (no trailing semicolon).
    pub sql: String,
    /// Positional parameters in order of appearance.
    pub params: Vec<Value>,
    /// JOIN clauses needed for cross-object references.
    pub joins: Vec<JoinClause>,
}

pub struct JoinClause {
    pub alias: String,
    pub table: String,
    pub on: String,
}
```

### 7.3 Safety

All user-supplied values are emitted as positional parameters (`$1`, `$2`, …), never interpolated into SQL strings. Field names are validated against the schema and quoted with double quotes. Table/column aliases are generated deterministically to prevent injection.

---

## 8. Public API

```rust
/// Parse, type-check, and return an AST ready for evaluation or compilation.
pub fn compile(source: &str, resolver: &dyn FieldResolver) -> Result<Expr, FormulaError>;

/// Evaluate a compiled expression against a record.
pub fn evaluate(expr: &Expr, ctx: &EvalContext) -> Result<Value, FormulaError>;

/// Attempt to compile an expression to SQL. Returns None if not compilable.
pub fn to_sql(expr: &Expr, resolver: &dyn FieldResolver) -> Option<CompiledSql>;

/// Convenience: parse + evaluate in one step.
pub fn eval_str(source: &str, resolver: &dyn FieldResolver, record: &dyn RecordAccess) -> Result<Value, FormulaError>;
```

---

## 9. Data Model

The formula engine is a pure Rust library with no owned database tables. Formula definitions are stored by the metadata object engine (BL4539) as field metadata:

- `object_field` rows with `field_type = 'formula'` store the formula source text in `formula_source TEXT`
- `object_field` rows with `field_type = 'rollup_summary'` store the aggregation expression in `rollup_config JSONB`

The formula engine reads these definitions via the `FieldResolver` trait (§5.1) and never writes to the database directly. SQL compilation output (§7) is consumed by the query builder at read time; compiled expressions are not persisted.

Tenant isolation for formula evaluation is inherited from the metadata object engine's RLS policies on `object_field` and record tables. The formula engine itself is stateless and tenant-unaware.

---

## 10. API Surface

| Method | Path | Description |
|--------|------|-------------|
| POST | `/api/v1/formulas/validate` | Parse, type-check and return errors or AST summary |
| POST | `/api/v1/formulas/evaluate` | Evaluate a formula against a record context |
| POST | `/api/v1/formulas/compile-sql` | Attempt SQL compilation; returns SQL fragment or fallback indicator |
| GET | `/api/v1/formulas/functions` | List available built-in functions with signatures |
| GET | `/api/v1/formulas/types` | List supported types and coercion rules |

Rust crate public API (`sankasi-formula`):

```rust
pub fn compile(source: &str, resolver: &dyn FieldResolver) -> Result<Expr, FormulaError>;
pub fn evaluate(expr: &Expr, ctx: &EvalContext) -> Result<Value, FormulaError>;
pub fn to_sql(expr: &Expr, resolver: &dyn FieldResolver) -> Option<CompiledSql>;
pub fn eval_str(source: &str, resolver: &dyn FieldResolver, record: &dyn RecordAccess) -> Result<Value, FormulaError>;
```

All HTTP endpoints enforce tenant isolation via `SET LOCAL app.tenant_id`. Error responses follow RFC 7807 Problem Details format.

---

## 11. Test Plan

| # | Test case | Type | Expected result |
|---|-----------|------|-----------------|
| T1 | `lexer_tokenises_all_literal_types` | Unit | Integer, float, string, boolean, null tokens produced correctly |
| T2 | `lexer_handles_nested_parens_and_escaped_strings` | Unit | Edge cases parse without error |
| T3 | `parser_respects_operator_precedence` | Unit | `a + b * c` parses as `a + (b * c)` |
| T4 | `parser_validates_function_arity` | Unit | Wrong argument count returns `ArityMismatch` error |
| T5 | `parser_validates_dotted_field_references` | Unit | `Account.Owner.Name` resolves through relationships |
| T6 | `type_checker_enforces_coercion_rules` | Unit | Int promotes to Float; Text+Number rejected |
| T7 | `type_checker_rejects_unknown_fields` | Unit | Unknown identifier returns `UnknownField` error |
| T8 | `type_checker_validates_function_argument_types` | Unit | `UPPER(42)` returns type error |
| T9 | `evaluator_handles_division_by_zero` | Unit | Returns `Null` with warning, no panic |
| T10 | `evaluator_handles_null_propagation` | Unit | Operations on `Null` produce `Null` except ISNULL/COALESCE |
| T11 | `evaluator_all_math_functions_correct` | Unit | ABS, CEIL, FLOOR, ROUND, SQRT, POWER verified against known values |
| T12 | `evaluator_all_text_functions_correct` | Unit | LEN, UPPER, LOWER, TRIM, SUBSTR, CONTAINS verified |
| T13 | `evaluator_all_date_functions_correct` | Unit | NOW, TODAY, YEAR, MONTH, DAY, DATEADD, DATEDIFF verified |
| T14 | `sql_compiler_round_trip_correctness` | Integration | Compile → execute against Postgres → matches Rust evaluator output |
| T15 | `sql_compiler_parameter_safety` | Security | User values emitted as `$N` parameters, never interpolated |
| T16 | `sql_compiler_generates_joins_for_dotted_refs` | Integration | `Account.Name` produces correct JOIN clause |
| T17 | `sql_compiler_detects_non_compilable_formulas` | Unit | SQRT, POWER return `None` from `to_sql` |
| T18 | `cross_object_reference_via_mock_resolver` | Integration | End-to-end parse → type-check → evaluate with mock FieldResolver |

---

## 12. Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area |
|-----|-------------|
| 344 | ABAP runtime → Rust/WASM sandbox (formula layer foundation) |
| 345 | Custom field types and computed fields |
| 346 | Validation rules and automation conditions |
| 347 | Cross-object formula references |
| 348 | Formula-to-SQL compilation for query performance |

---

## 13. Validation Rules (BL4541)

Validation rules are boolean formulas evaluated before a record is saved. If the formula evaluates to `false`, the save is rejected and the configured error message is displayed to the user.

### 13.1 Data Model

```sql
CREATE TABLE platform_validation_rule (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    object_api      TEXT NOT NULL,           -- e.g. "opportunity"
    name            TEXT NOT NULL,           -- human-readable rule name
    description     TEXT,
    formula_source  TEXT NOT NULL,           -- formula expression (must type-check as Bool)
    error_message   TEXT NOT NULL,           -- message shown when rule fails
    error_field     TEXT,                    -- optional: field to attach error to
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    execution_order INT NOT NULL DEFAULT 0,  -- lower = evaluated first
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_api, name)
);
```

RLS policy: `WHERE tenant_id = current_setting('app.tenant_id')::UUID`.

### 13.2 Evaluation Semantics

1. On record create or update, the platform queries all active validation rules for the object.
2. Rules are sorted by `execution_order` ascending, then by `name` alphabetically for stability.
3. Each rule's `formula_source` is compiled once via `compile()` and cached per tenant+object.
4. The compiled expression is evaluated via `evaluate()` against the pending record state.
5. If the result is `Bool(false)`, evaluation stops and the rule's `error_message` is returned.
6. If the result is `Bool(true)` or `Null`, the rule passes and evaluation continues.
7. If evaluation returns a non-Bool type, a `TypeMismatch` error is raised at compile time (not runtime).
8. All rules that pass produce no side effects; validation is a pure read operation.

### 13.3 Formula Context

Within a validation rule formula, the following identifiers are available:

| Identifier | Type | Description |
|-----------|------|-------------|
| Any field API name | Field's declared type | Current record field value |
| Dotted references | Resolved type | Cross-object traversal (e.g., `Account.Industry`) |
| `$OldValue(field)` | Field's declared type | Previous value of `field` before this save (null on create) |
| `$IsNew` | Bool | True if this is a record creation (not update) |
| `$IsChanged(field)` | Bool | True if `field` was modified in this save |
| `$User.Id` | Text | ID of the user performing the save |
| `$User.Profile` | Text | Profile API name of the saving user |

`$OldValue`, `$IsNew`, `$IsChanged` are implemented as special function calls resolved by the `FieldResolver` trait extension:

```rust
pub trait ValidationContext: FieldResolver {
    fn old_value(&self, field: &str) -> Result<Value, FormulaError>;
    fn is_new(&self) -> bool;
    fn is_changed(&self, field: &str) -> bool;
}
```

### 13.4 Examples

```
// Prevent closing an opportunity without a close date
IF(Stage == "closed_won", CloseDate != null, true)

// Require discount approval for discounts over 20%
OR(DiscountPercent <= 20, $User.Profile == "sales_manager")

// Prevent amount decrease on closed opportunities
IF($IsChanged(Amount) && Stage == "closed_won", Amount >= $OldValue(Amount), true)
```

### 13.5 SQL Compilation for Validation Rules

Validation rules **do not** compile to SQL. They are always evaluated in Rust because:
- They may reference `$OldValue` / `$IsChanged` which require pre-save state not available in a single query.
- They run against the *pending* record state, not the persisted state.
- Performance is acceptable: validation runs once per save, not per query.

---

## 14. Roll-Up Summary Fields (BL4541)

Roll-up summary fields compute aggregate values from child records in a master-detail relationship. They are stored as metadata on the parent object's field definition and evaluated automatically when child records are created, updated, or deleted.

### 14.1 Data Model

Roll-up configuration is stored in the `rollup_config JSONB` column of `platform_object_field`:

```json
{
    "aggregate": "SUM | COUNT | MIN | MAX | AVG",
    "child_object": "opportunity_product",
    "relationship_field": "opportunity_id",
    "target_field": "unit_price",
    "filter_formula": "IsActive == true",
    "recalc_trigger": ["create", "update", "delete"]
}
```

| Key | Type | Required | Description |
|-----|------|----------|-------------|
| `aggregate` | enum | Yes | Aggregation function |
| `child_object` | text | Yes | API name of the child object |
| `relationship_field` | text | Yes | Lookup/master-detail field on child pointing to parent |
| `target_field` | text | Yes* | Field on child to aggregate (*not required for COUNT) |
| `filter_formula` | text | No | Optional boolean formula filtering which children are included |
| `recalc_trigger` | array | No | Events that trigger recalculation (default: all three) |

### 14.2 Evaluation Semantics

1. When a child record is created, updated, or deleted, the platform checks whether any roll-up fields on the parent object reference this child object.
2. For each matching roll-up field, the platform executes an aggregate query:
   ```sql
   SELECT {AGGREGATE}({target_field}) FROM {child_table}
   WHERE {relationship_field} = $1
     AND ({filter_formula_sql OR TRUE})
   ```
3. If `filter_formula` is present, it is compiled to SQL via `to_sql()`. If the formula is not SQL-compilable, the filter is applied in Rust after fetching candidate rows.
4. The result is written to the parent record's roll-up field. This write triggers the parent's own validation rules and audit events.
5. Roll-up fields are read-only; direct writes to them via API or UI are rejected with a `ReadOnlyField` error.

### 14.3 Aggregate Functions

| Function | Input Type | Output Type | NULL Handling |
|----------|-----------|-------------|---------------|
| `SUM` | Int, Float, Currency | Float | Ignores NULLs; returns 0 if no rows |
| `COUNT` | Any | Int | Counts non-NULL rows; COUNT(*) counts all rows |
| `MIN` | Int, Float, Date, DateTime, Text | Same as input | Ignores NULLs; returns NULL if no rows |
| `MAX` | Int, Float, Date, DateTime, Text | Same as input | Ignores NULLs; returns NULL if no rows |
| `AVG` | Int, Float, Currency | Float | Ignores NULLs; returns NULL if no rows |

### 14.4 Cascading Roll-Ups

Roll-up fields may reference other roll-up fields on intermediate objects, forming a chain. The platform detects cycles at metadata registration time and rejects circular definitions. Recalculation propagates up the chain synchronously within the same transaction to maintain consistency.

Maximum chain depth: 5 levels. Deeper chains are rejected at registration with a `RollUpDepthExceeded` error.

### 14.5 Formula Integration

The `filter_formula` in a roll-up config uses the same formula language defined in §2–§8. It must type-check as `Bool`. Cross-object references within the filter formula resolve relative to the **child** object, not the parent.

Example roll-up config with filter:
```json
{
    "aggregate": "SUM",
    "child_object": "opportunity_product",
    "relationship_field": "opportunity_id",
    "target_field": "total_price",
    "filter_formula": "Quantity > 0 && DiscountPercent < 50"
}
```

---

## 15. Duplicate and Matching Rules (BL4541)

Duplicate and matching rules identify potential duplicate records using configurable matching criteria. They are evaluated during record creation and update, and can also be invoked on-demand for batch deduplication.

### 15.1 Data Model

```sql
CREATE TABLE platform_duplicate_rule (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenant(id),
    object_api      TEXT NOT NULL,
    name            TEXT NOT NULL,
    description     TEXT,
    match_criteria  JSONB NOT NULL,          -- array of match field configs
    action          TEXT NOT NULL DEFAULT 'alert',  -- alert | block | allow
    is_active       BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, object_api, name)
);
```

`match_criteria` JSONB structure:
```json
[
    {
        "field": "email",
        "match_type": "exact",
        "blank_behavior": "skip"
    },
    {
        "field": "name",
        "match_type": "fuzzy",
        "threshold": 0.85,
        "blank_behavior": "skip"
    }
]
```

### 15.2 Match Types

| Match Type | Applicable Types | Description |
|-----------|-----------------|-------------|
| `exact` | Text, Int, Float, Bool, Date, DateTime | Case-insensitive equality for Text; exact equality for others |
| `fuzzy` | Text | Levenshtein-based similarity; matches if similarity ≥ threshold |
| `contains` | Text | One value contains the other (case-insensitive) |
| `starts_with` | Text | Prefix match (case-insensitive) |
| `phone` | Text | Normalised phone comparison (strips formatting, handles country codes) |
| `email` | Text | Domain-normalised email comparison (lowercase, trim) |

### 15.3 Blank Behavior

| Behavior | Description |
|----------|-------------|
| `skip` | If either value is blank/null, this criterion is excluded from matching |
| `match` | Two blanks are considered a match |
| `no_match` | A blank never matches anything |

### 15.4 Actions

| Action | Behavior |
|--------|----------|
| `alert` | Record is saved; user sees a warning with list of potential duplicates |
| `block` | Record save is rejected with error listing matching records |
| `allow` | No duplicate checking (rule is effectively disabled but retained for auditing) |

### 15.5 Evaluation Semantics

1. On record create or update, the platform queries all active duplicate rules for the object.
2. For each rule, a candidate query is built from the `exact` match criteria:
   ```sql
   SELECT id FROM {object_table}
   WHERE tenant_id = $1 AND id != $2
     AND LOWER(email) = LOWER($3)
   LIMIT 100
   ```
3. Candidates are filtered in Rust against `fuzzy`, `contains`, and `starts_with` criteria using the formula evaluator for complex expressions.
4. If any candidates survive all criteria, the configured action is applied.
5. Duplicate checks run **after** validation rules pass but **before** the record is persisted.

### 15.6 Matching Rules vs Duplicate Rules

Matching rules are a variant used for **record linking** rather than duplicate prevention. They share the same data model but differ in behavior:

- Matching rules do not block or alert on save.
- They are invoked explicitly via API (`POST /api/v1/records/{id}/matches`) or by automation flows.
- Results include a match score (0.0–1.0) based on how many criteria matched and their weights.
- Used for lead-to-contact matching, account merging suggestions, and deduplication jobs.

### 15.7 Formula Integration

Match criteria may use formula expressions instead of simple field references:

```json
{
    "formula": "LOWER(TRIM(FirstName)) || ' ' || LOWER(TRIM(LastName))",
    "match_type": "exact",
    "blank_behavior": "skip"
}
```

The formula is compiled and type-checked using the same pipeline (§2–§8). It must return `Text` for text-based match types or the appropriate type for the match type specified.

---

## 16. Evaluation Strategy: SQL vs Rust (BL4541)

The platform chooses between SQL compilation and Rust evaluation based on context and formula capabilities.

### 16.1 Decision Matrix

| Context | Strategy | Rationale |
|---------|----------|-----------|
| List view filter | SQL | Executed per-query; must scale to millions of rows |
| Report aggregation | SQL | Part of GROUP BY / HAVING clause |
| Formula field (read) | SQL if compilable, else Rust | Prefer SQL for bulk reads; fall back for complex formulas |
| Formula field (write/recalc) | Rust | Single-record context; SQL overhead not justified |
| Validation rule | Rust | Requires pending state and `$OldValue`/`$IsChanged` |
| Roll-up filter | SQL if compilable, else Rust | Filter applied to aggregate query |
| Duplicate rule candidate filter | Rust | Small candidate set; fuzzy matching not SQL-expressible |
| Automation condition | Rust | May reference trigger context not available in SQL |
| Dashboard metric | SQL | Aggregated across many records |

### 16.2 Fallback Protocol

When `to_sql()` returns `None` for a formula that was expected to compile to SQL:

1. The platform logs a warning with the formula source and reason for non-compilation.
2. The query falls back to fetching raw field values and evaluating in Rust.
3. For list views and reports, this fallback is capped at 10,000 rows to prevent performance degradation.
4. An admin notification is generated suggesting formula simplification or indexing.

### 16.3 Performance Characteristics

| Metric | SQL Path | Rust Path |
|--------|----------|-----------|
| Latency (single record) | ~0.1ms (inline expression) | ~0.05ms (no DB round-trip) |
| Latency (10K records) | ~5ms (set-based) | ~500ms (row-by-row) |
| Memory | O(1) | O(n) for batch evaluation |
| Correctness | Identical (verified by T14 round-trip test) | Identical |

### 16.4 Caching

Compiled ASTs and SQL fragments are cached per tenant+object+formula_hash:

```rust
struct FormulaCache {
    ast: Expr,                    // parsed + type-checked AST
    sql: Option<CompiledSql>,     // compiled SQL (if applicable)
    compiled_at: Instant,
}
```

Cache invalidation occurs when:
- The formula source changes (new hash)
- The object schema changes (field added/removed/renamed)
- The tenant's country pack changes (affects locale-sensitive functions)
- TTL expires (default: 1 hour)

---

## 17. Updated Coverage

This spec satisfies the following COVERAGE.md rows:

| Row | Feature Area | Section |
|-----|-------------|---------|
| 114 | Formula fields (cross-object, functions) | §2–§8 |
| 115 | Roll-up summary fields | §14 |
| 116 | Validation rules | §13 |
| 152 | Duplicate and matching rules | §15 |
| 344 | ABAP runtime → Rust/WASM sandbox (formula layer foundation) | §1, §6 |
| 345 | Custom field types and computed fields | §4, §9 |
| 346 | Validation rules and automation conditions | §13 |
| 347 | Cross-object formula references | §5 |
| 348 | Formula-to-SQL compilation for query performance | §7, §16 |

---

## 18. Non-Goals

- User-defined functions (future: WASM scripting runtime per DESIGN.md).
- Side effects (assignments, mutations) — formulas are pure expressions.
- Locale-aware formatting — display formatting is handled by the UI layer.
- Real-time collaborative formula editing — future enhancement.
- Formula debugging/breakpoints — future IDE feature.
- Cross-tenant formula sharing — each tenant's formulas are isolated by design.
## BL4683 Coverage (EDI row 345)

- `parse_x12_850(raw)`: X12 850 purchase-order parser — ISA/GS/ST envelope, BEG order data, N1 BT/ST name loops, PO1/PID line items, CUR currency, structural checks (IEA/GE present, ST*850).
- `parse_x12_810(raw)`: X12 810 invoice parser — BIG dates/numbers, N1 RE/BT, IT1 lines with DTM service dates, TDS total (cents), ST*810 check.
- `parse_idoc_orders(tenant_id, raw)`: SAP IDoc ORDERS05 parser — EDI_DC40 control record, E1EDK01 header (ACTION/BELNR/CURCY), E1EDP01 item segments; `parse_idoc_segment` for NAME=VALUE field parsing.
- Tests: `bl4683_x12_850_parses_real_document`, `bl4683_x12_850_rejects_broken_structure`, `bl4683_x12_810_parses_real_document`, `bl4683_x12_810_rejects_wrong_transaction_set`, `bl4683_idoc_orders_parses_real_document`, `bl4683_idoc_orders_validates_structure`, `bl4683_idoc_segment_field_parsing` — all with full sample documents inline.
