// BL4785: tests for the report builder page — running a report, exporting
// CSV, scheduling delivery and validating a joined report through the real
// ReportsView component with the API client mocked.

import { describe, expect, it, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import '@testing-library/jest-dom';
import { ReportsView, ReportChart } from './reports';
import { api } from './api';

vi.mock('./api', () => ({
  api: {
    executeReport: vi.fn(),
    exportReportCsv: vi.fn(),
    createReportSchedule: vi.fn(),
    validateJoinedReport: vi.fn(),
  },
}));

const TENANT = '11111111-1111-1111-1111-111111111111';

const RESULT = {
  report_type: 'tabular',
  columns: ['subject', 'status'],
  rows: [
    { subject: 'Laptop broken', status: 'open' },
    { subject: 'Printer jam', status: 'closed' },
  ],
  total_count: 2,
  matrix_columns: null,
};

describe('ReportsView (BL4785)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('runs a report through the API and shows the result table', async () => {
    vi.mocked(api.executeReport).mockResolvedValue(RESULT);

    render(<ReportsView tenantId={TENANT} />);
    fireEvent.change(screen.getByLabelText('Object API name'), { target: { value: 'case' } });
    fireEvent.click(screen.getByRole('button', { name: 'Run report' }));

    await waitFor(() => {
      expect(api.executeReport).toHaveBeenCalledWith(
        expect.objectContaining({ report_type: 'tabular', object_api: 'case' }),
      );
    });
    await waitFor(() => {
      expect(screen.getByText('Laptop broken')).toBeInTheDocument();
      expect(screen.getByText('Printer jam')).toBeInTheDocument();
    });
  });

  it('shows the empty state when a report returns no rows', async () => {
    vi.mocked(api.executeReport).mockResolvedValue({ ...RESULT, rows: [], total_count: 0 });

    render(<ReportsView tenantId={TENANT} />);
    fireEvent.click(screen.getByRole('button', { name: 'Run report' }));

    await waitFor(() => {
      expect(screen.getByText('No rows matched this report.')).toBeInTheDocument();
    });
  });

  it('exports the result to CSV through the API and shows it', async () => {
    vi.mocked(api.executeReport).mockResolvedValue(RESULT);
    vi.mocked(api.exportReportCsv).mockResolvedValue({
      csv: 'subject,status\nLaptop broken,open\nPrinter jam,closed\n',
    });

    render(<ReportsView tenantId={TENANT} />);
    fireEvent.click(screen.getByRole('button', { name: 'Run report' }));
    await waitFor(() => expect(screen.getByText(/Results \(2\)/)).toBeInTheDocument());
    fireEvent.click(screen.getByRole('button', { name: 'Export report to CSV' }));

    await waitFor(() => {
      expect(api.exportReportCsv).toHaveBeenCalledWith(RESULT);
    });
    await waitFor(() => {
      expect(screen.getByLabelText('Exported CSV content')).toHaveTextContent('Laptop broken,open');
    });
  });

  it('schedules a delivery and shows a confirmation', async () => {
    vi.mocked(api.createReportSchedule).mockResolvedValue({ scheduled: true });

    render(<ReportsView tenantId={TENANT} />);
    fireEvent.change(screen.getByLabelText('Cron schedule (5 fields)'), {
      target: { value: '0 8 * * *' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Schedule' }));

    await waitFor(() => {
      expect(api.createReportSchedule).toHaveBeenCalledWith(
        expect.objectContaining({ schedule_cron: '0 8 * * *', delivery_channel: 'Email' }),
      );
    });
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent('Delivery scheduled');
    });
  });

  it('shows an error when the API rejects the schedule (bad cron)', async () => {
    vi.mocked(api.createReportSchedule).mockRejectedValue(
      new Error('cron expression must have 5 fields, got 2'),
    );

    render(<ReportsView tenantId={TENANT} />);
    fireEvent.change(screen.getByLabelText('Cron schedule (5 fields)'), {
      target: { value: 'every morning' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Schedule' }));

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('cron expression must have 5 fields');
    });
  });

  it('validates a joined multi-block report through the API', async () => {
    vi.mocked(api.validateJoinedReport).mockResolvedValue({ valid: true });

    render(<ReportsView tenantId={TENANT} />);
    fireEvent.change(screen.getByLabelText('Object API name'), { target: { value: 'case' } });
    fireEvent.click(screen.getByRole('button', { name: 'Validate joined report definition' }));

    await waitFor(() => {
      expect(api.validateJoinedReport).toHaveBeenCalledWith(
        expect.objectContaining({
          label: 'Joined report',
          blocks: [expect.objectContaining({ object_api: 'case' })],
        }),
      );
    });
    await waitFor(() => {
      expect(screen.getAllByRole('status').some((el) => el.textContent?.includes('valid'))).toBe(true);
    });
  });
});

describe('ReportChart (BL4785)', () => {
  it('renders an accessible bar chart for summary results', () => {
    const summary = {
      report_type: 'summary',
      columns: ['status', 'count'],
      rows: [
        { status: 'open', count: 5 },
        { status: 'closed', count: 9 },
      ],
      total_count: 14,
      matrix_columns: null,
    };
    render(<ReportChart result={summary} />);
    expect(screen.getByRole('img', { name: 'Bar chart of count by status' })).toBeInTheDocument();
  });

  it('renders nothing when there is no numeric column', () => {
    const { container } = render(
      <ReportChart
        result={{
          report_type: 'summary',
          columns: ['status'],
          rows: [{ status: 'open' }],
          total_count: 1,
          matrix_columns: null,
        }}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });
});
