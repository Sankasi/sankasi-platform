// BL4782: tests for the projects page — earned value computation through
// the real ProjectsView component with the API client mocked.

import { describe, expect, it, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, fireEvent } from '@testing-library/react';
import '@testing-library/jest-dom';
import { ProjectsView } from './projects';
import { api } from './api';

vi.mock('./api', () => ({
  api: {
    createProject: vi.fn(),
    createWbsElement: vi.fn(),
    recordTimeEntry: vi.fn(),
    getBudgetVsActuals: vi.fn(),
    computeEarnedValue: vi.fn(),
  },
}));

const TENANT = '11111111-1111-1111-1111-111111111111';
const USER = '22222222-2222-2222-2222-222222222222';

describe('ProjectsView (BL4782)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('computes earned value through the API and shows SPI/CPI/health', async () => {
    vi.mocked(api.computeEarnedValue).mockResolvedValue({
      snapshot: {
        planned_value: '50000',
        earned_value: '40000',
        actual_cost: '45000',
        schedule_variance: '-10000',
        cost_variance: '-5000',
        spi: '0.8',
        cpi: '0.888888888888888889',
        eac: '112500',
        etc: '67500',
        vac: '-12500',
        bac: '100000',
        as_of_date: '2026-06-30',
      },
      health: 'red',
    });

    render(<ProjectsView tenantId={TENANT} currentUserId={USER} />);

    fireEvent.change(screen.getByLabelText('BAC'), { target: { value: '100000' } });
    fireEvent.change(screen.getByLabelText('Planned value (PV)'), { target: { value: '50000' } });
    fireEvent.change(screen.getByLabelText('Earned value (EV)'), { target: { value: '40000' } });
    fireEvent.change(screen.getByLabelText('Actual cost (AC)'), { target: { value: '45000' } });
    fireEvent.change(screen.getByLabelText('As of'), { target: { value: '2026-06-30' } });
    fireEvent.click(screen.getByRole('button', { name: 'Compute' }));

    await waitFor(() => {
      expect(api.computeEarnedValue).toHaveBeenCalledWith({
        bac: '100000',
        planned_value: '50000',
        earned_value: '40000',
        actual_cost: '45000',
        as_of_date: '2026-06-30',
      });
    });
    await waitFor(() => {
      expect(screen.getByText('red')).toBeInTheDocument();
    });
    expect(screen.getByText('0.8')).toBeInTheDocument();
  });

  it('shows an error when the API rejects a project creation', async () => {
    vi.mocked(api.createProject).mockRejectedValue(new Error('database not configured'));

    render(<ProjectsView tenantId={TENANT} currentUserId={USER} />);
    fireEvent.change(screen.getByLabelText('Project code'), { target: { value: 'P-001' } });
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Test Project' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create project' }));

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('database not configured');
    });
  });
});
