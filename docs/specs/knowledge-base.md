# Knowledge Base Spec (BL4593)

**Status:** draft · **Milestone:** M3 · **Engine:** CRM / Service Cloud  
**Covers:** Salesforce Service Cloud Knowledge equivalent — articles with versions, approval workflow, categories, visibility (internal, customer, public), full-text search (Postgres tsvector), and article suggestions on cases.

---

## 1. Scope and non-goals

This spec defines the **Knowledge Base** subsystem for Sankasi Service Cloud. It provides a structured repository of support articles that agents and customers can search, with versioning, approval workflows, and automatic suggestion on cases.

**In scope:** article CRUD with version history, category taxonomy, visibility levels (internal/customer/public), full-text search via Postgres `tsvector`, approval workflow via flow engine, article-to-case suggestions based on case subject/description.

**Out of scope:** self-service portal UI (BL4594, COVERAGE #31), customer community authentication, article translation/localization (M5), AI-powered auto-summarization, external KB import/export connectors. These reference KB tables but have their own specs.

---

## 2. Data Model

All tables carry `tenant_id` (uuid) with Postgres RLS. Every write is audited via the audit crate.

### 2.1 Article

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | FK → tenant, RLS |
| `article_number` | text | Unique auto-generated reference per tenant |
| `title` | text | Article title |
| `summary` | text? | Short description shown in search results |
| `body` | text | Full article content (Markdown or HTML) |
| `category_id` | uuid? | FK → kb_category |
| `visibility` | enum | `internal`, `customer`, `public` |
| `status` | enum | `draft`, `pending_approval`, `published`, `archived` |
| `version` | int | Monotonically increasing version number |
| `is_latest` | bool | True only for the current published version |
| `author_id` | uuid | FK → user who created this version |
| `approval_process_id` | text? | FK → flow engine approval process |
| `published_at` | timestamptz? | When first published |
| `archived_at` | timestamptz? | When archived |
| `search_vector` | tsvector | Generated column for full-text search |
| `created_at` | timestamptz | Immutable after creation |
| `updated_at` | timestamptz | Last modification timestamp |

### 2.2 Article Version History

Each edit creates a new row in `kb_article` with incremented `version`. The previous version has `is_latest = false`. This provides full audit trail and rollback capability.

### 2.3 Category

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `name` | text | Display name |
| `parent_id` | uuid? | FK → kb_category (tree structure) |
| `sort_order` | int | Display ordering within parent |
| `description` | text? | Category description |
| `is_active` | bool | Can be deactivated without deletion |

### 2.4 Article-Case Suggestion Log

Tracks which articles were suggested for which cases, for analytics and feedback.

| Column | Type | Notes |
|--------|------|-------|
| `id` | uuid | PK |
| `tenant_id` | uuid | RLS |
| `case_id` | uuid | FK → case (CRM object) |
| `article_id` | uuid | FK → kb_article |
| `relevance_score` | decimal | Search rank score |
| `was_helpful` | bool? | Agent/customer feedback (null = not rated) |
| `suggested_at` | timestamptz | When suggestion was made |

---

## 3. Full-Text Search

### 3.1 tsvector Generation

The `search_vector` column is a generated `tsvector` combining title (weight A), summary (weight B), and body (weight C). Updated automatically via trigger on INSERT/UPDATE.

```sql
ALTER TABLE kb_article ADD COLUMN search_vector tsvector
  GENERATED ALWAYS AS (
    setweight(to_tsvector('english', coalesce(title, '')), 'A') ||
    setweight(to_tsvector('english', coalesce(summary, '')), 'B') ||
    setweight(to_tsvector('english', coalesce(body, '')), 'C')
  ) STORED;

CREATE INDEX idx_kb_article_search ON kb_article USING GIN (search_vector);
```

### 3.2 Search API

Pure function: `build_search_query(terms, visibility_filter, category_id) -> String` returns parameterized SQL.

Search ranking uses `ts_rank_cd` with weights `{1.0, 0.8, 0.4}` for title/summary/body. Results filtered by:
- Visibility: internal articles visible to agents only; customer/public to respective audiences
- Status: only `published` articles appear in search
- Category: optional filter to specific category subtree

### 3.3 Case Suggestion

`suggest_articles(case_subject, case_description, tenant_id, limit) -> Vec<ArticleSuggestion>` runs a tsquery against published articles, returning top-N matches with relevance scores. Used by the case detail view to surface relevant KB articles.

---

## 4. Approval Workflow

Articles transition through approval before publication:

1. Author creates article as `draft`
2. Author submits → status becomes `pending_approval`, creates `ApprovalRequest` via flow engine
3. Approvers review content, accuracy, visibility level
4. Approved → status becomes `published`, `published_at` set, `is_latest = true`
5. Rejected → status returns to `draft` for revision
6. Published articles can be edited → creates new version, goes through approval again
7. Archived articles are excluded from search but retained for history

Approvers determined by category-level configuration or tenant-wide defaults.

---

## 5. Visibility Levels

| Level | Agents | Customers | Public |
|-------|--------|-----------|--------|
| `internal` | ✓ | ✗ | ✗ |
| `customer` | ✓ | ✓ | ✗ |
| `public` | ✓ | ✓ | ✓ |

Visibility is enforced at query time via WHERE clause, not RLS (since the same user may see different articles depending on context — agent vs customer portal).

---

## API Surface

### 6.1 Article CRUD

- `create_article(pool, tenant_id, input) -> Result<Uuid>` — creates draft v1
- `get_article(pool, tenant_id, id) -> Result<Article>` — returns latest version
- `get_article_version(pool, tenant_id, article_number, version) -> Result<Article>`
- `list_articles(pool, tenant_id, filter) -> Result<Vec<ArticleSummary>>`
- `update_article(pool, tenant_id, id, input) -> Result<Uuid>` — creates new version, resets to draft
- `archive_article(pool, tenant_id, id) -> Result<()>`

### 6.2 Search & Suggestions

- `search_articles(pool, tenant_id, query, visibility, category_id, limit) -> Result<Vec<SearchResult>>`
- `suggest_articles_for_case(pool, tenant_id, case_subject, case_description, limit) -> Result<Vec<ArticleSuggestion>>`
- `record_suggestion_feedback(pool, tenant_id, suggestion_id, helpful) -> Result<()>`

### 6.3 Categories

- `create_category(pool, tenant_id, input) -> Result<Uuid>`
- `list_categories(pool, tenant_id, parent_id) -> Result<Vec<Category>>`
- `move_category(pool, tenant_id, id, new_parent_id) -> Result<()>`

### 6.4 Approval

- `submit_for_approval(pool, tenant_id, article_id, approvers) -> Result<()>`
- `approve_article(pool, tenant_id, article_id, approver, comment) -> Result<()>`
- `reject_article(pool, tenant_id, article_id, approver, comment) -> Result<()>`

---

## Test Plan

### Unit (no database)

| Test | Validates |
|------|-----------|
| `bl4593_visibility_filter_internal` | Internal articles excluded from customer/public queries |
| `bl4593_visibility_filter_customer` | Customer articles visible to agents and customers |
| `bl4593_visibility_filter_public` | Public articles visible to all |
| `bl4593_status_filter_published_only` | Draft/archived excluded from search results |
| `bl4593_version_increment_on_update` | New version number = old + 1 |
| `bl4593_is_latest_flag_single_true` | Only one version per article has is_latest=true |
| `bl4593_search_query_builds_tsquery` | Correct tsquery syntax with AND/OR operators |
| `bl4593_suggestion_relevance_ordering` | Results sorted by descending relevance score |
| `bl4593_category_tree_parent_child` | Parent-child relationships maintained correctly |
| `bl4593_article_status_transitions` | Valid transitions succeed, invalid ones fail |

### Integration (require Postgres)

| Test | Validates |
|------|-----------|
| `bl4593_full_text_search_ranking` | Title matches rank higher than body matches |
| `bl4593_article_lifecycle_draft_to_published` | Create → submit → approve → searchable |
| `bl4593_case_suggestion_returns_relevant_articles` | Case subject matches article title/summary |
| `bl4593_category_filter_narrows_results` | Category filter excludes articles in other categories |

---

## Coverage

| Row | Feature | KB Component |
|-----|---------|--------------|
| #22 | Knowledge base (articles, search) | Article model, tsvector search, categories |
| #31 | Self-service portal (customer community) | Customer-visible articles, public visibility |
| #71 | Customer portal (self-service, cases) | Case suggestion API, customer visibility |

---

## 9. Crate Structure

```
crates/knowledge/
├── Cargo.toml
└── src/
    └── lib.rs  # Models, pure functions, DB operations, tests
```

Dependencies: `sankasi-flow`, `sankasi-audit`, `sqlx`, `uuid`, `serde`, `chrono`, `rust_decimal`, `thiserror`, `tracing`.