// BL4782: Projects pages — projects with WBS task elements, time entries
// and earned value analysis, wired to the real axum endpoints in
// crates/server. Flat Sankasi design via tokens + shared component kit.

import React from 'react';
import { api, type BudgetVsActuals, type EarnedValueResponse } from './api';
import { tokens } from './tokens';
import { Button, Card, Input } from './components';

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', minWidth: 120 }}>
      <span style={{ color: tokens.fgMuted, fontSize: tokens.fontSizeSm }}>{label}</span>
      <span style={{ fontSize: tokens.fontSizeBase, fontWeight: 600 }}>{value}</span>
    </div>
  );
}

export function ProjectsView({ tenantId, currentUserId }: { tenantId: string; currentUserId: string }) {
  const [error, setError] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [projectCode, setProjectCode] = React.useState('');
  const [projectName, setProjectName] = React.useState('');
  const [currency, setCurrency] = React.useState('USD');
  const [wbsCode, setWbsCode] = React.useState('');
  const [wbsName, setWbsName] = React.useState('');
  const [wbsProjectId, setWbsProjectId] = React.useState('');
  const [lastWbsId, setLastWbsId] = React.useState('');
  const [teWbsId, setTeWbsId] = React.useState('');
  const [teHours, setTeHours] = React.useState('8');
  const [teRate, setTeRate] = React.useState('80');
  const [teDate, setTeDate] = React.useState('');
  const [teEmployee, setTeEmployee] = React.useState('');
  const [wipAccount, setWipAccount] = React.useState('1300');
  const [clearingAccount, setClearingAccount] = React.useState('3100');
  const [lastEntry, setLastEntry] = React.useState<string | null>(null);
  // Budget vs actuals + earned value
  const [bva, setBva] = React.useState<BudgetVsActuals | null>(null);
  const [ev, setEv] = React.useState<EarnedValueResponse | null>(null);
  const [evBac, setEvBac] = React.useState('100000');
  const [evPv, setEvPv] = React.useState('50000');
  const [evEvc, setEvEvc] = React.useState('40000');
  const [evAc, setEvAc] = React.useState('45000');
  const [evDate, setEvDate] = React.useState('');

  const handleCreateProject = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (!tenantId) {
      setError('Select a tenant first.');
      return;
    }
    setBusy(true);
    try {
      const project = await api.createProject({
        tenant_id: tenantId,
        project_code: projectCode,
        name: projectName,
        currency_code: currency,
        customer_id: null,
        start_date: null,
        end_date: null,
        description: null,
      });
      setWbsProjectId(project.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create project');
    } finally {
      setBusy(false);
    }
  };

  const handleCreateWbs = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setBusy(true);
    try {
      const wbs = await api.createWbsElement({
        tenant_id: tenantId,
        project_id: wbsProjectId,
        wbs_code: wbsCode,
        name: wbsName,
        is_billing_element: false,
      });
      setLastWbsId(wbs.id);
      setTeWbsId(wbs.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create WBS element');
    } finally {
      setBusy(false);
    }
  };

  const handleRecordTime = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setBusy(true);
    try {
      const entry = await api.recordTimeEntry({
        tenant_id: tenantId,
        wbs_element_id: teWbsId,
        employee_id: teEmployee || currentUserId,
        entry_date: teDate,
        hours: teHours,
        hourly_rate: teRate,
        description: null,
        wip_account_code: wipAccount,
        labour_clearing_account_code: clearingAccount,
        created_by: currentUserId,
      });
      setLastEntry(`${entry.hours} h → ${entry.amount} (posted)`);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to record time entry');
    } finally {
      setBusy(false);
    }
  };

  const handleLoadBudget = async () => {
    setError('');
    setBusy(true);
    try {
      const result = await api.getBudgetVsActuals(teWbsId, tenantId);
      setBva(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load budget vs actuals');
    } finally {
      setBusy(false);
    }
  };

  const handleComputeEv = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setBusy(true);
    try {
      const result = await api.computeEarnedValue({
        bac: evBac,
        planned_value: evPv,
        earned_value: evEvc,
        actual_cost: evAc,
        as_of_date: evDate,
      });
      setEv(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to compute earned value');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
      <Card title="New project">
        <form
          onSubmit={handleCreateProject}
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: tokens.space3 }}
        >
          <Input label="Project code" value={projectCode} onChange={(e) => setProjectCode(e.target.value)} required aria-required="true" />
          <Input label="Name" value={projectName} onChange={(e) => setProjectName(e.target.value)} required aria-required="true" />
          <Input label="Currency" value={currency} onChange={(e) => setCurrency(e.target.value)} required aria-required="true" />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy}>
              {busy ? 'Saving…' : 'Create project'}
            </Button>
          </div>
        </form>
        {wbsProjectId && (
          <div style={{ color: tokens.fgMuted, marginTop: tokens.space2, fontSize: tokens.fontSizeSm }}>
            Project created ({wbsProjectId}). Use its ID below to add tasks.
          </div>
        )}
      </Card>

      <Card title="New task (WBS element)">
        <form
          onSubmit={handleCreateWbs}
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: tokens.space3 }}
        >
          <Input label="Project ID" value={wbsProjectId} onChange={(e) => setWbsProjectId(e.target.value)} required aria-required="true" />
          <Input label="WBS code" value={wbsCode} onChange={(e) => setWbsCode(e.target.value)} required aria-required="true" />
          <Input label="Task name" value={wbsName} onChange={(e) => setWbsName(e.target.value)} required aria-required="true" />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy}>Add task</Button>
          </div>
        </form>
        {lastWbsId && (
          <div style={{ color: tokens.fgMuted, marginTop: tokens.space2, fontSize: tokens.fontSizeSm }}>
            Task created ({lastWbsId}).
          </div>
        )}
      </Card>

      <Card title="Time entry">
        <form
          onSubmit={handleRecordTime}
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: tokens.space3 }}
        >
          <Input label="WBS element ID" value={teWbsId} onChange={(e) => setTeWbsId(e.target.value)} required aria-required="true" />
          <Input label="Employee ID" value={teEmployee} onChange={(e) => setTeEmployee(e.target.value)} placeholder="defaults to you" />
          <Input label="Date" type="date" value={teDate} onChange={(e) => setTeDate(e.target.value)} required aria-required="true" />
          <Input label="Hours" value={teHours} onChange={(e) => setTeHours(e.target.value)} required aria-required="true" />
          <Input label="Hourly rate" value={teRate} onChange={(e) => setTeRate(e.target.value)} required aria-required="true" />
          <Input label="WIP account" value={wipAccount} onChange={(e) => setWipAccount(e.target.value)} required aria-required="true" />
          <Input label="Labour clearing account" value={clearingAccount} onChange={(e) => setClearingAccount(e.target.value)} required aria-required="true" />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy}>Record time</Button>
          </div>
        </form>
        {lastEntry && (
          <div style={{ color: tokens.success, marginTop: tokens.space2, fontSize: tokens.fontSizeSm }}>
            Time entry posted: {lastEntry}
          </div>
        )}
      </Card>

      <Card title="Budget vs actuals">
        <div style={{ display: 'flex', gap: tokens.space3, alignItems: 'flex-end', flexWrap: 'wrap' }}>
          <Input label="WBS element ID" value={teWbsId} onChange={(e) => setTeWbsId(e.target.value)} style={{ minWidth: 260 }} />
          <Button variant="secondary" disabled={busy || !teWbsId} onClick={handleLoadBudget} aria-label="Load budget versus actuals">
            Load
          </Button>
        </div>
        {bva && (
          <div style={{ display: 'flex', gap: tokens.space6, marginTop: tokens.space4, flexWrap: 'wrap' }}>
            <Metric label="Budget" value={`${bva.budget_amount} ${bva.currency_code}`} />
            <Metric label="Actuals" value={`${bva.actual_amount} ${bva.currency_code}`} />
            <Metric
              label="Variance"
              value={`${bva.variance} ${bva.currency_code}`}
            />
          </div>
        )}
      </Card>

      <Card title="Earned value">
        <form
          onSubmit={handleComputeEv}
          style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(180px, 1fr))', gap: tokens.space3 }}
        >
          <Input label="BAC" value={evBac} onChange={(e) => setEvBac(e.target.value)} required aria-required="true" />
          <Input label="Planned value (PV)" value={evPv} onChange={(e) => setEvPv(e.target.value)} required aria-required="true" />
          <Input label="Earned value (EV)" value={evEvc} onChange={(e) => setEvEvc(e.target.value)} required aria-required="true" />
          <Input label="Actual cost (AC)" value={evAc} onChange={(e) => setEvAc(e.target.value)} required aria-required="true" />
          <Input label="As of" type="date" value={evDate} onChange={(e) => setEvDate(e.target.value)} required aria-required="true" />
          <div style={{ display: 'flex', alignItems: 'flex-end' }}>
            <Button type="submit" variant="primary" disabled={busy}>Compute</Button>
          </div>
        </form>
        {ev && (
          <div style={{ display: 'flex', gap: tokens.space6, marginTop: tokens.space4, flexWrap: 'wrap' }}>
            <Metric label="SPI" value={ev.snapshot.spi} />
            <Metric label="CPI" value={ev.snapshot.cpi} />
            <Metric label="EAC" value={ev.snapshot.eac} />
            <Metric label="ETC" value={ev.snapshot.etc} />
            <Metric label="VAC" value={ev.snapshot.vac} />
            <Metric label="Health" value={ev.health} />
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

export default ProjectsView;
