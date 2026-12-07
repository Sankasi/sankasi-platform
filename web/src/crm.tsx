// BL4572: CRM-specific pages — Accounts, Contacts, Leads (with Convert),
// Opportunities (kanban by stage + list). Flat Sankasi tokens only.
// Record pages are driven by layouts and related lists from the object engine.

import React from 'react';
import { api, type FieldDefinition, type RecordData } from './api';
import { tokens } from './tokens';
import { Button, Card, Input } from './components';

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

const baseStyle: React.CSSProperties = {
  fontFamily: tokens.fontFamily,
  fontSize: tokens.fontSizeSm,
  color: tokens.fg,
};

function formatValue(value: unknown, fieldType: string): string {
  if (value === null || value === undefined) return '';
  if (fieldType === 'checkbox') return value ? '✓' : '';
  if (fieldType === 'datetime' || fieldType === 'date') {
    try { return new Date(String(value)).toLocaleDateString(); } catch { return String(value); }
  }
  if (typeof value === 'object') return JSON.stringify(value);
  return String(value);
}

// ---------------------------------------------------------------------------
// Related List component
// ---------------------------------------------------------------------------

interface RelatedListProps {
  parentObject: string;
  parentId: string;
  childObject: string;
  childLabel: string;
  foreignKeyField: string;
  columns: { apiName: string; label: string; fieldType: string }[];
}

export function RelatedList({ parentId, childObject, childLabel, foreignKeyField, columns }: RelatedListProps) {
  const [records, setRecords] = React.useState<RecordData[]>([]);
  const [loading, setLoading] = React.useState(true);

  React.useEffect(() => {
    setLoading(true);
    // Fetch all records of child object and filter client-side by FK
    // (the platform API doesn't yet support server-side filtering on related objects)
    api.listRecords(childObject, 1, 200)
      .then((result) => {
        const filtered = result.records.filter((r) => String(r[foreignKeyField]) === parentId);
        setRecords(filtered);
      })
      .catch(() => setRecords([]))
      .finally(() => setLoading(false));
  }, [childObject, foreignKeyField, parentId]);

  if (loading) return <div style={{ ...baseStyle, color: tokens.fgMuted, padding: tokens.space3 }}>Loading {childLabel}…</div>;

  return (
    <Card title={`${childLabel} (${records.length})`} style={{ marginTop: tokens.space4 }}>
      {records.length === 0 ? (
        <div style={{ ...baseStyle, color: tokens.fgMuted }}>No {childLabel.toLowerCase()} yet.</div>
      ) : (
        <table style={{ ...baseStyle, width: '100%', borderCollapse: 'collapse' }}>
          <thead>
            <tr>
              {columns.map((col) => (
                <th key={col.apiName} style={{
                  padding: `${tokens.space2} ${tokens.space3}`, textAlign: 'left',
                  borderBottom: `1px solid ${tokens.border}`, color: tokens.fgMuted,
                  fontSize: tokens.fontSizeXs, textTransform: 'uppercase',
                }}>{col.label}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {records.map((r) => (
              <tr key={String(r.id)} style={{ borderBottom: `1px solid ${tokens.border}` }}>
                {columns.map((col) => (
                  <td key={col.apiName} style={{ padding: `${tokens.space2} ${tokens.space3}` }}>
                    {formatValue(r[col.apiName], col.fieldType)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Lead Convert dialog
// ---------------------------------------------------------------------------

interface LeadConvertProps {
  lead: RecordData;
  fields: FieldDefinition[];
  onConverted: () => void;
  onCancel: () => void;
}

export function LeadConvertDialog({ lead, onConverted, onCancel }: LeadConvertProps) {
  const [converting, setConverting] = React.useState(false);
  const [error, setError] = React.useState('');

  // Extract lead fields for pre-population
  const companyName = String(lead.company || lead.name || '');
  const contactName = `${lead.first_name || ''} ${lead.last_name || ''}`.trim();
  const email = String(lead.email || '');

  const handleConvert = async () => {
    setConverting(true);
    setError('');
    try {
      // Create Account from lead company
      const accountResp = await api.createRecord('account', {
        name: companyName || 'Converted Account',
        industry: lead.industry,
        website: lead.website,
        phone: lead.phone,
        billing_city: lead.city,
        billing_state: lead.state,
        billing_country: lead.country,
      });

      // Create Contact linked to account
      await api.createRecord('contact', {
        first_name: lead.first_name,
        last_name: lead.last_name,
        email: email,
        phone: lead.phone,
        title: lead.title,
        account_id: accountResp.id,
      });

      // Mark lead as converted
      await api.updateRecord('lead', String(lead.id), { status: 'converted', converted_at: new Date().toISOString() });

      onConverted();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Conversion failed');
    } finally {
      setConverting(false);
    }
  };

  return (
    <div style={{
      position: 'fixed', inset: 0, backgroundColor: 'rgba(0,0,0,0.6)',
      display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1000,
    }}>
      <Card title="Convert Lead" style={{ width: '100%', maxWidth: '480px' }}>
        <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3 }}>
          <div style={{ ...baseStyle, color: tokens.fgMuted }}>
            This will create an Account and Contact from this lead, then mark the lead as converted.
          </div>
          <div style={{ ...baseStyle }}>
            <strong>Account:</strong> {companyName || '(new)'}<br />
            <strong>Contact:</strong> {contactName || '(new)'}<br />
            <strong>Email:</strong> {email || '—'}
          </div>
          {error && <div style={{ color: tokens.danger, ...baseStyle }}>{error}</div>}
          <div style={{ display: 'flex', gap: tokens.space3, justifyContent: 'flex-end', marginTop: tokens.space4 }}>
            <Button variant="secondary" onClick={onCancel} disabled={converting}>Cancel</Button>
            <Button variant="primary" onClick={handleConvert} disabled={converting}>
              {converting ? 'Converting…' : 'Convert Lead'}
            </Button>
          </div>
        </div>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Opportunity Kanban Board
// ---------------------------------------------------------------------------

const OPPORTUNITY_STAGES = ['prospecting', 'qualification', 'needs_analysis', 'proposal', 'negotiation', 'closed_won', 'closed_lost'];

interface KanbanCardProps {
  record: RecordData;
  fields: FieldDefinition[];
  onSelect: (id: string) => void;
}

function KanbanCard({ record, fields, onSelect }: KanbanCardProps) {
  const nameField = fields.find((f) => f.api_name === 'name');
  const amountField = fields.find((f) => f.api_name === 'amount');
  const closeDateField = fields.find((f) => f.api_name === 'close_date');
  const ownerField = fields.find((f) => f.api_name === 'owner_name');

  const name = nameField ? formatValue(record[nameField.api_name], nameField.field_type) : String(record.id);
  const amount = amountField ? formatValue(record[amountField.api_name], amountField.field_type) : '';
  const closeDate = closeDateField ? formatValue(record[closeDateField.api_name], closeDateField.field_type) : '';
  const owner = ownerField ? formatValue(record[ownerField.api_name], ownerField.field_type) : '';

  return (
    <div
      onClick={() => onSelect(String(record.id))}
      draggable
      onDragStart={(e) => {
        e.dataTransfer.setData('text/plain', String(record.id));
        e.dataTransfer.effectAllowed = 'move';
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') onSelect(String(record.id));
      }}
      tabIndex={0}
      role="button"
      aria-label={String(name)}
      style={{
        backgroundColor: tokens.bgPanel,
        border: `1px solid ${tokens.border}`,
        borderRadius: tokens.radiusMd,
        padding: tokens.space3,
        cursor: 'pointer',
        transition: 'box-shadow 0.15s ease',
        boxShadow: tokens.shadowSm,
      }}
      onMouseEnter={(e) => { e.currentTarget.style.boxShadow = tokens.shadowMd; }}
      onMouseLeave={(e) => { e.currentTarget.style.boxShadow = tokens.shadowSm; }}
    >
      <div style={{ ...baseStyle, fontWeight: 600, marginBottom: tokens.space1 }}>{name}</div>
      {amount && <div style={{ ...baseStyle, color: tokens.success, fontSize: tokens.fontSizeSm }}>{amount}</div>}
      <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: tokens.space2 }}>
        {closeDate && <span style={{ ...baseStyle, color: tokens.fgMuted, fontSize: tokens.fontSizeXs }}>{closeDate}</span>}
        {owner && <span style={{ ...baseStyle, color: tokens.fgMuted, fontSize: tokens.fontSizeXs }}>{owner}</span>}
      </div>
    </div>
  );
}

interface OpportunityKanbanProps {
  records: RecordData[];
  fields: FieldDefinition[];
  onSelectRecord: (id: string) => void;
  onMoveStage?: (id: string, stage: string) => void;
}

export function OpportunityKanban({ records, fields, onSelectRecord, onMoveStage }: OpportunityKanbanProps) {
  const stageField = fields.find((f) => f.api_name === 'stage');
  const stageFieldName = stageField?.api_name || 'stage';

  const columns = OPPORTUNITY_STAGES.map((stage) => ({
    stage,
    label: stage.replace(/_/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase()),
    records: records.filter((r) => String(r[stageFieldName]).toLowerCase() === stage),
  }));

  return (
    <div style={{
      display: 'flex', gap: tokens.space3, overflowX: 'auto',
      paddingBottom: tokens.space4, minHeight: '400px',
    }}>
      {columns.map((col) => (
        <div
          key={col.stage}
          data-stage={col.stage}
          onDragOver={(e) => { e.preventDefault(); e.dataTransfer.dropEffect = 'move'; }}
          onDrop={(e) => {
            e.preventDefault();
            const id = e.dataTransfer.getData('text/plain');
            if (id && onMoveStage) onMoveStage(id, col.stage);
          }}
          style={{
          minWidth: '220px', maxWidth: '260px', flex: '0 0 auto',
          backgroundColor: tokens.bg, borderRadius: tokens.radiusLg,
          border: `1px solid ${tokens.border}`, padding: tokens.space3,
          display: 'flex', flexDirection: 'column',
        }}>
          <div style={{
            ...baseStyle, fontWeight: 600, fontSize: tokens.fontSizeXs,
            textTransform: 'uppercase', letterSpacing: '0.05em',
            color: tokens.fgMuted, marginBottom: tokens.space3,
            display: 'flex', justifyContent: 'space-between', alignItems: 'center',
          }}>
            <span>{col.label}</span>
            <span style={{
              backgroundColor: tokens.bgRaised, borderRadius: '10px',
              padding: `0 ${tokens.space2}`, fontSize: tokens.fontSizeXs,
            }}>{col.records.length}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space2, flex: 1 }}>
            {col.records.map((r) => (
              <KanbanCard key={String(r.id)} record={r} fields={fields} onSelect={onSelectRecord} />
            ))}
            {col.records.length === 0 && (
              <div style={{ ...baseStyle, color: tokens.fgMuted, fontSize: tokens.fontSizeXs, textAlign: 'center', padding: tokens.space4 }}>
                No opportunities
              </div>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}

// ---------------------------------------------------------------------------
// CRM Record Detail with related lists
// ---------------------------------------------------------------------------

interface CrmRecordDetailProps {
  objectApiName: string;
  record: RecordData;
  fields: FieldDefinition[];
  onBack: () => void;
}

export function CrmRecordDetail({ objectApiName, record, fields, onBack }: CrmRecordDetailProps) {
  const [showConvert, setShowConvert] = React.useState(false);
  const [showEdit, setShowEdit] = React.useState(false);
  const [reloadKey, setReloadKey] = React.useState(0);

  // Determine which related lists to show based on object type
  const relatedLists: React.ReactNode[] = [];

  if (objectApiName === 'account') {
    relatedLists.push(
      <RelatedList
        key="contacts"
        parentObject="account"
        parentId={String(record.id)}
        childObject="contact"
        childLabel="Contacts"
        foreignKeyField="account_id"
        columns={[
          { apiName: 'first_name', label: 'First Name', fieldType: 'text' },
          { apiName: 'last_name', label: 'Last Name', fieldType: 'text' },
          { apiName: 'email', label: 'Email', fieldType: 'email' },
          { apiName: 'title', label: 'Title', fieldType: 'text' },
        ]}
      />,
      <RelatedList
        key="opportunities"
        parentObject="account"
        parentId={String(record.id)}
        childObject="opportunity"
        childLabel="Opportunities"
        foreignKeyField="account_id"
        columns={[
          { apiName: 'name', label: 'Name', fieldType: 'text' },
          { apiName: 'amount', label: 'Amount', fieldType: 'currency' },
          { apiName: 'stage', label: 'Stage', fieldType: 'picklist' },
          { apiName: 'close_date', label: 'Close Date', fieldType: 'date' },
        ]}
      />
    );
  }

  if (objectApiName === 'contact') {
    relatedLists.push(
      <RelatedList
        key="opportunities"
        parentObject="contact"
        parentId={String(record.id)}
        childObject="opportunity"
        childLabel="Opportunities"
        foreignKeyField="contact_id"
        columns={[
          { apiName: 'name', label: 'Name', fieldType: 'text' },
          { apiName: 'amount', label: 'Amount', fieldType: 'currency' },
          { apiName: 'stage', label: 'Stage', fieldType: 'picklist' },
        ]}
      />
    );
  }

  const isLead = objectApiName === 'lead';
  const isConverted = String(record.status).toLowerCase() === 'converted';

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', gap: tokens.space3, marginBottom: tokens.space4 }}>
        <Button variant="ghost" onClick={onBack} style={{ fontSize: tokens.fontSizeXs }}>← Back</Button>
        <Button variant="secondary" onClick={() => setShowEdit(true)} style={{ fontSize: tokens.fontSizeXs }}>
          Edit
        </Button>
        {isLead && !isConverted && (
          <Button variant="primary" onClick={() => setShowConvert(true)} style={{ fontSize: tokens.fontSizeXs }}>
            Convert Lead
          </Button>
        )}
        {isLead && isConverted && (
          <span style={{ ...baseStyle, color: tokens.success, fontSize: tokens.fontSizeSm }}>✓ Converted</span>
        )}
      </div>

      <Card>
        <div style={{
          display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))',
          gap: tokens.space6,
        }}>
          {fields.map((field) => (
            <div key={field.api_name} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space1 }}>
              <span style={{
                ...baseStyle, fontSize: tokens.fontSizeXs, color: tokens.fgMuted,
                textTransform: 'uppercase', letterSpacing: '0.03em',
              }}>
                {field.label}{field.required && <span style={{ color: tokens.danger }}> *</span>}
              </span>
              <span style={{ ...baseStyle, fontSize: tokens.fontSizeBase, wordBreak: 'break-word' }}>
                {formatValue(record[field.api_name], field.field_type) || (
                  <span style={{ color: tokens.fgMuted, fontStyle: 'italic' }}>—</span>
                )}
              </span>
            </div>
          ))}
        </div>
      </Card>

      {relatedLists}

      <ActivitiesTimeline key={reloadKey} recordId={String(record.id)} />

      {showEdit && (
        <RecordFormDialog
          objectApiName={objectApiName}
          objectLabel={objectApiName}
          fields={fields}
          record={record}
          onSaved={() => { setShowEdit(false); setReloadKey((k) => k + 1); onBack(); }}
          onCancel={() => setShowEdit(false)}
        />
      )}

      {showConvert && (
        <LeadConvertDialog
          lead={record}
          fields={fields}
          onConverted={() => { setShowConvert(false); onBack(); }}
          onCancel={() => setShowConvert(false)}
        />
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// BL4777: Activities timeline — tasks and events related to a record,
// rendered chronologically (most recent first).
// ---------------------------------------------------------------------------

interface TimelineEntry {
  id: string;
  kind: 'task' | 'event';
  subject: string;
  status?: string;
  when: string;
  detail?: string;
}

export function ActivitiesTimeline({ recordId }: { recordId: string }) {
  const [entries, setEntries] = React.useState<TimelineEntry[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');

  React.useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError('');
    const load = async (obj: 'task' | 'event') => {
      const result = await api.listRecords(obj, 1, 200);
      return result.records
        .filter((r) => String(r.related_to_id) === recordId)
        .map((r) => ({
          id: `${obj}-${r.id}`,
          kind: obj,
          subject: String(r.subject || '(no subject)'),
          status: r.status ? String(r.status) : undefined,
          when: obj === 'task' ? String(r.due_date || '') : String(r.start_datetime || ''),
          detail: r.description ? String(r.description) : undefined,
        }));
    };
    Promise.all([load('task').catch(() => []), load('event').catch(() => [])])
      .then(([tasks, events]) => {
        if (cancelled) return;
        const all = [...tasks, ...events].sort((a, b) => b.when.localeCompare(a.when));
        setEntries(all);
      })
      .catch(() => { if (!cancelled) setError('Failed to load activities'); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
  }, [recordId]);

  if (loading) return <div style={{ ...baseStyle, color: tokens.fgMuted, padding: tokens.space3 }}>Loading activities…</div>;
  if (error) return <div role="alert" style={{ ...baseStyle, color: tokens.danger, padding: tokens.space3 }}>{error}</div>;

  return (
    <Card title={`Activities (${entries.length})`} style={{ marginTop: tokens.space4 }}>
      {entries.length === 0 ? (
        <div style={{ ...baseStyle, color: tokens.fgMuted }}>No activities yet.</div>
      ) : (
        <ol style={{ listStyle: 'none', margin: 0, padding: 0 }} aria-label="Activities timeline">
          {entries.map((e) => (
            <li key={e.id} style={{
              borderBottom: `1px solid ${tokens.border}`,
              padding: `${tokens.space2} 0`,
              display: 'flex', flexDirection: 'column', gap: tokens.space1,
            }}>
              <div style={{ ...baseStyle, fontWeight: 600 }}>
                {e.kind === 'task' ? 'Task' : 'Event'}: {e.subject}
                {e.status && (
                  <span style={{ color: tokens.fgMuted, fontWeight: 400 }}> — {e.status}</span>
                )}
              </div>
              {e.when && <div style={{ ...baseStyle, color: tokens.fgMuted, fontSize: tokens.fontSizeXs }}>{formatValue(e.when, e.kind === 'task' ? 'date' : 'datetime')}</div>}
              {e.detail && <div style={{ ...baseStyle, color: tokens.fgMuted, fontSize: tokens.fontSizeSm }}>{e.detail}</div>}
            </li>
          ))}
        </ol>
      )}
    </Card>
  );
}

// ---------------------------------------------------------------------------
// BL4777: Create/edit form dialog with required-field validation.
// ---------------------------------------------------------------------------

interface RecordFormDialogProps {
  objectApiName: string;
  objectLabel: string;
  fields: FieldDefinition[];
  record?: RecordData | null;
  onSaved: () => void;
  onCancel: () => void;
}

export function RecordFormDialog({ objectApiName, objectLabel, fields, record, onSaved, onCancel }: RecordFormDialogProps) {
  const [values, setValues] = React.useState<Record<string, string>>(() => {
    const init: Record<string, string> = {};
    for (const f of fields) {
      if (['formula', 'rollup_summary', 'auto_number'].includes(f.field_type)) continue;
      const existing = record ? record[f.api_name] : undefined;
      init[f.api_name] = existing === null || existing === undefined ? '' : String(existing);
    }
    return init;
  });
  const [errors, setErrors] = React.useState<Record<string, string>>({});
  const [saving, setSaving] = React.useState(false);
  const [saveError, setSaveError] = React.useState('');

  const editable = fields.filter((f) => !['formula', 'rollup_summary', 'auto_number'].includes(f.field_type));

  const validate = (): boolean => {
    const errs: Record<string, string> = {};
    for (const f of editable) {
      if (f.required && !values[f.api_name]?.trim()) errs[f.api_name] = `${f.label} is required`;
      if (f.field_type === 'email' && values[f.api_name]?.trim() && !values[f.api_name].includes('@')) {
        errs[f.api_name] = `${f.label} must be a valid email`;
      }
    }
    setErrors(errs);
    return Object.keys(errs).length === 0;
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaveError('');
    if (!validate()) return;
    setSaving(true);
    try {
      const payload: Record<string, unknown> = {};
      for (const f of editable) {
        const raw = values[f.api_name];
        if (raw === '') continue;
        if (f.field_type === 'number' || f.field_type === 'currency' || f.field_type === 'percent') {
          payload[f.api_name] = Number(raw);
        } else if (f.field_type === 'checkbox') {
          payload[f.api_name] = raw === 'true' || raw === 'on';
        } else {
          payload[f.api_name] = raw;
        }
      }
      if (record) {
        await api.updateRecord(objectApiName, String(record.id), payload);
      } else {
        await api.createRecord(objectApiName, payload);
      }
      onSaved();
    } catch (err) {
      setSaveError(err instanceof Error ? err.message : 'Save failed');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div style={{
      position: 'fixed', inset: 0, backgroundColor: 'rgba(0,0,0,0.6)',
      display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 1000,
    }} role="dialog" aria-label={`${record ? 'Edit' : 'New'} ${objectLabel}`}>
      <Card title={`${record ? 'Edit' : 'New'} ${objectLabel}`} style={{ width: '100%', maxWidth: '520px' }}>
        <form onSubmit={handleSubmit} aria-label={`${objectLabel} form`} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3 }}>
          {editable.map((f) => (
            <div key={f.api_name}>
              {f.field_type === 'textarea' || f.field_type === 'long_text' ? (
                <label htmlFor={`fld-${f.api_name}`} style={{ ...baseStyle, fontSize: tokens.fontSizeXs, color: tokens.fgMuted }}>
                  {f.label}{f.required ? ' *' : ''}
                </label>
              ) : null}
              {f.field_type === 'textarea' || f.field_type === 'long_text' ? (
                <textarea
                  id={`fld-${f.api_name}`}
                  aria-label={f.label}
                  value={values[f.api_name] || ''}
                  onChange={(e) => setValues({ ...values, [f.api_name]: e.target.value })}
                  rows={3}
                  style={{ width: '100%', border: `1px solid ${tokens.border}`, borderRadius: tokens.radiusMd, padding: tokens.space2, fontFamily: tokens.fontFamily, background: tokens.bgPanel, color: tokens.fg }}
                />
              ) : (
                <Input
                  id={`fld-${f.api_name}`}
                  label={f.label + (f.required ? ' *' : '')}
                  type={f.field_type === 'email' ? 'email' : f.field_type === 'number' || f.field_type === 'currency' || f.field_type === 'percent' ? 'number' : 'text'}
                  value={values[f.api_name] || ''}
                  onChange={(e) => setValues({ ...values, [f.api_name]: e.target.value })}
                />
              )}
              {errors[f.api_name] && <div role="alert" style={{ color: tokens.danger, fontSize: tokens.fontSizeSm }}>{errors[f.api_name]}</div>}
            </div>
          ))}
          {saveError && <div role="alert" style={{ color: tokens.danger, fontSize: tokens.fontSizeSm }}>{saveError}</div>}
          <div style={{ display: 'flex', gap: tokens.space3, justifyContent: 'flex-end', marginTop: tokens.space4 }}>
            <Button variant="secondary" onClick={onCancel} disabled={saving}>Cancel</Button>
            <Button type="submit" variant="primary" disabled={saving}>{saving ? 'Saving…' : 'Save'}</Button>
          </div>
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// CRM View Router — returns CRM-specific view or null for generic objects
// ---------------------------------------------------------------------------

interface CrmViewProps {
  objectApiName: string;
  records: RecordData[];
  fields: FieldDefinition[];
  selectedRecordId: string | null;
  selectedRecord: RecordData | null;
  onSelectRecord: (id: string) => void;
  onBack: () => void;
  page: number;
  totalPages: number;
  onPageChange: (page: number) => void;
}

const CRM_OBJECTS = new Set(['account', 'contact', 'lead', 'opportunity']);

export function isCrmObject(apiName: string): boolean {
  return CRM_OBJECTS.has(apiName.toLowerCase());
}

export function CrmView({
  objectApiName, records, fields, selectedRecordId, selectedRecord,
  onSelectRecord, onBack, page, totalPages, onPageChange,
}: CrmViewProps) {
  const objLower = objectApiName.toLowerCase();

  // Detail view for any CRM object uses the CRM detail with related lists
  if (selectedRecordId && selectedRecord) {
    return (
      <CrmRecordDetail
        objectApiName={objLower}
        record={selectedRecord}
        fields={fields}
        onBack={onBack}
      />
    );
  }

  // Opportunities get kanban + list toggle
  if (objLower === 'opportunity') {
    return <OpportunityListView
      objectApiName={objLower}
      records={records}
      fields={fields}
      onSelectRecord={onSelectRecord}
      page={page}
      totalPages={totalPages}
      onPageChange={onPageChange}
    />;
  }

  // Other CRM objects use the standard list but we return null to let the
  // generic RecordTable handle it (CRM-specific behaviour is in the detail view)
  return null;
}

// ---------------------------------------------------------------------------
// Opportunity List with Kanban/List toggle
// ---------------------------------------------------------------------------

export function OpportunityListView({
  records: recordsProp, fields, onSelectRecord, page, totalPages, onPageChange, objectApiName,
}: {
  records: RecordData[];
  fields: FieldDefinition[];
  onSelectRecord: (id: string) => void;
  page: number;
  totalPages: number;
  onPageChange: (page: number) => void;
  objectApiName?: string;
}) {
  const [viewMode, setViewMode] = React.useState<'kanban' | 'list'>('kanban');
  const [records, setRecords] = React.useState<RecordData[]>(recordsProp);
  const [search, setSearch] = React.useState('');
  const [showNew, setShowNew] = React.useState(false);
  const [error, setError] = React.useState('');

  React.useEffect(() => setRecords(recordsProp), [recordsProp]);

  const moveStage = async (id: string, stage: string) => {
    const prev = records;
    setRecords(records.map((r) => (String(r.id) === id ? { ...r, stage } : r)));
    try {
      await api.updateRecord('opportunity', id, { stage });
    } catch (err) {
      setRecords(prev);
      setError(err instanceof Error ? err.message : 'Stage update failed');
    }
  };

  const filtered = search
    ? records.filter((r) =>
        Object.values(r).some((v) => typeof v === 'string' && v.toLowerCase().includes(search.toLowerCase())))
    : records;

  return (
    <div>
      {error && <div role="alert" style={{ color: tokens.danger, marginBottom: tokens.space3 }}>{error}</div>}
      <div style={{ display: 'flex', gap: tokens.space2, marginBottom: tokens.space4, alignItems: 'center' }}>
        <Input
          label="Search opportunities"
          aria-label="Search opportunities"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          style={{ maxWidth: '260px' }}
        />
        {objectApiName && (
          <Button variant="primary" onClick={() => setShowNew(true)} style={{ fontSize: tokens.fontSizeXs }}>
            New opportunity
          </Button>
        )}
        <Button
          variant={viewMode === 'kanban' ? 'primary' : 'secondary'}
          onClick={() => setViewMode('kanban')}
          style={{ fontSize: tokens.fontSizeXs }}
        >
          Kanban
        </Button>
        <Button
          variant={viewMode === 'list' ? 'primary' : 'secondary'}
          onClick={() => setViewMode('list')}
          style={{ fontSize: tokens.fontSizeXs }}
        >
          List
        </Button>
      </div>

      {viewMode === 'kanban' ? (
        <OpportunityKanban records={filtered} fields={fields} onSelectRecord={onSelectRecord} onMoveStage={moveStage} />
      ) : (
        <div>
          {/* Simple list fallback using the same table pattern as RecordTable */}
          <table style={{ ...baseStyle, width: '100%', borderCollapse: 'collapse' }}>
            <thead>
              <tr>
                {fields.slice(0, 6).map((f) => (
                  <th key={f.api_name} style={{
                    padding: `${tokens.space3} ${tokens.space4}`, textAlign: 'left',
                    borderBottom: `2px solid ${tokens.border}`, color: tokens.fgMuted,
                    fontWeight: 600, fontSize: tokens.fontSizeXs, textTransform: 'uppercase',
                  }}>{f.label}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {records.map((r) => (
                <tr
                  key={String(r.id)}
                  onClick={() => onSelectRecord(String(r.id))}
                  style={{ cursor: 'pointer', borderBottom: `1px solid ${tokens.border}` }}
                  onMouseEnter={(e) => { e.currentTarget.style.backgroundColor = tokens.bgRaised; }}
                  onMouseLeave={(e) => { e.currentTarget.style.backgroundColor = 'transparent'; }}
                >
                  {fields.slice(0, 6).map((f) => (
                    <td key={f.api_name} style={{
                      padding: `${tokens.space3} ${tokens.space4}`,
                      maxWidth: '300px', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap',
                    }}>
                      {formatValue(r[f.api_name], f.field_type)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          {totalPages > 1 && (
            <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', gap: tokens.space3, padding: tokens.space4 }}>
              <Button variant="secondary" disabled={page <= 1} onClick={() => onPageChange(page - 1)} style={{ fontSize: tokens.fontSizeXs }}>← Prev</Button>
              <span style={{ ...baseStyle, color: tokens.fgMuted }}>Page {page} of {totalPages}</span>
              <Button variant="secondary" disabled={page >= totalPages} onClick={() => onPageChange(page + 1)} style={{ fontSize: tokens.fontSizeXs }}>Next →</Button>
            </div>
          )}
        </div>
      )}

      {showNew && (
        <RecordFormDialog
          objectApiName="opportunity"
          objectLabel="Opportunity"
          fields={fields}
          onSaved={() => { setShowNew(false); }}
          onCancel={() => setShowNew(false)}
        />
      )}
    </div>
  );
}
