// BL4779: finance pages — chart of accounts, journal entries, AR invoices,
// AP vendor bills, trial balance and P&L, wired to the real axum finance
// endpoints (crates/server/src/finance_api.rs) through the FinanceApi typed
// client. Flat Sankasi design, light and dark via tokens, accessible tables
// and forms with empty and error states.

import React from 'react';
import { financeApi, type FinanceOpenItem, type FinanceJournalEntry } from './api';
import { tokens } from './tokens';
import { Card, Input } from './components';

const td: React.CSSProperties = {
  padding: tokens.space2,
  borderBottom: `1px solid ${tokens.border}`,
  fontSize: tokens.fontSizeSm,
};

function ErrorBox({ message }: { message: string }) {
  return (
    <div role="alert" style={{ color: tokens.danger, padding: tokens.space2, fontSize: tokens.fontSizeSm }}>
      {message}
    </div>
  );
}

function EmptyBox({ message }: { message: string }) {
  return (
    <div role="status" style={{ color: tokens.fgMuted, padding: tokens.space3, fontSize: tokens.fontSizeSm }}>
      {message}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Chart of accounts
// ---------------------------------------------------------------------------

export function AccountsPage() {
  const [items, setItems] = React.useState<{ id: string; code: string; name: string; kind: string; is_group: boolean }[]>([]);
  const [q, setQ] = React.useState('');
  const [error, setError] = React.useState('');
  const [loaded, setLoaded] = React.useState(false);

  const load = React.useCallback(async (query: string) => {
    setError('');
    try {
      const r = await financeApi.listAccounts(query);
      setItems(r.items);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load accounts');
    } finally {
      setLoaded(true);
    }
  }, []);

  React.useEffect(() => { load(''); }, [load]);

  return (
    <div>
      <h2 style={{ color: tokens.fg, fontSize: tokens.fontSizeXl }}>Chart of Accounts</h2>
      <form onSubmit={(e) => { e.preventDefault(); load(q); }}>
        <Input label="Search accounts" value={q} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setQ(e.target.value)} />
        <button type="submit">Search</button>
      </form>
      {error ? <ErrorBox message={error} /> : loaded && items.length === 0 ? (
        <EmptyBox message="No accounts found." />
      ) : (
        <table aria-label="Chart of accounts">
          <thead><tr><th scope="col">Code</th><th scope="col">Name</th><th scope="col">Kind</th><th scope="col">Group</th></tr></thead>
          <tbody>
            {items.map((a) => (
              <tr key={a.id}><td style={td}>{a.code}</td><td style={td}>{a.name}</td><td style={td}>{a.kind}</td><td style={td}>{a.is_group ? 'group' : ''}</td></tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Journal entries
// ---------------------------------------------------------------------------

export function JournalPage() {
  const [entries, setEntries] = React.useState<FinanceJournalEntry[]>([]);
  const [selected, setSelected] = React.useState<FinanceJournalEntry | null>(null);
  const [q, setQ] = React.useState('');
  const [error, setError] = React.useState('');
  const [loaded, setLoaded] = React.useState(false);

  const load = React.useCallback(async (query: string) => {
    setError('');
    try {
      const r = await financeApi.listJournal(query);
      setEntries(r.items);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load journal');
    } finally {
      setLoaded(true);
    }
  }, []);

  React.useEffect(() => { load(''); }, [load]);

  if (selected) {
    return (
      <div>
        <button onClick={() => setSelected(null)}>Back to journal</button>
        <h2 style={{ color: tokens.fg, fontSize: tokens.fontSizeXl }}>Journal {selected.doc_number}</h2>
        <p style={{ color: tokens.fgMuted, fontSize: tokens.fontSizeSm }}>{selected.description}</p>
        <table aria-label="Journal lines">
          <thead><tr><th scope="col">Account</th><th scope="col">Debit</th><th scope="col">Credit</th></tr></thead>
          <tbody>
            {selected.lines.map((l, i) => (
              <tr key={i}><td style={td}>{l.account_code}</td><td style={td}>{l.debit}</td><td style={td}>{l.credit}</td></tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }

  return (
    <div>
      <h2 style={{ color: tokens.fg, fontSize: tokens.fontSizeXl }}>Journal Entries</h2>
      <form onSubmit={(e) => { e.preventDefault(); load(q); }}>
        <Input label="Search journal" value={q} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setQ(e.target.value)} />
        <button type="submit">Search</button>
      </form>
      {error ? <ErrorBox message={error} /> : loaded && entries.length === 0 ? (
        <EmptyBox message="No journal entries found." />
      ) : (
        <table aria-label="Journal entries">
          <thead><tr><th scope="col">Doc</th><th scope="col">Type</th><th scope="col">Description</th><th scope="col">Posted</th></tr></thead>
          <tbody>
            {entries.map((d) => (
              <tr key={d.id} onClick={() => setSelected(d)} style={{ cursor: 'pointer' }}>
                <td style={td}>{d.doc_number}</td><td style={td}>{d.doc_type}</td><td style={td}>{d.description}</td><td style={td}>{new Date(d.posted_at).toLocaleString()}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// AR invoices / AP bills (open items)
// ---------------------------------------------------------------------------

export function OpenItemsPage({ kind, title }: { kind: 'ar' | 'ap'; title: string }) {
  const [items, setItems] = React.useState<FinanceOpenItem[]>([]);
  const [q, setQ] = React.useState('');
  const [error, setError] = React.useState('');
  const [loaded, setLoaded] = React.useState(false);

  const load = React.useCallback(async (query: string) => {
    setError('');
    try {
      const r = kind === 'ar' ? await financeApi.listArInvoices(query) : await financeApi.listApBills(query);
      setItems(r.items);
    } catch (err) {
      setError(err instanceof Error ? err.message : `Failed to load ${title}`);
    } finally {
      setLoaded(true);
    }
  }, [kind, title]);

  React.useEffect(() => { load(''); }, [load]);

  return (
    <div>
      <h2 style={{ color: tokens.fg, fontSize: tokens.fontSizeXl }}>{title}</h2>
      <form onSubmit={(e) => { e.preventDefault(); load(q); }}>
        <Input label={`Search ${title}`} value={q} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setQ(e.target.value)} />
        <button type="submit">Search</button>
      </form>
      {error ? <ErrorBox message={error} /> : loaded && items.length === 0 ? (
        <EmptyBox message={`No ${title.toLowerCase()} found.`} />
      ) : (
        <table aria-label={title}>
          <thead><tr><th scope="col">Amount</th><th scope="col">Currency</th><th scope="col">Due</th><th scope="col">Status</th></tr></thead>
          <tbody>
            {items.map((o) => (
              <tr key={o.id}><td style={td}>{o.amount}</td><td style={td}>{o.currency_code}</td><td style={td}>{o.due_date}</td><td style={td}>{o.cleared ? 'cleared' : 'open'}</td></tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

export function ArInvoicesPage() {
  return <OpenItemsPage kind="ar" title="AR Invoices" />;
}

export function ApBillsPage() {
  return <OpenItemsPage kind="ap" title="AP Vendor Bills" />;
}

// ---------------------------------------------------------------------------
// Trial balance
// ---------------------------------------------------------------------------

export function TrialBalancePage() {
  const [data, setData] = React.useState<Awaited<ReturnType<typeof financeApi.trialBalance>> | null>(null);
  const [error, setError] = React.useState('');

  React.useEffect(() => {
    financeApi.trialBalance().then(setData).catch((err) => setError(err instanceof Error ? err.message : 'Failed to load trial balance'));
  }, []);

  return (
    <div>
      <h2 style={{ color: tokens.fg, fontSize: tokens.fontSizeXl }}>Trial Balance</h2>
      {error ? <ErrorBox message={error} /> : data && data.rows.length === 0 ? (
        <EmptyBox message="No journal activity yet." />
      ) : data ? (
        <>
          <table aria-label="Trial balance rows">
            <thead><tr><th scope="col">Account</th><th scope="col">Name</th><th scope="col">Debit</th><th scope="col">Credit</th></tr></thead>
            <tbody>
              {data.rows.map((r) => (
                <tr key={r.account_code}><td style={td}>{r.account_code}</td><td style={td}>{r.account_name}</td><td style={td}>{r.debit}</td><td style={td}>{r.credit}</td></tr>
              ))}
            </tbody>
          </table>
          <p role="status" style={{ color: tokens.fg, fontSize: tokens.fontSizeSm, marginTop: tokens.space3 }}>
            Total debit {data.total_debit}, total credit {data.total_credit} — {data.is_balanced ? 'balanced' : `out of balance by ${data.difference}`}.
          </p>
        </>
      ) : null}
    </div>
  );
}

// ---------------------------------------------------------------------------
// P&L report
// ---------------------------------------------------------------------------

export function PnlPage() {
  const [data, setData] = React.useState<Awaited<ReturnType<typeof financeApi.pnl>> | null>(null);
  const [error, setError] = React.useState('');

  React.useEffect(() => {
    financeApi.pnl().then(setData).catch((err) => setError(err instanceof Error ? err.message : 'Failed to load P&L'));
  }, []);

  return (
    <div>
      <h2 style={{ color: tokens.fg, fontSize: tokens.fontSizeXl }}>Profit and Loss</h2>
      {error ? <ErrorBox message={error} /> : data && data.rows.length === 0 ? (
        <EmptyBox message="No revenue or expense activity yet." />
      ) : data ? (
        <>
          <table aria-label="Profit and loss rows">
            <thead><tr><th scope="col">Account</th><th scope="col">Name</th><th scope="col">Debit</th><th scope="col">Credit</th></tr></thead>
            <tbody>
              {data.rows.map((r) => (
                <tr key={r.account_code}><td style={td}>{r.account_code}</td><td style={td}>{r.account_name}</td><td style={td}>{r.debit}</td><td style={td}>{r.credit}</td></tr>
              ))}
            </tbody>
          </table>
          <p role="status" style={{ color: tokens.fg, fontSize: tokens.fontSizeSm, marginTop: tokens.space3 }}>
            Revenue {data.revenue}, expenses {data.expenses}, net income {data.net_income}.
          </p>
        </>
      ) : null}
    </div>
  );
}

// ---------------------------------------------------------------------------
// AP bill create form (validation via the real AP crate)
// ---------------------------------------------------------------------------

export function ApBillCreatePage() {
  const [billNumber, setBillNumber] = React.useState('');
  const [quantity, setQuantity] = React.useState('1');
  const [unitPrice, setUnitPrice] = React.useState('');
  const [total, setTotal] = React.useState('');
  const [message, setMessage] = React.useState('');
  const [error, setError] = React.useState('');

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setMessage('');
    const qty = Number(quantity);
    const price = Number(unitPrice);
    const tot = Number(total);
    if (!billNumber.trim()) { setError('Bill number is required.'); return; }
    if (!(qty > 0)) { setError('Quantity must be greater than zero.'); return; }
    if (!(price > 0)) { setError('Unit price must be greater than zero.'); return; }
    if (Math.abs(qty * price - tot) > 1e-9) { setError('Total must equal quantity times unit price.'); return; }
    try {
      const r = await financeApi.validateApBill({
        bill_number: billNumber,
        lines: [{ quantity, unit_price: unitPrice, amount: qty * price }],
        total_amount: tot,
        withholding_amount: 0,
        net_payable: tot,
      });
      if (r.valid) {
        setMessage('Bill validated by the AP engine.');
      } else {
        setError(r.error || 'Bill rejected by the AP engine.');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Validation request failed');
    }
  };

  return (
    <Card title="New AP Vendor Bill">
      <form onSubmit={handleSubmit}>
        <Input label="Bill number" value={billNumber} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setBillNumber(e.target.value)} />
        <Input label="Quantity" value={quantity} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setQuantity(e.target.value)} />
        <Input label="Unit price" value={unitPrice} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setUnitPrice(e.target.value)} />
        <Input label="Total" value={total} onChange={(e: React.ChangeEvent<HTMLInputElement>) => setTotal(e.target.value)} />
        <button type="submit">Validate bill</button>
      </form>
      {error ? <ErrorBox message={error} /> : null}
      {message ? <div role="status" style={{ color: tokens.success || tokens.fg, fontSize: tokens.fontSizeSm }}>{message}</div> : null}
    </Card>
  );
}

// ---------------------------------------------------------------------------
// Finance shell
// ---------------------------------------------------------------------------

const PAGES = [
  { key: 'accounts', label: 'Chart of Accounts' },
  { key: 'journal', label: 'Journal Entries' },
  { key: 'ar', label: 'AR Invoices' },
  { key: 'ap', label: 'AP Vendor Bills' },
  { key: 'ap-create', label: 'New AP Bill' },
  { key: 'tb', label: 'Trial Balance' },
  { key: 'pnl', label: 'Profit and Loss' },
] as const;

type PageKey = typeof PAGES[number]['key'];

export function FinanceView() {
  const [page, setPage] = React.useState<PageKey>('accounts');
  return (
    <div>
      <nav aria-label="Finance pages" style={{ display: 'flex', gap: tokens.space2, marginBottom: tokens.space4, flexWrap: 'wrap' as const }}>
        {PAGES.map((p) => (
          <button
            key={p.key}
            aria-current={page === p.key ? 'page' : undefined}
            onClick={() => setPage(p.key)}
            style={{
              fontWeight: page === p.key ? 600 : 400,
              color: page === p.key ? tokens.fg : tokens.fgMuted,
            }}
          >
            {p.label}
          </button>
        ))}
      </nav>
      {page === 'accounts' ? <AccountsPage />
        : page === 'journal' ? <JournalPage />
        : page === 'ar' ? <ArInvoicesPage />
        : page === 'ap' ? <ApBillsPage />
        : page === 'ap-create' ? <ApBillCreatePage />
        : page === 'tb' ? <TrialBalancePage />
        : <PnlPage />}
    </div>
  );
}

export default FinanceView;
