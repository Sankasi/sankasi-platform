// BL4778: Service pages — Cases (SLA timers), Knowledge articles,
// Omnichannel inbox and Field-service work orders, wired to the shipped
// /api/service/* endpoints. Flat Sankasi tokens, keyboard and screen-reader
// accessible, no gloss. Each page: list with search + paging, detail,
// create forms with validation, empty and error states.

import React from 'react';
import { tokens } from './tokens';
import { Button, Card, Input, Select } from './components';
import { api } from './api';

// ---------------------------------------------------------------------------
// Typed client for the /api/service/* endpoints
// ---------------------------------------------------------------------------

export interface ServiceCase {
  id: string;
  data: Record<string, unknown>;
  sla_minutes_remaining: number | null;
  sla_breached: boolean;
}

export interface Article {
  id: string;
  title: string;
  summary?: string | null;
  category?: string | null;
  body?: string;
  status?: string;
  is_published?: boolean;
  updated_at: string;
}

export interface InboxItem {
  id: string;
  subject: string;
  priority: string;
  status: string;
  customer_name?: string | null;
  customer_email?: string | null;
  created_at: string;
}

export interface WorkOrder {
  id: string;
  wo_number: string;
  title: string;
  status: string;
  priority: number;
  territory: string;
  assigned_technician_id?: string | null;
  customer_name?: string | null;
  customer_address?: string | null;
  estimated_minutes: number;
}

interface ListResult<T> {
  records: T[];
  total: number;
  page: number;
  page_size: number;
}

export class ServiceApi {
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

  listCases(page = 1, q = '') {
    return this.request<ListResult<ServiceCase>>(
      `/service/cases?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  getCase(id: string) {
    return this.request<ServiceCase>(`/service/cases/${id}`);
  }
  createCase(input: { subject: string; priority?: string; status?: string }) {
    return this.request<{ id: string }>('/service/cases', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  updateCase(id: string, input: { status?: string; priority?: string; subject?: string }) {
    return this.request<ServiceCase>(`/service/cases/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(input),
    });
  }
  listArticles(page = 1, q = '') {
    return this.request<ListResult<Article>>(
      `/service/knowledge?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  getArticle(id: string) {
    return this.request<Article>(`/service/knowledge/${id}`);
  }
  createArticle(input: { title: string; body: string; summary?: string; publish?: boolean }) {
    return this.request<{ id: string }>('/service/knowledge', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  listInbox(page = 1, q = '') {
    return this.request<ListResult<InboxItem>>(
      `/service/inbox?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  listWorkOrders(page = 1, q = '') {
    return this.request<ListResult<WorkOrder>>(
      `/service/work-orders?page=${page}&q=${encodeURIComponent(q)}`,
    );
  }
  createWorkOrder(input: { title: string; territory?: string; customer_name?: string; priority?: number }) {
    return this.request<WorkOrder>('/service/work-orders', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }
  updateWorkOrder(id: string, input: { status: string }) {
    return this.request<WorkOrder>(`/service/work-orders/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(input),
    });
  }
}

export const serviceApi = new ServiceApi();

// BL4778: whether an apiName is one of the fixed service pages.
export function isServicePage(apiName: string): boolean {
  return ['service-cases', 'service-knowledge', 'service-inbox', 'service-work-orders'].includes(apiName);
}

// ---------------------------------------------------------------------------
// Shared page pieces
// ---------------------------------------------------------------------------

const base: React.CSSProperties = {
  fontFamily: tokens.fontFamily,
  fontSize: tokens.fontSizeSm,
  color: tokens.fg,
};

const formRow: React.CSSProperties = { display: 'flex', flexDirection: 'column', gap: tokens.space2 };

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

function formatRemaining(minutes: number): string {
  if (minutes < 0) return `breached ${Math.abs(minutes)} min ago`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h}h ${m}m remaining` : `${m}m remaining`;
}

const thStyle: React.CSSProperties = {
  textAlign: 'left',
  padding: tokens.space2,
  borderBottom: `1px solid ${tokens.border}`,
  color: tokens.fgMuted,
  textTransform: 'uppercase',
  fontSize: tokens.fontSizeXs,
};

const rowStyle: React.CSSProperties = { borderBottom: `1px solid ${tokens.border}`, cursor: 'pointer' };

// ---------------------------------------------------------------------------
// Cases page (SLA timers)
// ---------------------------------------------------------------------------

export function CasesPage() {
  const [records, setRecords] = React.useState<ServiceCase[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [selected, setSelected] = React.useState<ServiceCase | null>(null);
  const [formOpen, setFormOpen] = React.useState(false);
  const [subject, setSubject] = React.useState('');
  const [priority, setPriority] = React.useState('Medium');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    serviceApi.listCases(p, query)
      .then((r) => {
        setRecords(r.records);
        setTotal(r.total);
      })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load cases'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);

  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps

  const openDetail = (c: ServiceCase) => {
    setSelected(c);
    serviceApi.getCase(c.id).then(setSelected).catch(() => {});
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!subject.trim()) {
      setFormError('Subject is required');
      return;
    }
    setSaving(true);
    try {
      await serviceApi.createCase({ subject: subject.trim(), priority });
      setSubject('');
      setFormOpen(false);
      load(1, q);
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  if (selected) {
    return (
      <div>
        <Button variant="ghost" onClick={() => setSelected(null)} aria-label="Back to case list">
          ← Back to cases
        </Button>
        <Card title={`Case ${selected.id.slice(0, 8)}`}>
          <dl style={{ ...base, display: 'grid', gridTemplateColumns: 'max-content 1fr', gap: tokens.space3 }}>
            <dt style={{ color: tokens.fgMuted }}>Subject</dt>
            <dd>{String(selected.data.subject ?? '')}</dd>
            <dt style={{ color: tokens.fgMuted }}>Status</dt>
            <dd>{String(selected.data.status ?? '')}</dd>
            <dt style={{ color: tokens.fgMuted }}>Priority</dt>
            <dd>{String(selected.data.priority ?? '')}</dd>
            <dt style={{ color: tokens.fgMuted }}>SLA</dt>
            <dd style={{ color: selected.sla_breached ? tokens.danger : tokens.success }} aria-live="polite">
              {selected.sla_minutes_remaining !== null && selected.sla_minutes_remaining !== undefined
                ? formatRemaining(selected.sla_minutes_remaining)
                : 'n/a'}
              {selected.sla_breached ? ' (breached)' : ''}
            </dd>
          </dl>
          <Button
            variant="secondary"
            style={{ marginTop: tokens.space4 }}
            onClick={async () => {
              const next = selected.data.status === 'Closed' ? 'Working' : 'Closed';
              try {
                const updated = await serviceApi.updateCase(selected.id, { status: next });
                setSelected(updated);
                load(page, q);
              } catch {
                // keep detail open; list refresh on next load
              }
            }}
          >
            {selected.data.status === 'Closed' ? 'Reopen case' : 'Close case'}
          </Button>
        </Card>
      </div>
    );
  }

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <SearchBox label="Search cases" value={q} onChange={setQ} />
        <Button variant="primary" onClick={() => setFormOpen(true)}>New case</Button>
      </div>
      {error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {formOpen && (
        <Card title="New case">
          <form onSubmit={submit} style={formRow} aria-label="Create case form">
            <Input label="Subject" value={subject} onChange={(e) => setSubject(e.target.value)} required aria-required="true" />
            <Select
              label="Priority"
              value={priority}
              onChange={(e) => setPriority(e.target.value)}
              options={['High', 'Medium', 'Low'].map((v) => ({ value: v, label: v }))}
            />
            {formError && <div role="alert" style={{ color: tokens.danger }}>{formError}</div>}
            <div style={{ display: 'flex', gap: tokens.space3 }}>
              <Button type="submit" variant="primary" disabled={saving}>{saving ? 'Saving…' : 'Create'}</Button>
              <Button type="button" variant="ghost" onClick={() => setFormOpen(false)}>Cancel</Button>
            </div>
          </form>
        </Card>
      )}
      {loading ? (
        <EmptyState message="Loading cases…" />
      ) : records.length === 0 ? (
        <EmptyState message="No cases found. Create the first case to get started." />
      ) : (
        <table style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              {['Subject', 'Status', 'Priority', 'SLA'].map((h) => (
                <th key={h} scope="col" style={thStyle}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((c) => (
              <tr
                key={c.id}
                tabIndex={0}
                onClick={() => openDetail(c)}
                onKeyDown={(e) => { if (e.key === 'Enter') openDetail(c); }}
                style={rowStyle}
                aria-label={`Case: ${String(c.data.subject ?? '')}`}
              >
                <td style={{ padding: tokens.space2 }}>{String(c.data.subject ?? '')}</td>
                <td style={{ padding: tokens.space2 }}>{String(c.data.status ?? '')}</td>
                <td style={{ padding: tokens.space2 }}>{String(c.data.priority ?? '')}</td>
                <td style={{ padding: tokens.space2, color: c.sla_breached ? tokens.danger : tokens.fg }}>
                  {c.sla_minutes_remaining !== null && c.sla_minutes_remaining !== undefined
                    ? formatRemaining(c.sla_minutes_remaining)
                    : ''}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <Pager page={page} totalPages={totalPages} onPageChange={setPage} />
    </div>
  );
}

// ---------------------------------------------------------------------------
// Knowledge page
// ---------------------------------------------------------------------------

export function KnowledgePage() {
  const [records, setRecords] = React.useState<Article[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [selected, setSelected] = React.useState<Article | null>(null);
  const [formOpen, setFormOpen] = React.useState(false);
  const [title, setTitle] = React.useState('');
  const [body, setBody] = React.useState('');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    serviceApi.listArticles(p, query)
      .then((r) => { setRecords(r.records); setTotal(r.total); })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load articles'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);

  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!title.trim()) { setFormError('Title is required'); return; }
    if (!body.trim()) { setFormError('Body is required'); return; }
    setSaving(true);
    try {
      await serviceApi.createArticle({ title: title.trim(), body: body.trim(), publish: true });
      setTitle(''); setBody(''); setFormOpen(false);
      load(1, q);
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  if (selected) {
    return (
      <div>
        <Button variant="ghost" onClick={() => setSelected(null)} aria-label="Back to articles">
          ← Back to articles
        </Button>
        <Card title={selected.title}>
          {selected.summary && <p style={{ ...base, color: tokens.fgMuted, marginBottom: tokens.space4 }}>{selected.summary}</p>}
          <div style={{ ...base, whiteSpace: 'pre-wrap' }}>{selected.body}</div>
          <p style={{ ...base, color: tokens.fgMuted, marginTop: tokens.space4, fontSize: tokens.fontSizeXs }}>
            {selected.status} · updated {new Date(selected.updated_at).toLocaleString()}
          </p>
        </Card>
      </div>
    );
  }

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <SearchBox label="Search articles" value={q} onChange={setQ} />
        <Button variant="primary" onClick={() => setFormOpen(true)}>New article</Button>
      </div>
      {error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {formOpen && (
        <Card title="New article">
          <form onSubmit={submit} style={formRow} aria-label="Create article form">
            <Input label="Title" value={title} onChange={(e) => setTitle(e.target.value)} required aria-required="true" />
            <label style={{ ...base, color: tokens.fgMuted, display: 'flex', flexDirection: 'column', gap: tokens.space1 }}>
              Body
              <textarea
                value={body}
                onChange={(e) => setBody(e.target.value)}
                required
                aria-required="true"
                rows={6}
                style={{
                  backgroundColor: tokens.bgRaised,
                  color: tokens.fg,
                  border: `1px solid ${tokens.border}`,
                  borderRadius: tokens.radiusMd,
                  padding: tokens.space2,
                  fontFamily: tokens.fontFamily,
                  fontSize: tokens.fontSizeSm,
                }}
              />
            </label>
            {formError && <div role="alert" style={{ color: tokens.danger }}>{formError}</div>}
            <div style={{ display: 'flex', gap: tokens.space3 }}>
              <Button type="submit" variant="primary" disabled={saving}>{saving ? 'Saving…' : 'Publish'}</Button>
              <Button type="button" variant="ghost" onClick={() => setFormOpen(false)}>Cancel</Button>
            </div>
          </form>
        </Card>
      )}
      {loading ? (
        <EmptyState message="Loading articles…" />
      ) : records.length === 0 ? (
        <EmptyState message="No articles found. Write the first knowledge article." />
      ) : (
        <ul style={{ ...base, listStyle: 'none', padding: 0, display: 'flex', flexDirection: 'column', gap: tokens.space3 }}>
          {records.map((a) => (
            <li key={a.id}>
              <Card>
                <button
                  onClick={() => serviceApi.getArticle(a.id).then(setSelected).catch(() => {})}
                  style={{ background: 'none', border: 'none', color: tokens.accent, cursor: 'pointer', padding: 0, textAlign: 'left', fontFamily: tokens.fontFamily, fontSize: tokens.fontSizeBase }}
                  aria-label={`Open article: ${a.title}`}
                >
                  {a.title}
                </button>
                {a.summary && <p style={{ ...base, color: tokens.fgMuted, marginTop: tokens.space1 }}>{a.summary}</p>}
              </Card>
            </li>
          ))}
        </ul>
      )}
      <Pager page={page} totalPages={totalPages} onPageChange={setPage} />
    </div>
  );
}

// ---------------------------------------------------------------------------
// Omnichannel inbox page
// ---------------------------------------------------------------------------

export function InboxPage() {
  const [records, setRecords] = React.useState<InboxItem[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    serviceApi.listInbox(p, query)
      .then((r) => { setRecords(r.records); setTotal(r.total); })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load inbox'))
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
      <SearchBox label="Search inbox" value={q} onChange={setQ} />
      {error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {loading ? (
        <EmptyState message="Loading inbox…" />
      ) : records.length === 0 ? (
        <EmptyState message="Inbox is empty. New omnichannel work items appear here." />
      ) : (
        <table style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              {['Subject', 'Customer', 'Priority', 'Status'].map((h) => (
                <th key={h} scope="col" style={thStyle}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((w) => (
              <tr key={String(w.id)} tabIndex={0} style={{ ...rowStyle, cursor: 'default' }}>
                <td style={{ padding: tokens.space2 }}>{w.subject}</td>
                <td style={{ padding: tokens.space2 }}>{w.customer_name || w.customer_email || '—'}</td>
                <td style={{ padding: tokens.space2 }}>{w.priority}</td>
                <td style={{ padding: tokens.space2 }}>{w.status}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <Pager page={page} totalPages={totalPages} onPageChange={setPage} />
    </div>
  );
}

// ---------------------------------------------------------------------------
// Work orders page
// ---------------------------------------------------------------------------

export function WorkOrdersPage() {
  const [records, setRecords] = React.useState<WorkOrder[]>([]);
  const [total, setTotal] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [q, setQ] = React.useState('');
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [selected, setSelected] = React.useState<WorkOrder | null>(null);
  const [formOpen, setFormOpen] = React.useState(false);
  const [title, setTitle] = React.useState('');
  const [territory, setTerritory] = React.useState('NORTH');
  const [customer, setCustomer] = React.useState('');
  const [formError, setFormError] = React.useState('');
  const [saving, setSaving] = React.useState(false);

  const load = React.useCallback((p: number, query: string) => {
    setLoading(true);
    setError('');
    serviceApi.listWorkOrders(p, query)
      .then((r) => { setRecords(r.records); setTotal(r.total); })
      .catch((e) => setError(e instanceof Error ? e.message : 'Failed to load work orders'))
      .finally(() => setLoading(false));
  }, []);

  React.useEffect(() => {
    const t = setTimeout(() => load(1, q), 250);
    return () => clearTimeout(t);
  }, [q, load]);

  React.useEffect(() => {
    if (page > 1) load(page, q);
  }, [page]); // eslint-disable-line react-hooks/exhaustive-deps

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    if (!title.trim()) { setFormError('Title is required'); return; }
    setSaving(true);
    try {
      await serviceApi.createWorkOrder({ title: title.trim(), territory, customer_name: customer.trim() || undefined });
      setTitle(''); setCustomer(''); setFormOpen(false);
      load(1, q);
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Create failed');
    } finally {
      setSaving(false);
    }
  };

  if (selected) {
    return (
      <div>
        <Button variant="ghost" onClick={() => setSelected(null)} aria-label="Back to work orders">
          ← Back to work orders
        </Button>
        <Card title={`${selected.wo_number} — ${selected.title}`}>
          <dl style={{ ...base, display: 'grid', gridTemplateColumns: 'max-content 1fr', gap: tokens.space3 }}>
            <dt style={{ color: tokens.fgMuted }}>Status</dt>
            <dd>{selected.status}</dd>
            <dt style={{ color: tokens.fgMuted }}>Priority</dt>
            <dd>{selected.priority}</dd>
            <dt style={{ color: tokens.fgMuted }}>Territory</dt>
            <dd>{selected.territory}</dd>
            <dt style={{ color: tokens.fgMuted }}>Customer</dt>
            <dd>{selected.customer_name || '—'}</dd>
            <dt style={{ color: tokens.fgMuted }}>Estimated</dt>
            <dd>{selected.estimated_minutes} min</dd>
          </dl>
          <div style={{ display: 'flex', gap: tokens.space3, marginTop: tokens.space4 }}>
            {(['scheduled', 'in_progress', 'completed'] as const).map((s) => (
              <Button
                key={s}
                variant="secondary"
                onClick={async () => {
                  try {
                    const updated = await serviceApi.updateWorkOrder(selected.id, { status: s });
                    setSelected(updated);
                    load(page, q);
                  } catch {
                    // keep detail open on invalid transition
                  }
                }}
              >
                Mark {s.replace('_', ' ')}
              </Button>
            ))}
          </div>
        </Card>
      </div>
    );
  }

  const totalPages = Math.max(1, Math.ceil(total / 25));

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <SearchBox label="Search work orders" value={q} onChange={setQ} />
        <Button variant="primary" onClick={() => setFormOpen(true)}>New work order</Button>
      </div>
      {error && <ErrorState message={error} onRetry={() => load(page, q)} />}
      {formOpen && (
        <Card title="New work order">
          <form onSubmit={submit} style={formRow} aria-label="Create work order form">
            <Input label="Title" value={title} onChange={(e) => setTitle(e.target.value)} required aria-required="true" />
            <Select
              label="Territory"
              value={territory}
              onChange={(e) => setTerritory(e.target.value)}
              options={['NORTH', 'SOUTH', 'EAST', 'WEST'].map((v) => ({ value: v, label: v }))}
            />
            <Input label="Customer (optional)" value={customer} onChange={(e) => setCustomer(e.target.value)} />
            {formError && <div role="alert" style={{ color: tokens.danger }}>{formError}</div>}
            <div style={{ display: 'flex', gap: tokens.space3 }}>
              <Button type="submit" variant="primary" disabled={saving}>{saving ? 'Saving…' : 'Create'}</Button>
              <Button type="button" variant="ghost" onClick={() => setFormOpen(false)}>Cancel</Button>
            </div>
          </form>
        </Card>
      )}
      {loading ? (
        <EmptyState message="Loading work orders…" />
      ) : records.length === 0 ? (
        <EmptyState message="No work orders yet. Create the first one." />
      ) : (
        <table style={{ ...base, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              {['Number', 'Title', 'Territory', 'Status'].map((h) => (
                <th key={h} scope="col" style={thStyle}>{h}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((w) => (
              <tr
                key={String(w.id)}
                tabIndex={0}
                onClick={() => setSelected(w)}
                onKeyDown={(e) => { if (e.key === 'Enter') setSelected(w); }}
                style={rowStyle}
                aria-label={`Work order ${w.wo_number}: ${w.title}`}
              >
                <td style={{ padding: tokens.space2 }}>{w.wo_number}</td>
                <td style={{ padding: tokens.space2 }}>{w.title}</td>
                <td style={{ padding: tokens.space2 }}>{w.territory}</td>
                <td style={{ padding: tokens.space2 }}>{w.status}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <Pager page={page} totalPages={totalPages} onPageChange={setPage} />
    </div>
  );
}
