// BL4781: component tests for the HR pages — employees, org units,
// leave requests with approvals and payroll runs with payslips.
// Each page is exercised through its real fetch path against the mocked
// /api/hr/* endpoints (list + search + detail + create + validation).

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import {
  HrEmployeesPage,
  HrOrgUnitsPage,
  HrLeavePage,
  HrPayrollPage,
} from './hr';

const EMPLOYEES = {
  records: [
    { id: 'e-1', data: { employee_number: 'E-001', first_name: 'Asha', last_name: 'Nair', email: 'asha@sankasi.test' } },
    { id: 'e-2', data: { employee_number: 'E-002', first_name: 'Ravi', last_name: 'Kumar', email: '' } },
  ],
  total: 2,
  page: 1,
  page_size: 25,
};

const EMPLOYEE_DETAIL = EMPLOYEES.records[0];

const ORG_UNITS = {
  records: [
    { id: 'd-1', data: { name: 'Engineering', department_code: 'ENG', description: 'Product engineering' } },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

const LEAVE = {
  records: [
    { id: 'l-1', employee_number: 'E-001', absence_type: 'annual', start_date: '2026-12-10', end_date: '2026-12-12', reason: null, status: 'pending', created_at: '2026-12-01T00:00:00Z' },
  ],
  total: 1,
  page: 1,
  page_size: 25,
};

const RUN = {
  id: 'r-1',
  period_month: '2026-11',
  status: 'computed',
  employee_count: 1,
  total_net: '35985.50',
  payslips: [
    {
      id: 'p-1',
      run_id: 'r-1',
      employee_number: 'E-001',
      employee_name: 'Asha Nair',
      month: '2026-11',
      gross_pay: '55000.00',
      total_deductions: '19014.50',
      net_pay: '35985.50',
      lines: [{ component_code: 'BASIC', amount: '40000.00' }],
    },
  ],
  created_at: '2026-12-01T00:00:00Z',
};

function jsonResponse(data: unknown, status = 200) {
  return new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
}

let fetchMock: any;

beforeEach(() => {
  fetchMock = vi.fn(async (url: any, init?: any) => {
    const path = url.replace('/api', '');
    const body = init?.body ? JSON.parse(init.body as string) : {};
    if (path.startsWith('/hr/employees?')) return jsonResponse(EMPLOYEES);
    if (path === '/hr/employees/e-1') return jsonResponse(EMPLOYEE_DETAIL);
    if (path === '/hr/employees' && init?.method === 'POST') {
      if (!body.employee_number?.trim() || !body.first_name?.trim() || !body.last_name?.trim())
        return jsonResponse({ error: 'employee_number, first_name and last_name are required' }, 400);
      return jsonResponse({ id: 'e-new' }, 201);
    }
    if (path === '/hr/employees/e-1' && init?.method === 'PATCH') {
      if (!body.first_name?.trim()) return jsonResponse({ error: 'first_name cannot be blank' }, 400);
      return jsonResponse({ id: 'e-1' });
    }
    if (path.startsWith('/hr/org-units?')) return jsonResponse(ORG_UNITS);
    if (path === '/hr/org-units' && init?.method === 'POST') {
      if (!body.name?.trim()) return jsonResponse({ error: 'name is required' }, 400);
      return jsonResponse({ id: 'd-new' }, 201);
    }
    if (path.startsWith('/hr/leave-requests?')) return jsonResponse(LEAVE);
    if (path === '/hr/leave-requests' && init?.method === 'POST') {
      if (!body.employee_number?.trim()) return jsonResponse({ error: 'employee_number is required' }, 400);
      if (body.end_date < body.start_date) return jsonResponse({ error: 'end_date must be on or after start_date' }, 400);
      return jsonResponse({ id: 'l-new', status: 'pending' }, 201);
    }
    if (path === '/hr/leave-requests/l-1/approve' && init?.method === 'POST') {
      if (body.decision !== 'approved' && body.decision !== 'rejected')
        return jsonResponse({ error: 'decision must be approved or rejected' }, 400);
      return jsonResponse({ id: 'l-1', status: body.decision });
    }
    if (path === '/hr/payroll/runs' && init?.method === 'POST') {
      if (!body.employees?.length) return jsonResponse({ error: 'employees must not be empty' }, 400);
      return jsonResponse({ id: 'r-new', status: 'computed' }, 201);
    }
    if (path.startsWith('/hr/payroll/runs')) return jsonResponse({ records: [RUN], total: 1 });
    if (path === '/hr/payroll/runs/r-1') return jsonResponse(RUN);
    return jsonResponse({ error: 'Not found' }, 404);
  });
  vi.stubGlobal('fetch', fetchMock as unknown as typeof globalThis.fetch);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

// ---------------------------------------------------------------------------
// Employees
// ---------------------------------------------------------------------------

describe('HrEmployeesPage', () => {
  it('lists employees with names and emails', async () => {
    render(<HrEmployeesPage />);
    await waitFor(() => expect(screen.getByText('E-001')).toBeTruthy());
    expect(screen.getByText('Asha Nair')).toBeTruthy();
    expect(screen.getByText('Ravi Kumar')).toBeTruthy();
  });

  it('searches employees via the q parameter', async () => {
    render(<HrEmployeesPage />);
    await waitFor(() => expect(screen.getByText('E-001')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Search employees'), { target: { value: 'asha' } });
    await waitFor(() => {
      const call = fetchMock.mock.calls.find((u: any) => String(u[0]).includes('/hr/employees?') && String(u[0]).includes('q=asha'));
      expect(call).toBeTruthy();
    });
  });

  it('opens employee detail and edits through PATCH', async () => {
    render(<HrEmployeesPage />);
    await waitFor(() => expect(screen.getByText('E-001')).toBeTruthy());
    fireEvent.click(screen.getByText('E-001'));
    await waitFor(() => expect(screen.getByLabelText('Employee detail')).toBeTruthy());
    expect(screen.getByText('asha@sankasi.test')).toBeTruthy();
    fireEvent.click(screen.getByText('Edit'));
    const input = screen.getByLabelText('First name');
    fireEvent.change(input, { target: { value: 'Asha R' } });
    fireEvent.click(screen.getByText('Save changes'));
    await waitFor(() => {
      const patch = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'PATCH' && String(c[0]).includes('/hr/employees/e-1'));
      expect(patch).toBeTruthy();
      expect(JSON.parse(patch[1].body).first_name).toBe('Asha R');
    });
  });

  it('validates the create form and posts a new employee', async () => {
    render(<HrEmployeesPage />);
    await waitFor(() => expect(screen.getByText('New employee')).toBeTruthy());
    fireEvent.click(screen.getByText('New employee'));
    fireEvent.submit(screen.getByLabelText('Create employee form'));
    await waitFor(() => expect(screen.getByText('Employee number is required')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Employee number'), { target: { value: 'E-100' } });
    fireEvent.change(screen.getByLabelText('First name'), { target: { value: 'Meera' } });
    fireEvent.change(screen.getByLabelText('Last name'), { target: { value: 'Iyer' } });
    fireEvent.submit(screen.getByLabelText('Create employee form'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/hr/employees'));
      expect(post).toBeTruthy();
      expect(JSON.parse(post[1].body).employee_number).toBe('E-100');
    });
  });

  it('shows an empty state and an error state with retry', async () => {
    render(<HrEmployeesPage />);
    await waitFor(() => expect(screen.getByText('E-001')).toBeTruthy());
    fetchMock.mockImplementationOnce(async () => jsonResponse({ records: [], total: 0, page: 1, page_size: 25 }));
    fireEvent.change(screen.getByLabelText('Search employees'), { target: { value: 'nobody' } });
    await waitFor(() => expect(screen.getByText('No employees found')).toBeTruthy());

    fetchMock.mockImplementationOnce(async () => jsonResponse({ error: 'database unavailable' }, 503));
    fireEvent.change(screen.getByLabelText('Search employees'), { target: { value: 'boom' } });
    await waitFor(() => expect(screen.getByText('database unavailable')).toBeTruthy());
    expect(screen.getByLabelText('Retry')).toBeTruthy();
  });
});

// ---------------------------------------------------------------------------
// Org units
// ---------------------------------------------------------------------------

describe('HrOrgUnitsPage', () => {
  it('lists org units and creates one with validation', async () => {
    render(<HrOrgUnitsPage />);
    await waitFor(() => expect(screen.getByText('Engineering')).toBeTruthy());
    fireEvent.click(screen.getByText('New org unit'));
    fireEvent.submit(screen.getByLabelText('Create org unit form'));
    await waitFor(() => expect(screen.getByText('Name is required')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'People Ops' } });
    fireEvent.change(screen.getByLabelText('Code'), { target: { value: 'PPL' } });
    fireEvent.submit(screen.getByLabelText('Create org unit form'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/hr/org-units'));
      expect(post).toBeTruthy();
      expect(JSON.parse(post[1].body).name).toBe('People Ops');
    });
  });

  it('shows an empty state when nothing is seeded', async () => {
    fetchMock.mockImplementationOnce(async () => jsonResponse({ records: [], total: 0, page: 1, page_size: 25, note: 'department object not seeded' }));
    render(<HrOrgUnitsPage />);
    await waitFor(() => expect(screen.getByText('No org units found')).toBeTruthy());
  });
});

// ---------------------------------------------------------------------------
// Leave requests
// ---------------------------------------------------------------------------

describe('HrLeavePage', () => {
  it('lists leave requests with statuses and decides a pending one', async () => {
    render(<HrLeavePage />);
    await waitFor(() => expect(screen.getByText('E-001')).toBeTruthy());
    expect(screen.getByText('pending')).toBeTruthy();
    fireEvent.click(screen.getByLabelText('Approve request l-1'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).includes('/hr/leave-requests/l-1/approve'));
      expect(post).toBeTruthy();
      expect(JSON.parse(post[1].body).decision).toBe('approved');
    });
  });

  it('validates the leave form date order before posting', async () => {
    render(<HrLeavePage />);
    await waitFor(() => expect(screen.getByText('New leave request')).toBeTruthy());
    fireEvent.click(screen.getByText('New leave request'));
    fireEvent.change(screen.getByLabelText('Employee number'), { target: { value: 'E-002' } });
    fireEvent.change(screen.getByLabelText('Start date'), { target: { value: '2026-12-12' } });
    fireEvent.change(screen.getByLabelText('End date'), { target: { value: '2026-12-10' } });
    fireEvent.click(screen.getByText('Submit request'));
    await waitFor(() => expect(screen.getByText('End date must be on or after start date')).toBeTruthy());
    const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/hr/leave-requests'));
    expect(post).toBeFalsy();
  });

  it('submits a valid leave request', async () => {
    render(<HrLeavePage />);
    await waitFor(() => expect(screen.getByText('New leave request')).toBeTruthy());
    fireEvent.click(screen.getByText('New leave request'));
    fireEvent.change(screen.getByLabelText('Employee number'), { target: { value: 'E-002' } });
    fireEvent.change(screen.getByLabelText('Start date'), { target: { value: '2026-12-10' } });
    fireEvent.change(screen.getByLabelText('End date'), { target: { value: '2026-12-12' } });
    fireEvent.click(screen.getByText('Submit request'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/hr/leave-requests'));
      expect(post).toBeTruthy();
      expect(JSON.parse(post[1].body).employee_number).toBe('E-002');
    });
  });
});

// ---------------------------------------------------------------------------
// Payroll
// ---------------------------------------------------------------------------

describe('HrPayrollPage', () => {
  it('lists payroll runs and opens the payslip detail', async () => {
    render(<HrPayrollPage />);
    await waitFor(() => expect(screen.getByText('2026-11')).toBeTruthy());
    fireEvent.click(screen.getByText('2026-11'));
    await waitFor(() => expect(screen.getByLabelText('Payslips')).toBeTruthy());
    expect(screen.getByText('Asha Nair')).toBeTruthy();
    expect(screen.getByText('35,985.50')).toBeTruthy();
  });

  it('validates period month and basic salary in the run form', async () => {
    render(<HrPayrollPage />);
    await waitFor(() => expect(screen.getByText('New payroll run')).toBeTruthy());
    fireEvent.click(screen.getByText('New payroll run'));
    fireEvent.change(screen.getByLabelText('Period month (YYYY-MM)'), { target: { value: 'nov' } });
    fireEvent.change(screen.getByLabelText('Employee number'), { target: { value: 'E-001' } });
    fireEvent.change(screen.getByLabelText('Basic salary'), { target: { value: '40000' } });
    fireEvent.click(screen.getByText('Compute run'));
    await waitFor(() => expect(screen.getByText('Period month must be YYYY-MM')).toBeTruthy());
    fireEvent.change(screen.getByLabelText('Period month (YYYY-MM)'), { target: { value: '2026-11' } });
    fireEvent.change(screen.getByLabelText('Basic salary'), { target: { value: '0' } });
    fireEvent.click(screen.getByText('Compute run'));
    await waitFor(() => expect(screen.getByText('Basic salary must be a positive number')).toBeTruthy());
  });

  it('computes a run through the shipped payroll engine path', async () => {
    render(<HrPayrollPage />);
    await waitFor(() => expect(screen.getByText('New payroll run')).toBeTruthy());
    fireEvent.click(screen.getByText('New payroll run'));
    fireEvent.change(screen.getByLabelText('Period month (YYYY-MM)'), { target: { value: '2026-12' } });
    fireEvent.change(screen.getByLabelText('Employee number'), { target: { value: 'E-001' } });
    fireEvent.change(screen.getByLabelText('Basic salary'), { target: { value: '40000' } });
    fireEvent.change(screen.getByLabelText('HRA'), { target: { value: '15000' } });
    fireEvent.click(screen.getByText('Compute run'));
    await waitFor(() => {
      const post = fetchMock.mock.calls.find((c: any) => c[1]?.method === 'POST' && String(c[0]).endsWith('/hr/payroll/runs'));
      expect(post).toBeTruthy();
      const body = JSON.parse(post[1].body);
      expect(body.period_month).toBe('2026-12');
      expect(body.employees[0].basic).toBe(40000);
    });
  });
});

// ---------------------------------------------------------------------------
// Typed client unit checks
// ---------------------------------------------------------------------------
