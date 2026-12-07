// BL4781: HR pages — Employees, Org units (departments), Leave requests
// with approvals and Payroll runs with payslips, wired to the shipped
// /api/hr/* endpoints. Flat Sankasi tokens, keyboard and screen-reader
// accessible, no gloss. Each page: list with search + paging, detail,
// create forms with validation, empty and error states.

import React from 'react';
import { tokens } from './tokens';
import { Button, Card, Input, Select } from './components';
import { api } from './api';

// ---------------------------------------------------------------------------
// Typed client for the /api/hr/* endpoints
// ---------------------------------------------------------------------------

export interface HrEmployee {
  id: string;
  data: Record<string, unknown>;
}

export interface HrOrgUnit {
  id: string;
  data: Record<string, unknown>;
}

export interface LeaveRequest {
  id: string;
  employee_number: string;
  absence_type: string;
  start_date: string;
  end_date: string;
  reason?: string | null;
  status: string;
  created_at: string;
}

export interface PaySlip {
  id: string;
  run_id: string;
  employee_number: string;
  employee_name: string;
  month: string;
  gross_pay: string | number;
  total_deductions: string | number;
  net_pay: string | number;
  lines: unknown;
}

export interface PayrollRun {
  id: string;
  period_month: string;
  status: string;
  employee_count: number;
  total_net: string | number;
  payslips: PaySlip[];
  created_at: string;
}

interface Paged<T> {
  records: T[];
  total: number;
  page: number;
  page_size: number;
}

export class HrApi {
  private async request<T>(path: string, options: RequestInit = {}): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      ...((options.headers as Record<string, string>) || {}),
    };
    const token = api.getToken();
    if (token) headers['Authorization'] = `Bearer ${token}`;
    const res = await fetch(`/api${path}`, { ...options, headers });
    if (!res.ok) {
      const body = await res.json().catch(() => ({ error: res.statusText }));
      throw new Error(body.error || `HTTP ${res.status}`);
    }
    return res.json();
  }

  listEmployees(page = 1, q = '') {
    return this.request<Paged<HrEmployee>>(
      `/hr/employees?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  getEmployee(id: string) {
    return this.request<HrEmployee>(`/hr/employees/${id}`);
  }
  createEmployee(input: {
    employee_number: string;
    first_name: string;
    last_name: string;
    email?: string;
    phone?: string;
    department_id?: string;
  }) {
    return this.request<{ id: string }>('/hr/employees', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  updateEmployee(
    id: string,
    input: { first_name?: string; last_name?: string; email?: string; phone?: string },
  ) {
    return this.request<{ id: string }>(`/hr/employees/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(input),
    });
  }
  listOrgUnits(page = 1, q = '') {
    return this.request<Paged<HrOrgUnit>>(
      `/hr/org-units?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  createOrgUnit(input: {
    name: string;
    department_code?: string;
    parent_department_id?: string;
    description?: string;
  }) {
    return this.request<{ id: string }>('/hr/org-units', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  listLeaveRequests(page = 1, q = '') {
    return this.request<Paged<LeaveRequest>>(
      `/hr/leave-requests?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  createLeaveRequest(input: {
    employee_number: string;
    absence_type: string;
    start_date: string;
    end_date: string;
    reason?: string;
  }) {
    return this.request<{ id: string; status: string }>('/hr/leave-requests', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  decideLeaveRequest(id: string, decision: 'approved' | 'rejected') {
    return this.request<{ id: string; status: string }>(
      `/hr/leave-requests/${id}/approve`,
      { method: 'POST', body: JSON.stringify({ decision }) },
    );
  }
  listPayrollRuns() {
    return this.request<{ records: PayrollRun[]; total: number }>('/hr/payroll/runs');
  }
  getPayrollRun(id: string) {
    return this.request<PayrollRun>(`/hr/payroll/runs/${id}`);
  }
  createPayrollRun(input: {
    period_month: string;
    employees: Array<{
      employee_number: string;
      employee_name?: string;
      basic: number;
      hra?: number;
      da?: number;
      other_allowances?: number;
      state_code?: string;
    }>;
    tds_regime?: 'old' | 'new';
  }) {
    return this.request<{ id: string; status: string }>('/hr/payroll/runs', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
}

export const hrApi = new HrApi();

// BL4781: whether an apiName is one of the fixed HR pages.
export function isHrPage(apiName: string): boolean {
  return ['hr-employees', 'hr-org-units', 'hr-leave', 'hr-payroll'].includes(apiName);
}

// ---------------------------------------------------------------------------
// Shared page pieces
// ---------------------------------------------------------------------------

const base: React.CSSProperties = {
  fontFamily: tokens.fontFamily,
  fontSize: tokens.fontSizeSm,
  color: tokens.fg,
};

const thStyle: React.CSSProperties = {
  textAlign: 'left',
  padding: tokens.space2,
  borderBottom: `1px solid ${tokens.border}`,
  color: tokens.fgMuted,
  fontWeight: 600,
};

const rowStyle: React.CSSProperties = { borderBottom: `1px solid ${tokens.border}` };

function EmptyState({ message }: { message: string }) {
  return (
    <div role="status" style={{ ...base, color: tokens.fgMuted, padding: tokens.space8, textAlign: 'center' }}>
      {message}
    </div>
  );
}

function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <div
      role="alert"
      style={{ ...base, color: tokens.danger, padding: tokens.space4, display: 'flex', gap: tokens.space3, alignItems: 'center' }}
    >
      <span>{message}</span>
      {onRetry && (
        <Button variant="secondary" onClick={onRetry} aria-label="Retry">
          Retry
        </Button>
      )}
    </div>
  );
}

function Pager({ page, totalPages, onPageChange }: { page: number; totalPages: number; onPageChange: (p: number) => void }) {
  return (
    <nav aria-label="Pagination" style={{ display: 'flex', gap: tokens.space3, alignItems: 'center', marginTop: tokens.space4 }}>
      <Button variant="secondary" disabled={page <= 1} onClick={() => onPageChange(page - 1)} aria-label="Previous page">
        Previous
      </Button>
      <span style={{ ...base, color: tokens.fgMuted }}>
        Page {page} of {Math.max(1, totalPages)}
      </span>
      <Button variant="secondary" disabled={page >= totalPages} onClick={() => onPageChange(page + 1)} aria-label="Next page">
        Next
      </Button>
    </nav>
  );
}

function SearchBox({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  return (
    <div style={{ marginBottom: tokens.space4 }}>
      <Input
        label={label}
        type="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Search…"
        aria-label={label}
      />
    </div>
  );
}

function fmt(n: string | number): string {
  const v = typeof n === 'string' ? parseFloat(n) : n;
  return Number.isFinite(v) ? v.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 }) : String(n);
}

const statusColour: Record<string, string> = {
  pending: tokens.accent,
  approved: tokens.success,
  rejected: tokens.danger,
};

// ---------------------------------------------------------------------------
// Employees page (list, search, paging, detail, create + edit forms)
// ---------------------------------------------------------------------------

export function HrEmployeesPage() {
  const [records, setRecords] = React.useState<HrEmployee[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [selected, setSelected] = React.useState<HrEmployee | null>(null);
  const [showCreate, setShowCreate] = React.useState(false);
  const [showEdit, setShowEdit] = React.useState(false);

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    hrApi.listEmployees(p, query)
      .then((r) => {
        setRecords(r.records);
        setTotal(r.total);
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load employees'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);
  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps

  const totalPages = Math.max(1, Math.ceil(total / 25));

  if (selected) {
    const d = selected.data;
    return (
      <Card title={String(d['first_name'] ?? '') + ' ' + String(d['last_name'] ?? '')}>
        <dl aria-label="Employee detail" style={{ ...base, display: 'grid', gridTemplateColumns: '160px 1fr', rowGap: tokens.space2 }}>
          <dt>Employee number</dt><dd>{String(d['employee_number'] ?? '—')}</dd>
          <dt>Work email</dt><dd>{String(d['email'] ?? '—')}</dd>
          <dt>Work phone</dt><dd>{String(d['phone'] ?? '—')}</dd>
          <dt>Department</dt><dd>{String(d['department_id'] ?? '—')}</dd>
        </dl>
        <div style={{ display: 'flex', gap: tokens.space3, marginTop: tokens.space4 }}>
          <Button onClick={() => setShowEdit(true)}>Edit</Button>
          <Button variant="secondary" onClick={() => { setSelected(null); load(page, q); }}>Back to list</Button>
        </div>
        {showEdit && (
          <EmployeeEditForm
            employee={selected}
            onDone={() => { setShowEdit(false); setSelected(null); load(page, q); }}
            onCancel={() => setShowEdit(false)}
          />
        )}
      </Card>
    );
  }

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <SearchBox value={q} onChange={setQ} label="Search employees" />
        <Button onClick={() => setShowCreate((v) => !v)}>New employee</Button>
      </div>
      {showCreate && (
        <EmployeeCreateForm
          onDone={() => { setShowCreate(false); load(1, ''); }}
          onCancel={() => setShowCreate(false)}
        />
      )}
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {!loading && !error && records.length === 0 && <EmptyState message="No employees found" />}
      {!loading && !error && records.length > 0 && (
        <table aria-label="Employees" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>Number</th>
              <th scope="col" style={thStyle}>Name</th>
              <th scope="col" style={thStyle}>Email</th>
            </tr>
          </thead>
          <tbody>
            {records.map((r) => (
              <tr key={r.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>
                  <button
                    type="button"
                    onClick={() => setSelected(r)}
                    style={{ background: 'none', border: 'none', color: tokens.accent, cursor: 'pointer', padding: 0, font: 'inherit' }}
                  >
                    {String(r.data['employee_number'] ?? r.id.slice(0, 8))}
                  </button>
                </td>
                <td style={{ padding: tokens.space2 }}>
                  {String(r.data['first_name'] ?? '')} {String(r.data['last_name'] ?? '')}
                </td>
                <td style={{ padding: tokens.space2 }}>{String(r.data['email'] ?? '—')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {!loading && !error && records.length > 0 && <Pager page={page} totalPages={totalPages} onPageChange={setPage} />}
    </div>
  );
}

function EmployeeCreateForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [employeeNumber, setEmployeeNumber] = React.useState('');
  const [firstName, setFirstName] = React.useState('');
  const [lastName, setLastName] = React.useState('');
  const [email, setEmail] = React.useState('');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!employeeNumber.trim()) { setFormError('Employee number is required'); return; }
    if (!firstName.trim()) { setFormError('First name is required'); return; }
    if (!lastName.trim()) { setFormError('Last name is required'); return; }
    if (email.trim() && !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) {
      setFormError('Work email must be a valid address');
      return;
    }
    setSaving(true);
    try {
      await hrApi.createEmployee({
        employee_number: employeeNumber.trim(),
        first_name: firstName.trim(),
        last_name: lastName.trim(),
        email: email.trim() || undefined,
      });
      onDone();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card title="New employee">
      {formError && <div role="alert" style={{ ...base, color: tokens.danger, marginBottom: tokens.space3 }}>{formError}</div>}
      <form aria-label="Create employee form" onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Input label="Employee number" value={employeeNumber} onChange={(e) => setEmployeeNumber(e.target.value)} required />
        <Input label="First name" value={firstName} onChange={(e) => setFirstName(e.target.value)} required />
        <Input label="Last name" value={lastName} onChange={(e) => setLastName(e.target.value)} required />
        <Input label="Work email" type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
        <div style={{ display: 'flex', gap: tokens.space3 }}>
          <Button type="submit" disabled={saving}>{saving ? 'Saving…' : 'Create employee'}</Button>
          <Button type="button" variant="secondary" onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Card>
  );
}

function EmployeeEditForm({ employee, onDone, onCancel }: { employee: HrEmployee; onDone: () => void; onCancel: () => void }) {
  const d = employee.data;
  const [firstName, setFirstName] = React.useState(String(d['first_name'] ?? ''));
  const [lastName, setLastName] = React.useState(String(d['last_name'] ?? ''));
  const [email, setEmail] = React.useState(String(d['email'] ?? ''));
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!firstName.trim()) { setFormError('First name must not be blank'); return; }
    if (!lastName.trim()) { setFormError('Last name must not be blank'); return; }
    setSaving(true);
    try {
      await hrApi.updateEmployee(employee.id, {
        first_name: firstName.trim(),
        last_name: lastName.trim(),
        email: email.trim() || undefined,
      });
      onDone();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Update failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card title="Edit employee">
      {formError && <div role="alert" style={{ ...base, color: tokens.danger, marginTop: tokens.space3 }}>{formError}</div>}
      <form onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480, marginTop: tokens.space3 }}>
        <Input label="First name" value={firstName} onChange={(e) => setFirstName(e.target.value)} required />
        <Input label="Last name" value={lastName} onChange={(e) => setLastName(e.target.value)} required />
        <Input label="Work email" type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
        <div style={{ display: 'flex', gap: tokens.space3 }}>
          <Button type="submit" disabled={saving}>{saving ? 'Saving…' : 'Save changes'}</Button>
          <Button type="button" variant="secondary" onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Org units page
// ---------------------------------------------------------------------------

export function HrOrgUnitsPage() {
  const [records, setRecords] = React.useState<HrOrgUnit[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [showCreate, setShowCreate] = React.useState(false);

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    hrApi.listOrgUnits(p, query)
      .then((r) => {
        setRecords(r.records);
        setTotal(r.total);
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load org units'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);
  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <SearchBox value={q} onChange={setQ} label="Search org units" />
        <Button onClick={() => setShowCreate((v) => !v)}>New org unit</Button>
      </div>
      {showCreate && <OrgUnitCreateForm onDone={() => { setShowCreate(false); load(1, ''); }} onCancel={() => setShowCreate(false)} />}
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {!loading && !error && records.length === 0 && <EmptyState message="No org units found" />}
      {!loading && !error && records.length > 0 && (
        <table aria-label="Org units" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>Name</th>
              <th scope="col" style={thStyle}>Code</th>
              <th scope="col" style={thStyle}>Description</th>
            </tr>
          </thead>
          <tbody>
            {records.map((r) => (
              <tr key={r.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{String(r.data['name'] ?? '—')}</td>
                <td style={{ padding: tokens.space2 }}>{String(r.data['department_code'] ?? '—')}</td>
                <td style={{ padding: tokens.space2 }}>{String(r.data['description'] ?? '—')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {!loading && !error && records.length > 0 && <Pager page={page} totalPages={totalPages} onPageChange={setPage} />}
    </div>
  );
}

function OrgUnitCreateForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [name, setName] = React.useState('');
  const [code, setCode] = React.useState('');
  const [description, setDescription] = React.useState('');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!name.trim()) { setFormError('Name is required'); return; }
    setSaving(true);
    try {
      await hrApi.createOrgUnit({ name: name.trim(), department_code: code.trim() || undefined, description: description.trim() || undefined });
      onDone();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card title="New org unit">
      {formError && <div role="alert" style={{ ...base, color: tokens.danger, marginBottom: tokens.space3 }}>{formError}</div>}
      <form aria-label="Create org unit form" onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Input label="Name" value={name} onChange={(e) => setName(e.target.value)} required />
        <Input label="Code" value={code} onChange={(e) => setCode(e.target.value)} />
        <Input label="Description" value={description} onChange={(e) => setDescription(e.target.value)} />
        <div style={{ display: 'flex', gap: tokens.space3 }}>
          <Button type="submit" disabled={saving}>{saving ? 'Saving…' : 'Create org unit'}</Button>
          <Button type="button" variant="secondary" onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Leave requests page (list + create + approve/reject)
// ---------------------------------------------------------------------------

export function HrLeavePage() {
  const [records, setRecords] = React.useState<LeaveRequest[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [showCreate, setShowCreate] = React.useState(false);
  const [actionError, setActionError] = React.useState('');

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    hrApi.listLeaveRequests(p, query)
      .then((r) => {
        setRecords(r.records);
        setTotal(r.total);
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load leave requests'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);
  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps

  const decide = async (id: string, decision: 'approved' | 'rejected') => {
    setActionError('');
    try {
      await hrApi.decideLeaveRequest(id, decision);
      load(page, q);
    } catch (err) {
      setActionError(err instanceof Error ? err.message : 'Decision failed');
    }
  };

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <SearchBox value={q} onChange={setQ} label="Search leave requests" />
        <Button onClick={() => setShowCreate((v) => !v)}>New leave request</Button>
      </div>
      {showCreate && <LeaveCreateForm onDone={() => { setShowCreate(false); load(1, ''); }} onCancel={() => setShowCreate(false)} />}
      {actionError && <div role="alert" style={{ ...base, color: tokens.danger, padding: tokens.space2 }}>{actionError}</div>}
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {!loading && !error && records.length === 0 && <EmptyState message="No leave requests found" />}
      {!loading && !error && records.length > 0 && (
        <table aria-label="Leave requests" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>Employee</th>
              <th scope="col" style={thStyle}>Type</th>
              <th scope="col" style={thStyle}>From</th>
              <th scope="col" style={thStyle}>To</th>
              <th scope="col" style={thStyle}>Status</th>
              <th scope="col" style={thStyle}>Actions</th>
            </tr>
          </thead>
          <tbody>
            {records.map((r) => (
              <tr key={r.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{r.employee_number}</td>
                <td style={{ padding: tokens.space2 }}>{r.absence_type}</td>
                <td style={{ padding: tokens.space2 }}>{r.start_date}</td>
                <td style={{ padding: tokens.space2 }}>{r.end_date}</td>
                <td style={{ padding: tokens.space2, color: statusColour[r.status] ?? tokens.fg }}>{r.status}</td>
                <td style={{ padding: tokens.space2 }}>
                  {r.status === 'pending' ? (
                    <span style={{ display: 'flex', gap: tokens.space2 }}>
                      <Button onClick={() => decide(r.id, 'approved')} aria-label={`Approve request ${r.id}`}>Approve</Button>
                      <Button variant="secondary" onClick={() => decide(r.id, 'rejected')} aria-label={`Reject request ${r.id}`}>Reject</Button>
                    </span>
                  ) : (
                    <span aria-label={`Request ${r.id} decided`}>—</span>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {!loading && !error && records.length > 0 && <Pager page={page} totalPages={totalPages} onPageChange={setPage} />}
    </div>
  );
}

function LeaveCreateForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [employeeNumber, setEmployeeNumber] = React.useState('');
  const [absenceType, setAbsenceType] = React.useState('annual');
  const [startDate, setStartDate] = React.useState('');
  const [endDate, setEndDate] = React.useState('');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!employeeNumber.trim()) { setFormError('Employee number is required'); return; }
    if (!startDate) { setFormError('Start date is required'); return; }
    if (!endDate) { setFormError('End date is required'); return; }
    if (endDate < startDate) { setFormError('End date must be on or after start date'); return; }
    setSaving(true);
    try {
      await hrApi.createLeaveRequest({
        employee_number: employeeNumber.trim(),
        absence_type: absenceType,
        start_date: startDate,
        end_date: endDate,
      });
      onDone();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card title="New leave request">
      {formError && <div role="alert" style={{ ...base, color: tokens.danger, marginBottom: tokens.space3 }}>{formError}</div>}
      <form aria-label="Create leave form" onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Input label="Employee number" value={employeeNumber} onChange={(e) => setEmployeeNumber(e.target.value)} required />
        <Select
          label="Type"
          value={absenceType}
          onChange={(e) => setAbsenceType(e.target.value)}
          options={[
            { value: 'annual', label: 'Annual leave' },
            { value: 'sick', label: 'Sick leave' },
            { value: 'unpaid', label: 'Unpaid leave' },
          ]}
        />
        <Input label="Start date" type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} required />
        <Input label="End date" type="date" value={endDate} onChange={(e) => setEndDate(e.target.value)} required />
        <div style={{ display: 'flex', gap: tokens.space3 }}>
          <Button type="submit" disabled={saving}>{saving ? 'Saving…' : 'Submit request'}</Button>
          <Button type="button" variant="secondary" onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Payroll runs page (list + detail with payslips + create form)
// ---------------------------------------------------------------------------

export function HrPayrollPage() {
  const [runs, setRuns] = React.useState<PayrollRun[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [selected, setSelected] = React.useState<PayrollRun | null>(null);
  const [showCreate, setShowCreate] = React.useState(false);

  const load = React.useCallback(() => {
    setLoading(true);
    setError('');
    hrApi.listPayrollRuns()
      .then((r) => setRuns(r.records))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load payroll runs'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    load();
  }, [load]);

  if (selected) {
    return (
      <Card title={`Payroll run ${selected.period_month}`}>
        <div style={{ ...base, color: tokens.fgMuted, marginBottom: tokens.space3 }}>
          {selected.employee_count} payslips · status {selected.status} · total net {fmt(selected.total_net)}
        </div>
        {selected.payslips.length === 0 ? (
          <EmptyState message="No payslips in this run" />
        ) : (
          <table aria-label="Payslips" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
            <thead>
              <tr>
                <th scope="col" style={thStyle}>Employee</th>
                <th scope="col" style={thStyle}>Gross</th>
                <th scope="col" style={thStyle}>Deductions</th>
                <th scope="col" style={thStyle}>Net</th>
              </tr>
            </thead>
            <tbody>
              {selected.payslips.map((s) => (
                <tr key={s.id} style={rowStyle}>
                  <td style={{ padding: tokens.space2 }}>{s.employee_name || s.employee_number}</td>
                  <td style={{ padding: tokens.space2 }}>{fmt(s.gross_pay)}</td>
                  <td style={{ padding: tokens.space2 }}>{fmt(s.total_deductions)}</td>
                  <td style={{ padding: tokens.space2 }}>{fmt(s.net_pay)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <div style={{ marginTop: tokens.space4 }}>
          <Button variant="secondary" onClick={() => { setSelected(null); load(); }}>Back to runs</Button>
        </div>
      </Card>
    );
  }

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <h2 style={{ ...base, fontSize: tokens.fontSizeLg, margin: 0 }}>Payroll runs</h2>
        <Button onClick={() => setShowCreate((v) => !v)}>New payroll run</Button>
      </div>
      {showCreate && <PayrollRunCreateForm onDone={() => { setShowCreate(false); load(); }} onCancel={() => setShowCreate(false)} />}
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={load} />}
      {!loading && !error && runs.length === 0 && <EmptyState message="No payroll runs yet" />}
      {!loading && !error && runs.length > 0 && (
        <table aria-label="Payroll runs" style={{ ...base, width: '100%', borderCollapse: 'collapse', marginTop: tokens.space3 }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>Period</th>
              <th scope="col" style={thStyle}>Employees</th>
              <th scope="col" style={thStyle}>Total net</th>
              <th scope="col" style={thStyle}>Status</th>
            </tr>
          </thead>
          <tbody>
            {runs.map((r) => (
              <tr key={r.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>
                  <button
                    type="button"
                    onClick={() => setSelected(r)}
                    style={{ background: 'none', border: 'none', color: tokens.accent, cursor: 'pointer', padding: 0, font: 'inherit' }}
                  >
                    {r.period_month}
                  </button>
                </td>
                <td style={{ padding: tokens.space2 }}>{r.employee_count}</td>
                <td style={{ padding: tokens.space2 }}>{fmt(r.total_net)}</td>
                <td style={{ padding: tokens.space2 }}>{r.status}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function PayrollRunCreateForm({ onDone, onCancel }: { onDone: () => void; onCancel: () => void }) {
  const [periodMonth, setPeriodMonth] = React.useState('');
  const [employeeNumber, setEmployeeNumber] = React.useState('');
  const [basic, setBasic] = React.useState('');
  const [hra, setHra] = React.useState('');
  const [stateCode, setStateCode] = React.useState('KA');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!/^\d{4}-\d{2}$/.test(periodMonth.trim())) { setFormError('Period month must be YYYY-MM'); return; }
    if (!employeeNumber.trim()) { setFormError('Employee number is required'); return; }
    const basicNum = Number(basic);
    if (!Number.isFinite(basicNum) || basicNum <= 0) { setFormError('Basic salary must be a positive number'); return; }
    const hraNum = hra.trim() ? Number(hra) : undefined;
    if (hraNum !== undefined && (!Number.isFinite(hraNum) || hraNum < 0)) { setFormError('HRA must be zero or more'); return; }
    setSaving(true);
    try {
      await hrApi.createPayrollRun({
        period_month: periodMonth.trim(),
        employees: [{
          employee_number: employeeNumber.trim(),
          basic: basicNum,
          hra: hraNum,
          state_code: stateCode,
        }],
      });
      onDone();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Card title="New payroll run">
      {formError && <div role="alert" style={{ ...base, color: tokens.danger, marginBottom: tokens.space3 }}>{formError}</div>}
      <form aria-label="Create payroll run form" onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Input label="Period month (YYYY-MM)" value={periodMonth} onChange={(e) => setPeriodMonth(e.target.value)} required />
        <Input label="Employee number" value={employeeNumber} onChange={(e) => setEmployeeNumber(e.target.value)} required />
        <Input label="Basic salary" type="number" value={basic} onChange={(e) => setBasic(e.target.value)} required />
        <Input label="HRA" type="number" value={hra} onChange={(e) => setHra(e.target.value)} />
        <Select
          label="State (professional tax)"
          value={stateCode}
          onChange={(e) => setStateCode(e.target.value)}
          options={[
            { value: 'KA', label: 'Karnataka' },
            { value: 'MH', label: 'Maharashtra' },
            { value: 'TN', label: 'Tamil Nadu' },
          ]}
        />
        <div style={{ display: 'flex', gap: tokens.space3 }}>
          <Button type="submit" disabled={saving}>{saving ? 'Computing…' : 'Compute run'}</Button>
          <Button type="button" variant="secondary" onClick={onCancel}>Cancel</Button>
        </div>
      </form>
    </Card>
  );
}
