// BL4779: tests for the finance pages — chart of accounts, journal,
// AR/AP open items, AP bill create form, trial balance and P&L through the
// FinanceView component with the financeApi client mocked.

import { describe, expect, it, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import '@testing-library/jest-dom';
import { FinanceView, ApBillCreatePage } from './finance';
import { financeApi } from './api';

vi.mock('./api', () => ({
  financeApi: {
    listAccounts: vi.fn(),
    listJournal: vi.fn(),
    listArInvoices: vi.fn(),
    listApBills: vi.fn(),
    validateApBill: vi.fn(),
    trialBalance: vi.fn(),
    pnl: vi.fn(),
  },
}));

const ACCOUNTS = {
  items: [
    { id: 'a1', code: '1100', name: 'Accounts Receivable', kind: 'asset' as const, is_group: false },
    { id: 'a2', code: '4000', name: 'Sales Revenue', kind: 'revenue' as const, is_group: false },
  ],
  total: 2,
  page: 1,
  page_size: 25,
};

const JOURNAL = {
  items: [
    {
      id: 'j1',
      doc_number: 'INV-1',
      doc_type: 'sales_invoice',
      posted_at: '2026-01-15T10:00:00Z',
      description: 'invoice one',
      lines: [
        { account_code: '1100', debit: '100.000000', credit: '0.000000' },
        { account_code: '4000', debit: '0.000000', credit: '100.000000' },
      ],
    },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

const OPEN = {
  items: [{ id: 'o1', party_id: 'p1', amount: '100.000000', currency_code: 'USD', due_date: '2026-02-15', cleared: false }],
  total: 1,
  page: 1,
  page_size: 25,
};

const TB = {
  rows: [
    { account_code: '1100', account_name: 'Accounts Receivable', debit: '100.000000', credit: '0.000000' },
    { account_code: '4000', account_name: 'Sales Revenue', debit: '0.000000', credit: '100.000000' },
  ],
  total_debit: '100.000000',
  total_credit: '100.000000',
  is_balanced: true,
  difference: '0.000000',
};

const PNL = {
  rows: [{ account_code: '4000', account_name: 'Sales Revenue', debit: '0.000000', credit: '100.000000' }],
  revenue: '100.000000',
  expenses: '0.000000',
  net_income: '100.000000',
};

describe('FinanceView (BL4779)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(financeApi.listAccounts).mockResolvedValue(ACCOUNTS);
  });

  it('shows the chart of accounts with accessible table headers', async () => {
    render(<FinanceView />);
    await waitFor(() => expect(financeApi.listAccounts).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByText('Accounts Receivable')).toBeInTheDocument());
    expect(screen.getByRole('table', { name: 'Chart of accounts' })).toBeInTheDocument();
    expect(screen.getAllByRole('columnheader').length).toBeGreaterThan(0);
  });

  it('searches accounts through the API', async () => {
    render(<FinanceView />);
    await waitFor(() => expect(screen.getByText('Sales Revenue')).toBeInTheDocument());
    fireEvent.change(screen.getByLabelText('Search accounts'), { target: { value: 'sales' } });
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    await waitFor(() => expect(financeApi.listAccounts).toHaveBeenCalledWith('sales'));
  });

  it('shows the empty state when no accounts exist', async () => {
    vi.mocked(financeApi.listAccounts).mockResolvedValue({ ...ACCOUNTS, items: [], total: 0 });
    render(<FinanceView />);
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('No accounts found.'));
  });

  it('shows an error when the accounts endpoint fails', async () => {
    vi.mocked(financeApi.listAccounts).mockRejectedValue(new Error('database not configured'));
    render(<FinanceView />);
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('database not configured'));
  });

  it('lists journal entries, opens a detail view and goes back', async () => {
    vi.mocked(financeApi.listJournal).mockResolvedValue(JOURNAL);
    render(<FinanceView />);
    fireEvent.click(screen.getByRole('button', { name: 'Journal Entries' }));
    await waitFor(() => expect(screen.getByText('INV-1')).toBeInTheDocument());

    fireEvent.click(screen.getByText('INV-1'));
    expect(screen.getByRole('table', { name: 'Journal lines' })).toBeInTheDocument();
    expect(screen.getByText('invoice one')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Back to journal' }));
    await waitFor(() => expect(screen.getByRole('table', { name: 'Journal entries' })).toBeInTheDocument());
  });

  it('lists AR invoices and AP bills with open/cleared status', async () => {
    vi.mocked(financeApi.listArInvoices).mockResolvedValue(OPEN);
    vi.mocked(financeApi.listApBills).mockResolvedValue(OPEN);
    render(<FinanceView />);

    fireEvent.click(screen.getByRole('button', { name: 'AR Invoices' }));
    await waitFor(() => expect(financeApi.listArInvoices).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByText('open')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: 'AP Vendor Bills' }));
    await waitFor(() => expect(financeApi.listApBills).toHaveBeenCalled());
  });

  it('shows the trial balance with totals and balance status', async () => {
    vi.mocked(financeApi.trialBalance).mockResolvedValue(TB);
    render(<FinanceView />);
    fireEvent.click(screen.getByRole('button', { name: 'Trial Balance' }));
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent(/balanced/);
      expect(screen.getByRole('table', { name: 'Trial balance rows' })).toBeInTheDocument();
    });
  });

  it('shows the P&L with revenue, expenses and net income', async () => {
    vi.mocked(financeApi.pnl).mockResolvedValue(PNL);
    render(<FinanceView />);
    fireEvent.click(screen.getByRole('button', { name: 'Profit and Loss' }));
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent('net income 100.000000');
      expect(screen.getByRole('table', { name: 'Profit and loss rows' })).toBeInTheDocument();
    });
  });

  it('validates a well-formed AP bill through the API and confirms', async () => {
    vi.mocked(financeApi.validateApBill).mockResolvedValue({ valid: true });
    render(<FinanceView />);
    fireEvent.click(screen.getByRole('button', { name: 'New AP Bill' }));

    fireEvent.change(screen.getByLabelText('Bill number'), { target: { value: 'B-1' } });
    fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '2' } });
    fireEvent.change(screen.getByLabelText('Unit price'), { target: { value: '50' } });
    fireEvent.change(screen.getByLabelText('Total'), { target: { value: '100' } });
    fireEvent.click(screen.getByRole('button', { name: 'Validate bill' }));

    await waitFor(() => expect(financeApi.validateApBill).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('Bill validated'));
  });

  it('rejects an AP bill whose total does not match qty × price client-side', async () => {
    render(<FinanceView />);
    fireEvent.click(screen.getByRole('button', { name: 'New AP Bill' }));

    fireEvent.change(screen.getByLabelText('Bill number'), { target: { value: 'B-2' } });
    fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '2' } });
    fireEvent.change(screen.getByLabelText('Unit price'), { target: { value: '50' } });
    fireEvent.change(screen.getByLabelText('Total'), { target: { value: '999' } });
    fireEvent.click(screen.getByRole('button', { name: 'Validate bill' }));

    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('Total must equal quantity times unit price'));
    expect(financeApi.validateApBill).not.toHaveBeenCalled();
  });

  it('surfaces a server-side AP validation rejection', async () => {
    vi.mocked(financeApi.validateApBill).mockResolvedValue({ valid: false, error: 'net_payable 999 != total 100 - withholding 0' });
    render(<FinanceView />);
    fireEvent.click(screen.getByRole('button', { name: 'New AP Bill' }));

    fireEvent.change(screen.getByLabelText('Bill number'), { target: { value: 'B-3' } });
    fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '2' } });
    fireEvent.change(screen.getByLabelText('Unit price'), { target: { value: '50' } });
    fireEvent.change(screen.getByLabelText('Total'), { target: { value: '100' } });
    fireEvent.click(screen.getByRole('button', { name: 'Validate bill' }));

    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('net_payable'));
  });
});

describe('ApBillCreatePage client validation (BL4779)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('requires a bill number', async () => {
    render(<ApBillCreatePage />);
    fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '1' } });
    fireEvent.change(screen.getByLabelText('Unit price'), { target: { value: '10' } });
    fireEvent.change(screen.getByLabelText('Total'), { target: { value: '10' } });
    fireEvent.click(screen.getByRole('button', { name: 'Validate bill' }));
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('Bill number is required'));
  });

  it('requires a positive unit price', async () => {
    render(<ApBillCreatePage />);
    fireEvent.change(screen.getByLabelText('Bill number'), { target: { value: 'B' } });
    fireEvent.change(screen.getByLabelText('Quantity'), { target: { value: '1' } });
    fireEvent.change(screen.getByLabelText('Unit price'), { target: { value: '0' } });
    fireEvent.change(screen.getByLabelText('Total'), { target: { value: '0' } });
    fireEvent.click(screen.getByRole('button', { name: 'Validate bill' }));
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('Unit price must be greater than zero'));
  });
});
