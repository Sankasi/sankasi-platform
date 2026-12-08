// BL4535: API client for the Sankasi platform backend.
// All endpoints map to the Rust axum routes in crates/server.

const API_BASE = '/api';

export interface User {
  id: string;
  email: string;
  display_name: string;
  is_active: boolean;
  created_at: string;
  /** BL4776: the membership profile label in the current tenant (the user's role). */
  profile?: string | null;
}

export interface Tenant {
  id: string;
  name: string;
  slug: string;
  country_pack: string;
  base_currency: string;
  time_zone: string;
}

export interface LoginResponse {
  user: User;
  session_token: string;
  tenant_id: string;
}

export interface SwitchTenantResponse {
  tenant_id: string;
  role_name: string;
  session_token: string;
}

export interface ObjectDefinition {
  id: string;
  api_name: string;
  label: string;
  label_plural: string;
  description?: string;
  is_custom: boolean;
  is_active: boolean;
}

export interface FieldDefinition {
  id: string;
  api_name: string;
  label: string;
  field_type: string;
  required: boolean;
  type_config: Record<string, unknown>;
}

export interface RecordData {
  id: string;
  [key: string]: unknown;
}

export interface ListResult {
  records: RecordData[];
  total: number;
  page: number;
  page_size: number;
}

// BL4871: inventory and warehouse (EWM) types over the axum endpoints.
export interface InventoryItem {
  id: string;
  sku: string;
  name: string;
  base_uom: string;
  item_type: string;
  valuation_method: string;
  default_warehouse_id: string | null;
  lot_tracked: boolean;
  serial_tracked: boolean;
}

export interface InventoryMovement {
  id: string;
  movement_type: string;
  item_id: string;
  quantity: string;
  uom: string;
  reference_doc: string | null;
}

export interface PutawayStrategy {
  id: string;
  warehouse_id: string;
  name: string;
  strategy_type: string;
  priority: number;
  is_active: boolean;
}

export interface CycleCountPlan {
  id: string;
  warehouse_id: string;
  name: string;
  frequency: string;
  bins_per_run: number;
  is_active: boolean;
}

class ApiClient {
  private token: string | null = null;

  setToken(token: string | null) {
    this.token = token;
  }

  getToken(): string | null {
    return this.token;
  }

  private async request<T>(path: string, options: RequestInit = {}): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      ...(options.headers as Record<string, string> || {}),
    };
    if (this.token) {
      headers['Authorization'] = `Bearer ${this.token}`;
    }
    const res = await fetch(`${API_BASE}${path}`, { ...options, headers });
    if (!res.ok) {
      const body = await res.json().catch(() => ({ error: res.statusText }));
      throw new Error(body.error || `HTTP ${res.status}`);
    }
    if (res.status === 204) return undefined as T;
    return res.json();
  }

  // Auth
  async login(email: string, password: string): Promise<LoginResponse> {
    const resp = await this.request<LoginResponse>('/auth/login', {
      method: 'POST',
      body: JSON.stringify({ email, password }),
    });
    this.setToken(resp.session_token);
    return resp;
  }

  async logout(): Promise<void> {
    await this.request<void>('/auth/logout', { method: 'POST' });
    this.setToken(null);
  }

  async me(): Promise<User> {
    return this.request<User>('/auth/me');
  }

  async listTenants(): Promise<Tenant[]> {
    return this.request<Tenant[]>('/auth/tenants');
  }

  async switchTenant(tenantId: string): Promise<SwitchTenantResponse> {
    const resp = await this.request<SwitchTenantResponse>('/auth/switch-tenant', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId }),
    });
    this.setToken(resp.session_token);
    return resp;
  }

  // Object engine
  async listObjects(): Promise<ObjectDefinition[]> {
    return this.request<ObjectDefinition[]>('/objects');
  }

  async getObjectFields(apiName: string): Promise<FieldDefinition[]> {
    return this.request<FieldDefinition[]>(`/objects/${apiName}/fields`);
  }

  async listRecords(apiName: string, page = 1, pageSize = 25, q?: string): Promise<ListResult> {
    const qs = q ? `&q=${encodeURIComponent(q)}` : '';
    return this.request<ListResult>(`/objects/${apiName}/records?page=${page}&page_size=${pageSize}${qs}`);
  }

  async getRecord(apiName: string, recordId: string): Promise<RecordData> {
    return this.request<RecordData>(`/objects/${apiName}/records/${recordId}`);
  }

  // BL4572: create and update records for CRM operations (lead convert, etc.)
  async createRecord(apiName: string, data: Record<string, unknown>): Promise<RecordData> {
    return this.request<RecordData>(`/objects/${apiName}/records`, {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async updateRecord(apiName: string, recordId: string, data: Record<string, unknown>): Promise<RecordData> {
    return this.request<RecordData>(`/objects/${apiName}/records/${recordId}`, {
      method: 'PATCH',
      body: JSON.stringify(data),
    });
  }

  // BL4780: purchasing and inventory endpoints (typed over the axum routes)
  async validateRequisition(req: Record<string, unknown>): Promise<{
    req_number: string;
    status: string;
    total_amount: string;
    allowed_transitions: [boolean, string][];
  }> {
    return this.request('/purchasing/requisitions/validate', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  async validateGoodsReceipt(receipt: Record<string, unknown>, poLines: [string, string, string][]): Promise<{
    valid: boolean;
    grn_number: string;
  }> {
    return this.request('/purchasing/goods-receipts/validate', {
      method: 'POST',
      body: JSON.stringify({ receipt, po_lines: poLines }),
    });
  }

  async postInventoryReceipt(tenantId: string, input: Record<string, unknown>): Promise<{ movement_id: string }> {
    return this.request('/inventory/receipts', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async postInventoryTransfer(tenantId: string, input: Record<string, unknown>): Promise<{ movement_id: string }> {
    return this.request('/inventory/transfers', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async getStockLevel(tenantId: string, itemId: string, warehouseId: string): Promise<{
    id: string;
    quantity: string;
    available_qty: string;
    uom: string;
  } | null> {
    const qs = `tenant_id=${encodeURIComponent(tenantId)}&item_id=${encodeURIComponent(itemId)}&warehouse_id=${encodeURIComponent(warehouseId)}`;
    return this.request(`/inventory/stock-levels?${qs}`);
  }

  // ---------------------------------------------------------------------------
  // BL4871: inventory and warehouse (EWM) endpoints (crates/server axum routes)
  // ---------------------------------------------------------------------------

  async listInventoryItems(tenantId: string): Promise<{ items: InventoryItem[]; total: number }> {
    return this.request(`/inventory2/items?tenant_id=${encodeURIComponent(tenantId)}`);
  }

  async createInventoryItem(tenantId: string, input: {
    sku: string;
    name: string;
    base_uom: string;
    item_type: string;
    valuation_method: string;
    default_warehouse_id?: string | null;
    lot_tracked: boolean;
    serial_tracked: boolean;
  }): Promise<{ id: string }> {
    return this.request('/inventory2/items', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async getInventoryStockLevel(tenantId: string, itemId: string, warehouseId: string): Promise<{
    quantity: string;
    reserved_qty: string;
    available_qty: string;
  }> {
    const qs = `tenant_id=${encodeURIComponent(tenantId)}&item_id=${encodeURIComponent(itemId)}&warehouse_id=${encodeURIComponent(warehouseId)}`;
    return this.request(`/inventory2/stock-levels?${qs}`);
  }

  async postInventory2Receipt(tenantId: string, input: {
    item_id: string;
    warehouse_id: string;
    uom: string;
    quantity: string | number;
    unit_cost: string;
    reference_doc?: string | null;
  }): Promise<{ movement_id: string }> {
    return this.request('/inventory2/receipts', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async postInventory2Transfer(tenantId: string, input: {
    item_id: string;
    from_warehouse_id: string;
    to_warehouse_id: string;
    uom: string;
    quantity: string | number;
    reference_doc?: string | null;
  }): Promise<{ movement_id: string }> {
    return this.request('/inventory2/transfers', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async listInventoryMovements(tenantId: string): Promise<{ items: InventoryMovement[]; total: number }> {
    return this.request(`/inventory2/movements?tenant_id=${encodeURIComponent(tenantId)}`);
  }

  async createReservation(tenantId: string, input: {
    item_id: string;
    warehouse_id: string;
    uom: string;
    quantity: string | number;
    reference_doc?: string | null;
  }): Promise<{ id: string; status: string }> {
    return this.request('/inventory2/reservations', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async fulfillReservation(tenantId: string, reservationId: string): Promise<{ id: string; status: string }> {
    return this.request(`/inventory2/reservations/${encodeURIComponent(reservationId)}/fulfill?tenant_id=${encodeURIComponent(tenantId)}`, {
      method: 'POST',
      body: JSON.stringify({}),
    });
  }

  async cancelReservation(tenantId: string, reservationId: string): Promise<{ id: string; status: string }> {
    return this.request(`/inventory2/reservations/${encodeURIComponent(reservationId)}/cancel?tenant_id=${encodeURIComponent(tenantId)}`, {
      method: 'POST',
      body: JSON.stringify({}),
    });
  }

  async listPutawayStrategies(tenantId: string, warehouseId: string): Promise<{ items: PutawayStrategy[]; total: number }> {
    return this.request(`/ewm/putaway-strategies?tenant_id=${encodeURIComponent(tenantId)}&warehouse_id=${encodeURIComponent(warehouseId)}`);
  }

  async createPutawayStrategy(tenantId: string, input: {
    warehouse_id: string;
    name: string;
    strategy_type: string;
    priority: number;
    config: Record<string, unknown>;
  }): Promise<{ id: string; name: string; strategy_type: string; priority: number }> {
    return this.request('/ewm/putaway-strategies', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async listCycleCountPlans(tenantId: string): Promise<{ items: CycleCountPlan[]; total: number }> {
    return this.request(`/ewm/cycle-count-plans?tenant_id=${encodeURIComponent(tenantId)}`);
  }

  async createCycleCountPlan(tenantId: string, input: {
    warehouse_id: string;
    name: string;
    frequency: string;
    selection_criteria: Record<string, unknown>;
    bins_per_run: number;
  }): Promise<{ id: string; name: string; frequency: string; bins_per_run: number }> {
    return this.request('/ewm/cycle-count-plans', {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, ...input }),
    });
  }

  async completeCycleCountTask(tenantId: string, taskId: string, countedQuantity: string, countedBy: string): Promise<{
    id: string;
    status: string;
    system_quantity: string;
    counted_quantity: string | null;
    variance: string | null;
  }> {
    return this.request(`/ewm/cycle-count-tasks/${encodeURIComponent(taskId)}/complete`, {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, counted_quantity: countedQuantity, counted_by: countedBy }),
    });
  }

  // ---------------------------------------------------------------------------
  // BL4782: manufacturing and projects endpoints (crates/server axum routes)
  // ---------------------------------------------------------------------------

  // Manufacturing: bills of materials
  async createBom(data: {
    tenant_id: string;
    item_id: string;
    version: string;
    effective_from: string;
    effective_to?: string | null;
  }): Promise<Bom> {
    return this.request<Bom>('/manufacturing/boms', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async listBomLines(bomId: string): Promise<BomLine[]> {
    return this.request<BomLine[]>(`/manufacturing/boms/${bomId}/lines`);
  }

  // Manufacturing: work centres
  async createWorkCentre(data: {
    tenant_id: string;
    code: string;
    name: string;
    capacity_hours_per_day: string;
    labour_rate: string;
    overhead_rate: string;
  }): Promise<WorkCentre> {
    return this.request<WorkCentre>('/manufacturing/work-centres', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  // Manufacturing: routings and operations
  async createRouting(data: { tenant_id: string; item_id: string; version: string }): Promise<Routing> {
    return this.request<Routing>('/manufacturing/routings', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async addRoutingOperation(routingId: string, data: {
    operation_seq: number;
    work_centre_id: string;
    description: string;
    setup_hours: string;
    run_hours_per_unit: string;
    sort_order: number;
  }): Promise<RoutingOperation> {
    return this.request<RoutingOperation>(`/manufacturing/routings/${routingId}/operations`, {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  // Manufacturing: work orders (production orders)
  async createWorkOrder(data: {
    tenant_id: string;
    item_id: string;
    bom_id: string;
    routing_id: string;
    quantity_ordered: string;
    planned_start: string;
    planned_end: string;
    warehouse_id: string;
  }): Promise<ProductionOrder> {
    return this.request<ProductionOrder>('/manufacturing/work-orders', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async transitionWorkOrder(orderId: string, tenantId: string, status: string): Promise<ProductionOrder> {
    return this.request<ProductionOrder>(`/manufacturing/work-orders/${orderId}/transition`, {
      method: 'POST',
      body: JSON.stringify({ tenant_id: tenantId, status }),
    });
  }

  // Projects
  async createProject(data: {
    tenant_id: string;
    project_code: string;
    name: string;
    customer_id?: string | null;
    start_date?: string | null;
    end_date?: string | null;
    currency_code: string;
    description?: string | null;
  }): Promise<ProjectSummary> {
    return this.request<ProjectSummary>('/projects', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async createWbsElement(data: {
    tenant_id: string;
    project_id: string;
    parent_wbs_id?: string | null;
    wbs_code: string;
    name: string;
    is_billing_element: boolean;
    responsible_user_id?: string | null;
  }): Promise<WbsElement> {
    return this.request<WbsElement>('/projects/wbs', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async recordTimeEntry(data: {
    tenant_id: string;
    wbs_element_id: string;
    employee_id: string;
    entry_date: string;
    hours: string;
    hourly_rate: string;
    description?: string | null;
    wip_account_code: string;
    labour_clearing_account_code: string;
    created_by: string;
  }): Promise<TimeEntry> {
    return this.request<TimeEntry>('/projects/time-entries', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async getBudgetVsActuals(wbsElementId: string, tenantId: string): Promise<BudgetVsActuals> {
    return this.request<BudgetVsActuals>(
      `/projects/wbs/${wbsElementId}/budget-vs-actuals?tenant_id=${tenantId}`,
    );
  }

  async computeEarnedValue(data: {
    bac: string;
    planned_value: string;
    earned_value: string;
    actual_cost: string;
    as_of_date: string;
  }): Promise<EarnedValueResponse> {
    return this.request<EarnedValueResponse>('/projects/earned-value', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  // ---------------------------------------------------------------------------
  // BL4785: report builder endpoints (crates/server axum routes over sankasi-reports)
  // ---------------------------------------------------------------------------

  async executeReport(def: {
    report_type: string;
    object_api: string;
    columns: string[];
    filters: { field: string; operator: string; value: unknown }[];
    group_by: string[];
    aggregates: { function: string; field: string; alias?: string | null }[];
    sort: { field: string; direction: string }[];
    limit?: number | null;
    offset?: number | null;
    matrix_column_field?: string | null;
  }): Promise<ReportResult> {
    return this.request<ReportResult>('/reports/execute', {
      method: 'POST',
      body: JSON.stringify(def),
    });
  }

  async exportReportCsv(result: ReportResult): Promise<{ csv: string }> {
    return this.request<{ csv: string }>('/reports/export-csv', {
      method: 'POST',
      body: JSON.stringify(result),
    });
  }

  async createReportSchedule(data: {
    id: string;
    tenant_id: string;
    report_definition_id: string;
    schedule_cron: string;
    delivery_channel: string;
    recipients: string[];
    is_active: boolean;
    last_run_at?: string | null;
    next_run_at?: string | null;
    created_at: string;
  }): Promise<Record<string, unknown>> {
    return this.request('/reports/schedules', {
      method: 'POST',
      body: JSON.stringify(data),
    });
  }

  async validateJoinedReport(def: {
    label: string;
    blocks: { label: string; object_api: string; columns: string[]; filters: unknown[]; sort: unknown[] }[];
  }): Promise<{ valid: boolean }> {
    return this.request<{ valid: boolean }>('/reports/joined', {
      method: 'POST',
      body: JSON.stringify(def),
    });
  }
}

// BL4782: manufacturing and projects response types (mirror the Rust structs)
export interface Bom {
  id: string;
  tenant_id: string;
  item_id: string;
  version: string;
  is_active: boolean;
  effective_from: string;
  effective_to?: string | null;
  created_at: string;
  updated_at: string;
}

export interface BomLine {
  id: string;
  bom_id: string;
  component_item_id: string;
  quantity: string;
  uom: string;
  scrap_pct: string;
  sort_order: number;
}

export interface WorkCentre {
  id: string;
  tenant_id: string;
  code: string;
  name: string;
  capacity_hours_per_day: string;
  labour_rate: string;
  overhead_rate: string;
  is_active: boolean;
  created_at: string;
}

export interface Routing {
  id: string;
  tenant_id: string;
  item_id: string;
  version: string;
  is_active: boolean;
  created_at: string;
}

export interface RoutingOperation {
  id: string;
  routing_id: string;
  operation_seq: number;
  work_centre_id: string;
  description: string;
  setup_hours: string;
  run_hours_per_unit: string;
  sort_order: number;
}

export interface ProductionOrder {
  id: string;
  tenant_id: string;
  order_number: string;
  item_id: string;
  bom_id: string;
  routing_id: string;
  quantity_ordered: string;
  quantity_completed: string;
  status: string;
  planned_start: string;
  planned_end: string;
  actual_start?: string | null;
  actual_end?: string | null;
  warehouse_id: string;
  ledger_doc_id?: string | null;
  created_at: string;
  updated_at: string;
}

export interface ProjectSummary {
  id: string;
  tenant_id: string;
  project_code: string;
  name: string;
  status: string;
  customer_id?: string | null;
  currency_code: string;
}

export interface WbsElement {
  id: string;
  tenant_id: string;
  project_id: string;
  parent_wbs_id?: string | null;
  wbs_code: string;
  name: string;
  level: number;
  is_billing_element: boolean;
  status: string;
}

export interface TimeEntry {
  id: string;
  tenant_id: string;
  wbs_element_id: string;
  employee_id: string;
  entry_date: string;
  hours: string;
  hourly_rate: string;
  amount: string;
  posted: boolean;
  document_id?: string | null;
}

export interface BudgetVsActuals {
  wbs_element_id: string;
  budget_amount: string;
  actual_amount: string;
  variance: string;
  currency_code: string;
}

export interface EarnedValueSnapshot {
  planned_value: string;
  earned_value: string;
  actual_cost: string;
  schedule_variance: string;
  cost_variance: string;
  spi: string;
  cpi: string;
  eac: string;
  etc: string;
  vac: string;
  bac: string;
  as_of_date: string;
}

export interface EarnedValueResponse {
  snapshot: EarnedValueSnapshot;
  health: string;
}

// BL4785: report types (mirror the sankasi-reports Rust structs)
export interface ReportRowData {
  id?: string;
  [key: string]: unknown;
}

export interface ReportResult {
  report_type: string;
  columns: string[];
  rows: ReportRowData[];
  total_count: number;
  matrix_columns?: string[] | null;
}

export const api = new ApiClient();
// ---------------------------------------------------------------------------
// BL4779: finance endpoints (crates/server/src/finance_api.rs axum routes)
// ---------------------------------------------------------------------------

export interface FinanceAccount {
  id: string;
  code: string;
  name: string;
  kind: 'asset' | 'liability' | 'equity' | 'revenue' | 'expense';
  is_group: boolean;
}

export interface FinanceJournalLine {
  account_code: string;
  debit: string;
  credit: string;
}

export interface FinanceJournalEntry {
  id: string;
  doc_number: string;
  doc_type: string;
  posted_at: string;
  description: string;
  lines: FinanceJournalLine[];
}

export interface FinanceOpenItem {
  id: string;
  party_id: string;
  amount: string;
  currency_code: string;
  due_date: string;
  cleared: boolean;
}

export interface FinanceList<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
}

export interface FinanceTrialBalanceRow {
  account_code: string;
  account_name: string;
  debit: string;
  credit: string;
}

export interface FinanceTrialBalance {
  rows: FinanceTrialBalanceRow[];
  total_debit: string;
  total_credit: string;
  is_balanced: boolean;
  difference: string;
}

export interface FinancePnl {
  revenue: string;
  expenses: string;
  net_income: string;
  rows: FinanceTrialBalanceRow[];
}

export interface FinanceBillValidation {
  valid: boolean;
  errors?: string[];
  error?: string;
}

class FinanceApiClient {
  private async request<T>(path: string, options: RequestInit = {}, token: string | null = null): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      ...(options.headers as Record<string, string> || {}),
    };
    if (token) {
      headers['Authorization'] = `Bearer ${token}`;
    }
    const res = await fetch(`${API_BASE}${path}`, { ...options, headers });
    if (!res.ok) {
      const body = await res.json().catch(() => ({ error: res.statusText }));
      throw new Error(body.error || `HTTP ${res.status}`);
    }
    return res.json();
  }

  listAccounts(q = '', page = 1, pageSize = 25, token: string | null = null): Promise<FinanceList<FinanceAccount>> {
    const params = new URLSearchParams({ q, page: String(page), page_size: String(pageSize) });
    return this.request<FinanceList<FinanceAccount>>(`/finance/accounts?${params}`, {}, token);
  }

  listJournal(q = '', page = 1, pageSize = 25, token: string | null = null): Promise<FinanceList<FinanceJournalEntry>> {
    const params = new URLSearchParams({ q, page: String(page), page_size: String(pageSize) });
    return this.request<FinanceList<FinanceJournalEntry>>(`/finance/journal?${params}`, {}, token);
  }

  listArInvoices(q = '', page = 1, pageSize = 25, token: string | null = null): Promise<FinanceList<FinanceOpenItem>> {
    const params = new URLSearchParams({ q, page: String(page), page_size: String(pageSize) });
    return this.request<FinanceList<FinanceOpenItem>>(`/finance/ar-invoices?${params}`, {}, token);
  }

  listApBills(q = '', page = 1, pageSize = 25, token: string | null = null): Promise<FinanceList<FinanceOpenItem>> {
    const params = new URLSearchParams({ q, page: String(page), page_size: String(pageSize) });
    return this.request<FinanceList<FinanceOpenItem>>(`/finance/ap-bills?${params}`, {}, token);
  }

  validateApBill(bill: Record<string, unknown>, token: string | null = null): Promise<FinanceBillValidation> {
    return this.request<FinanceBillValidation>('/finance/ap-bills/validate', {
      method: 'POST',
      body: JSON.stringify({ bill }),
    }, token);
  }

  trialBalance(token: string | null = null): Promise<FinanceTrialBalance> {
    return this.request<FinanceTrialBalance>('/finance/trial-balance', {}, token);
  }

  pnl(token: string | null = null): Promise<FinancePnl> {
    return this.request<FinancePnl>('/finance/pnl', {}, token);
  }
}

export const financeApi = new FinanceApiClient();
