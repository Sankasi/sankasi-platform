// BL4785: Report builder pages — pick fields, filters and grouping, run
// tabular/summary/matrix reports, view results as a table or simple bar
// chart, schedule delivery and export CSV, wired to the real axum
// endpoints over the sankasi-reports crate. Flat Sankasi design.

import React from 'react';
import { api, type ReportResult } from './api';
import { tokens } from './tokens';
import { Button, Card, Input, Select } from './components';

const OPERATORS = [
  { value: 'eq', label: 'equals' },
  { value: 'ne', label: 'not equals' },
  { value: 'gt', label: 'greater than' },
  { value: 'gte', label: 'at least' },
  { value: 'lt', label: 'less than' },
  { value: 'lte', label: 'at most' },
  { value: 'like', label: 'contains (LIKE)' },
  { value: 'is_null', label: 'is empty' },
  { value: 'is_not_null', label: 'is not empty' },
];

const AGGREGATES = [
  { value: 'COUNT', label: 'count' },
  { value: 'SUM', label: 'sum' },
  { value: 'AVG', label: 'average' },
  { value: 'MIN', label: 'min' },
  { value: 'MAX', label: 'max' },
];

export function ReportChart({ result }: { result: ReportResult }) {
  // Simple accessible bar chart for summary results: one bar per row keyed
  // by the first non-id column, height by the first numeric value.
  const numericCol = result.columns.find((c) =>
    result.rows.some((r) => typeof r[c] === 'number' || (typeof r[c] === 'string' && r[c] !== '' && !isNaN(Number(r[c])))),
  );
  const labelCol = result.columns.find((c) => c !== numericCol && c !== 'id');
  if (!numericCol || !labelCol || result.rows.length === 0) return null;
  const values = result.rows.map((r) => Number(r[numericCol]) || 0);
  const max = Math.max(...values, 1);
  return (
    <div role="img" aria-label={`Bar chart of ${numericCol} by ${labelCol}`} style={{ display: 'flex', alignItems: 'flex-end', gap: tokens.space2, height: 120, padding: tokens.space3 }}>
      {result.rows.slice(0, 12).map((r, i) => (
        <div key={i} style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', flex: 1 }}>
          <div
            style={{
              width: '80%',
              height: `${Math.max(4, (values[i] / max) * 100)}%`,
              backgroundColor: tokens.accent,
              borderRadius: tokens.radiusSm,
            }}
            title={`${String(r[labelCol])}: ${values[i]}`}
          />
          <span style={{ fontSize: tokens.fontSizeXs, color: tokens.fgMuted, marginTop: tokens.space1 }}>
            {String(r[labelCol]).slice(0, 10)}
          </span>
        </div>
      ))}
    </div>
  );
}

export function ReportsView({ tenantId }: { tenantId: string }) {
  const [error, setError] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [objectApi, setObjectApi] = React.useState('case');
  const [columns, setColumns] = React.useState('subject, status');
  const [filterField, setFilterField] = React.useState('');
  const [filterOp, setFilterOp] = React.useState('eq');
  const [filterValue, setFilterValue] = React.useState('');
  const [groupBy, setGroupBy] = React.useState('');
  const [aggFn, setAggFn] = React.useState('COUNT');
  const [aggField, setAggField] = React.useState('id');
  const [result, setResult] = React.useState<ReportResult | null>(null);
  const [csv, setCsv] = React.useState('');
  const [cron, setCron] = React.useState('0 8 * * *');
  const [recipient, setRecipient] = React.useState('');
  const [scheduleMsg, setScheduleMsg] = React.useState('');
  const [joinedMsg, setJoinedMsg] = React.useState('');

  const buildDefinition = () => ({
    report_type: groupBy.trim() ? 'summary' : 'tabular',
    object_api: objectApi.trim(),
    columns: columns.split(',').map((c) => c.trim()).filter(Boolean),
    filters:
      filterField.trim() && filterOp !== 'is_null' && filterOp !== 'is_not_null'
        ? [{ field: filterField.trim(), operator: filterOp, value: filterValue }]
        : filterField.trim()
          ? [{ field: filterField.trim(), operator: filterOp, value: null }]
          : [],
    group_by: groupBy.split(',').map((g) => g.trim()).filter(Boolean),
    aggregates: [{ function: aggFn, field: aggField.trim() || 'id', alias: null }],
    sort: [],
    limit: 100,
    offset: 0,
    matrix_column_field: null,
  });

  const handleRun = async () => {
    setError('');
    setCsv('');
    setBusy(true);
    try {
      const r = await api.executeReport(buildDefinition());
      setResult(r);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to run report');
    } finally {
      setBusy(false);
    }
  };

  const handleExport = async () => {
    if (!result) return;
    setError('');
    setBusy(true);
    try {
      const { csv } = await api.exportReportCsv(result);
      setCsv(csv);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to export CSV');
    } finally {
      setBusy(false);
    }
  };

  const handleSchedule = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setScheduleMsg('');
    setBusy(true);
    try {
      await api.createReportSchedule({
        id: crypto.randomUUID?.() || `${Date.now()}`,
        tenant_id: tenantId,
        report_definition_id: crypto.randomUUID?.() || `${Date.now()}-def`,
        schedule_cron: cron,
        delivery_channel: 'Email',
        recipients: recipient ? recipient.split(',').map((r) => r.trim()) : [],
        is_active: true,
        created_at: new Date().toISOString(),
      });
      setScheduleMsg(`Delivery scheduled (${cron}).`);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to schedule delivery');
    } finally {
      setBusy(false);
    }
  };

  const handleValidateJoined = async () => {
    setError('');
    setJoinedMsg('');
    setBusy(true);
    try {
      const { valid } = await api.validateJoinedReport({
        label: 'Joined report',
        blocks: [
          { label: 'Main', object_api: objectApi.trim(), columns: columns.split(',').map((c) => c.trim()).filter(Boolean), filters: [], sort: [] },
        ],
      });
      setJoinedMsg(valid ? 'Joined report definition is valid.' : 'Joined report definition is NOT valid.');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to validate joined report');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="Report builder">
        <form
          onSubmit={(e) => { e.preventDefault(); handleRun(); }}
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: tokens.space3 }}
        >
          <Input label="Object API name" value={objectApi} onChange={(e) => setObjectApi(e.target.value)} required aria-required="true" />
          <Input label="Columns (comma separated)" value={columns} onChange={(e) => setColumns(e.target.value)} />
          <Input label="Filter field" value={filterField} onChange={(e) => setFilterField(e.target.value)} />
          <Select label="Filter operator" value={filterOp} onChange={(e) => setFilterOp(e.target.value)} options={OPERATORS} />
          <Input label="Filter value" value={filterValue} onChange={(e) => setFilterValue(e.target.value)} />
          <Input label="Group by (comma separated)" value={groupBy} onChange={(e) => setGroupBy(e.target.value)} />
          <Select label="Aggregate function" value={aggFn} onChange={(e) => setAggFn(e.target.value)} options={AGGREGATES} />
          <Input label="Aggregate field" value={aggField} onChange={(e) => setAggField(e.target.value)} />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? 'Running…' : 'Run report'}
            </Button>
          </div>
        </form>
      </Card>

      {result && (
        <Card title={`Results (${result.total_count})`}>
          {result.rows.length === 0 ? (
            <div style={{ color: tokens.fgMuted, padding: tokens.space3 }}>
              No rows matched this report.
            </div>
          ) : (
            <>
              <div style={{ overflowX: 'auto' }}>
                <table style={{ width: '100%', borderCollapse: 'collapse' }} aria-label="Report results">
                  <thead>
                    <tr>
                      {result.columns.map((c) => (
                        <th key={c} scope="col" style={{ textAlign: 'left', padding: tokens.space2, borderBottom: `1px solid ${tokens.border}`, color: tokens.fgMuted, fontSize: tokens.fontSizeSm }}>
                          {c}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {result.rows.slice(0, 25).map((r, i) => (
                      <tr key={i}>
                        {result.columns.map((c) => (
                          <td key={c} style={{ padding: tokens.space2, borderBottom: `1px solid ${tokens.border}` }}>
                            {r[c] === null || r[c] === undefined ? '' : String(r[c])}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              {result.report_type === 'summary' && <ReportChart result={result} />}
              <div style={{ marginTop: tokens.space3 }}>
                <Button variant="secondary" disabled={busy} onClick={handleExport} aria-label="Export report to CSV">
                  Export CSV
                </Button>
              </div>
            </>
          )}
        </Card>
      )}

      {csv && (
        <Card title="CSV export">
          <pre
            tabIndex={0}
            aria-label="Exported CSV content"
            style={{ background: tokens.bgPanel, padding: tokens.space3, borderRadius: tokens.radiusMd, overflowX: 'auto', fontSize: tokens.fontSizeXs }}
          >
            {csv}
          </pre>
        </Card>
      )}

      <Card title="Schedule delivery">
        <form onSubmit={handleSchedule} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: tokens.space3 }}>
          <Input label="Cron schedule (5 fields)" value={cron} onChange={(e) => setCron(e.target.value)} required aria-required="true" />
          <Input label="Recipients (comma separated emails)" value={recipient} onChange={(e) => setRecipient(e.target.value)} />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy || !tenantId}>Schedule</Button>
          </div>
        </form>
        {scheduleMsg && (
          <div role="status" style={{ color: tokens.success, marginTop: tokens.space2, fontSize: tokens.fontSizeSm }}>
            {scheduleMsg}
          </div>
        )}
      </Card>

      <Card title="Joined multi-block report">
        <Button variant="secondary" disabled={busy || !objectApi.trim()} onClick={handleValidateJoined} aria-label="Validate joined report definition">
          Validate joined definition
        </Button>
        {joinedMsg && (
          <div role="status" style={{ color: tokens.fgMuted, marginTop: tokens.space2, fontSize: tokens.fontSizeSm }}>
            {joinedMsg}
          </div>
        )}
      </Card>

      {error && (
        <div role="alert" style={{ color: tokens.danger, fontSize: tokens.fontSizeSm }}>
          {error}
        </div>
      )}
    </div>
  );
}

export default ReportsView;
