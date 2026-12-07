// BL4783: Admin and security pages — users, roles and permissions,
// segregation-of-duties conflicts, the audit log viewer and tenant
// settings, wired to the shipped /api/admin/* endpoints. Flat Sankasi
// tokens, keyboard and screen-reader accessible, no gloss.

import React from 'react';
import { tokens } from './tokens';
import { Button, Card, Input, Select } from './components';
import { api } from './api';

// ---------------------------------------------------------------------------
// Typed client for the /api/admin/* endpoints
// ---------------------------------------------------------------------------

export interface AdminUser {
  id: string;
  email: string;
  profile: string | null;
  tenant_id: string | null;
  is_active: boolean;
  created_at: string;
}

export interface AdminObjectPerm {
  object: string;
  permissions: string;
}

export interface AdminRole {
  id: string;
  api_name: string;
  label: string;
  is_system: boolean;
  kind: 'profile' | 'permission_set';
  object_permissions: AdminObjectPerm[];
}

export interface SodViolation {
  user_id: string;
  user_email: string;
  rule_id: string;
  rule_name: string;
  rule_type: string;
  risk_level: string;
}

export interface AuditEvent {
  seq: number;
  actor_id: string;
  action: string;
  entity: string;
  entity_id: string | null;
  before: Record<string, unknown> | null;
  after: Record<string, unknown> | null;
  created_at: string;
}

export interface TenantSettings {
  id: string;
  name: string;
  country_pack: string;
  base_currency: string;
  time_zone: string;
  fiscal_year_end_month: number;
}

interface Paged<T> {
  records: T[];
  total: number;
  page: number;
  page_size: number;
}

export class AdminApi {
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

  listUsers(page = 1, q = '') {
    return this.request<Paged<AdminUser>>(`/admin/users?page=${page}&q=${encodeURIComponent(q)}`);
  }

  listRoles(q = '') {
    return this.request<{ records: AdminRole[]; total: number }>(
      `/admin/profiles?q=${encodeURIComponent(q)}`,
    );
  }

  listSodViolations(tenantId?: string) {
    const q = tenantId ? `?tenant_id=${encodeURIComponent(tenantId)}` : '';
    return this.request<{ violations: SodViolation[]; total: number }>(`/admin/sod${q}`);
  }

  listAudit(page = 1, q = '') {
    return this.request<Paged<AuditEvent>>(`/admin/audit?page=${page}&q=${encodeURIComponent(q)}`);
  }

  getTenantSettings(tenantId?: string) {
    const q = tenantId ? `?tenant_id=${encodeURIComponent(tenantId)}` : '';
    return this.request<TenantSettings>(`/admin/tenant${q}`);
  }

  updateTenantSettings(data: {
    id: string;
    name?: string;
    country_pack?: string;
    base_currency?: string;
    time_zone?: string;
    fiscal_year_end_month?: number;
  }) {
    return this.request<{ updated: boolean }>('/admin/tenant', {
      method: 'PUT',
      body: JSON.stringify(data),
    });
  }
}

export const adminApi = new AdminApi();

// BL4783: whether an apiName is one of the fixed admin/security pages.
export function isAdminPage(apiName: string): boolean {
  return ['admin-users', 'admin-roles', 'admin-sod', 'admin-audit', 'admin-tenant'].includes(apiName);
}

// ---------------------------------------------------------------------------
// Shared pieces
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
  textTransform: 'uppercase',
  fontSize: tokens.fontSizeXs,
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

function useDebouncedSearch(
  load: (p: number, q: string) => void,
  q: string,
  page: number,
) {
  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);
  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps
}

// ---------------------------------------------------------------------------
// Users page
// ---------------------------------------------------------------------------

export function AdminUsersPage() {
  const [records, setRecords] = React.useState<AdminUser[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    adminApi.listUsers(p, query)
      .then((r) => {
        setRecords(r.records);
        setTotal(r.total);
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load users'))
      .finally(() => setLoading(false));
  }, []);

  useDebouncedSearch(load, q, page);

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <SearchBox value={q} onChange={setQ} label="Search users" />
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {!loading && !error && records.length === 0 && <EmptyState message="No users found" />}
      {!loading && !error && records.length > 0 && (
        <table aria-label="Users" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>Email</th>
              <th scope="col" style={thStyle}>Profile</th>
              <th scope="col" style={thStyle}>Active</th>
              <th scope="col" style={thStyle}>Created</th>
            </tr>
          </thead>
          <tbody>
            {records.map((u) => (
              <tr key={u.id} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{u.email}</td>
                <td style={{ padding: tokens.space2 }}>{u.profile ?? '—'}</td>
                <td style={{ padding: tokens.space2 }}>{u.is_active ? 'Yes' : 'No'}</td>
                <td style={{ padding: tokens.space2 }}>{new Date(u.created_at).toLocaleDateString()}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {!loading && !error && records.length > 0 && <Pager page={page} totalPages={totalPages} onPageChange={setPage} />}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Roles and permissions page
// ---------------------------------------------------------------------------

export function AdminRolesPage() {
  const [roles, setRoles] = React.useState<AdminRole[]>([]);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  const load = React.useCallback((query: string) => {
    setLoading(true);
    setError('');
    adminApi.listRoles(query)
      .then((r) => setRoles(r.records))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load roles'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(q), 250);
    return () => clearTimeout(t);
  }, [q, load]);

  return (
    <div>
      <SearchBox value={q} onChange={setQ} label="Search roles and permission sets" />
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={() => load(q)} />}
      {!loading && !error && roles.length === 0 && <EmptyState message="No roles found" />}
      {!loading && !error &&
        roles.map((r) => (
          <Card key={r.id} title={`${r.label}${r.is_system ? ' (system)' : ''}`}>
            <div style={{ ...base, color: tokens.fgMuted, marginBottom: tokens.space2 }}>
              {r.kind === 'profile' ? 'Profile' : 'Permission set'} · {r.api_name}
            </div>
            {r.object_permissions.length === 0 ? (
              <div role="status" style={{ ...base, color: tokens.fgMuted }}>No object grants</div>
            ) : (
              <ul style={{ listStyle: 'none', padding: 0, margin: 0 }} aria-label={`Permissions of ${r.label}`}>
                {r.object_permissions.map((p) => (
                  <li key={p.object} style={{ padding: tokens.space1, display: 'flex', gap: tokens.space3 }}>
                    <span style={{ minWidth: 140 }}>{p.object}</span>
                    <span aria-label={`${p.object} permissions ${p.permissions}`}>{p.permissions || 'none'}</span>
                  </li>
                ))}
              </ul>
            )}
          </Card>
        ))}
    </div>
  );
}

// ---------------------------------------------------------------------------
// SoD conflicts page
// ---------------------------------------------------------------------------

const riskColour: Record<string, string> = {
  low: tokens.success,
  medium: tokens.accent,
  high: tokens.danger,
  critical: tokens.danger,
};

export function AdminSodPage() {
  const [violations, setViolations] = React.useState<SodViolation[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  const load = React.useCallback(() => {
    setLoading(true);
    setError('');
    adminApi.listSodViolations()
      .then((r) => setViolations(r.violations))
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load SoD conflicts'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    load();
  }, [load]);

  return (
    <div>
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={load} />}
      {!loading && !error && violations.length === 0 && (
        <EmptyState message="No segregation-of-duties conflicts" />
      )}
      {!loading && !error && violations.length > 0 && (
        <table aria-label="SoD conflicts" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>User</th>
              <th scope="col" style={thStyle}>Rule</th>
              <th scope="col" style={thStyle}>Type</th>
              <th scope="col" style={thStyle}>Risk</th>
            </tr>
          </thead>
          <tbody>
            {violations.map((v, i) => (
              <tr key={`${v.user_id}-${v.rule_id}-${i}`} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{v.user_email}</td>
                <td style={{ padding: tokens.space2 }}>{v.rule_name}</td>
                <td style={{ padding: tokens.space2 }}>{v.rule_type}</td>
                <td style={{ padding: tokens.space2, color: riskColour[v.risk_level] ?? tokens.fg }}>
                  {v.risk_level}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Audit log viewer
// ---------------------------------------------------------------------------

export function AdminAuditPage() {
  const [records, setRecords] = React.useState<AuditEvent[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    adminApi.listAudit(p, query)
      .then((r) => {
        setRecords(r.records);
        setTotal(r.total);
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load audit log'))
      .finally(() => setLoading(false));
  }, []);

  useDebouncedSearch(load, q, page);

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <SearchBox value={q} onChange={setQ} label="Search audit log" />
      {loading && <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>}
      {!loading && error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {!loading && !error && records.length === 0 && <EmptyState message="No audit events found" />}
      {!loading && !error && records.length > 0 && (
        <table aria-label="Audit log" style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              <th scope="col" style={thStyle}>Seq</th>
              <th scope="col" style={thStyle}>Action</th>
              <th scope="col" style={thStyle}>Entity</th>
              <th scope="col" style={thStyle}>Actor</th>
              <th scope="col" style={thStyle}>When</th>
            </tr>
          </thead>
          <tbody>
            {records.map((e) => (
              <tr key={e.seq} style={rowStyle}>
                <td style={{ padding: tokens.space2 }}>{e.seq}</td>
                <td style={{ padding: tokens.space2 }}>{e.action}</td>
                <td style={{ padding: tokens.space2 }}>
                  {e.entity}
                  {e.entity_id ? ` (${e.entity_id.slice(0, 8)})` : ''}
                </td>
                <td style={{ padding: tokens.space2 }}>{e.actor_id.slice(0, 8)}</td>
                <td style={{ padding: tokens.space2 }}>{new Date(e.created_at).toLocaleString()}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {!loading && !error && records.length > 0 && <Pager page={page} totalPages={totalPages} onPageChange={setPage} />}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Tenant settings page
// ---------------------------------------------------------------------------

export function AdminTenantPage() {
  const [settings, setSettings] = React.useState<TenantSettings | null>(null);
  const [name, setName] = React.useState('');
  const [countryPack, setCountryPack] = React.useState('');
  const [baseCurrency, setBaseCurrency] = React.useState('');
  const [timeZone, setTimeZone] = React.useState('');
  const [fyMonth, setFyMonth] = React.useState('12');
  const [loading, setLoading] = React.useState(true);
  const [saving, setSaving] = React.useState(false);
  const [error, setError] = React.useState('');
  const [formError, setFormError] = React.useState('');
  const [saved, setSaved] = React.useState(false);

  const load = React.useCallback(() => {
    setLoading(true);
    setError('');
    adminApi.getTenantSettings()
      .then((t) => {
        setSettings(t);
        setName(t.name);
        setCountryPack(t.country_pack);
        setBaseCurrency(t.base_currency);
        setTimeZone(t.time_zone);
        setFyMonth(String(t.fiscal_year_end_month));
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load tenant settings'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    load();
  }, [load]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    setSaved(false);
    if (!settings) return;
    const month = Number(fyMonth);
    if (!Number.isInteger(month) || month < 1 || month > 12) {
      setFormError('Fiscal year end month must be 1-12');
      return;
    }
    if (!name.trim()) {
      setFormError('Tenant name must not be empty');
      return;
    }
    setSaving(true);
    try {
      await adminApi.updateTenantSettings({
        id: settings.id,
        name: name.trim(),
        country_pack: countryPack.trim(),
        base_currency: baseCurrency.trim(),
        time_zone: timeZone.trim(),
        fiscal_year_end_month: month,
      });
      setSaved(true);
      load();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Update failed');
    } finally {
      setSaving(false);
    }
  };

  if (loading) return <div style={{ ...base, color: tokens.fgMuted }}>Loading…</div>;
  if (error) return <ErrorState message={error} onRetry={load} />;
  if (!settings) return <EmptyState message="No tenant found" />;

  return (
    <Card title="Tenant settings">
      {saved && (
        <div role="status" style={{ ...base, color: tokens.success, marginBottom: tokens.space3 }}>
          Settings saved
        </div>
      )}
      {formError && (
        <div role="alert" style={{ ...base, color: tokens.danger, marginBottom: tokens.space3 }}>
          {formError}
        </div>
      )}
      <form onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3, maxWidth: 480 }}>
        <Input label="Tenant name" value={name} onChange={(e) => setName(e.target.value)} required />
        <Input label="Country pack" value={countryPack} onChange={(e) => setCountryPack(e.target.value)} />
        <Input label="Base currency" value={baseCurrency} onChange={(e) => setBaseCurrency(e.target.value)} />
        <Input label="Time zone" value={timeZone} onChange={(e) => setTimeZone(e.target.value)} />
        <Select
          label="Fiscal year end month"
          value={fyMonth}
          onChange={(e) => setFyMonth(e.target.value)}
          options={Array.from({ length: 12 }, (_, i) => ({
            value: String(i + 1),
            label: new Date(2026, i, 1).toLocaleString(undefined, { month: 'long' }),
          }))}
        />
        <div>
          <Button type="submit" disabled={saving}>
            {saving ? 'Saving…' : 'Save settings'}
          </Button>
        </div>
      </form>
    </Card>
  );
}
