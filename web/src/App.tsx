// BL4535: Web app shell — login, business switcher, navigation, record list
// and record detail pages driven by object metadata, flat UI kit.

import React from 'react';
import { api, type Tenant, type User, type ObjectDefinition, type FieldDefinition } from './api';
import { applyTokens, tokens } from './tokens';
import { Button, Card, Input, RecordDetail, RecordTable, Sidebar, TopBar } from './components';
// BL4622: mobile-first responsive layout — bottom nav, record cards, quick actions, PWA
import { useIsPhone, BottomNav, RecordCard, QuickActionSheet, FAB } from '../mobile/components';
// BL4572: CRM-specific pages (Accounts, Contacts, Leads with Convert, Opportunities kanban)
import { CrmView, isCrmObject } from './crm';
// BL4780: purchasing and inventory pages (requisitions, goods receipts, stock)
import { ProcurementView } from './procurement';
// BL4871: inventory and warehouse pages (items, stock, reservations, putaway, cycle counts)
import { InventoryView } from './inventory';

const PROCUREMENT_OBJECTS = new Set(['purchase_requisition', 'purchase_order', 'goods_receipt', 'stock_level', 'inventory_transfer']);

function isProcurementObject(apiName: string): boolean {
  return PROCUREMENT_OBJECTS.has(apiName.toLowerCase());
}
// BL4782: manufacturing and projects pages
import { ManufacturingView } from './manufacturing';
import { ProjectsView } from './projects';
// BL4778: service pages — cases with SLA, knowledge, omnichannel inbox, work orders
import { CasesPage, KnowledgePage, InboxPage, WorkOrdersPage, isServicePage } from './service';
// BL4874: quality and logistics pages — inspections, shipments, trade screening
import { QualityPage, LogisticsPage, TradePage, isQualityPage } from './quality';
// BL4781: HR pages — employees, org units, leave requests, payroll runs
import { HrEmployeesPage, HrOrgUnitsPage, HrLeavePage, HrPayrollPage, isHrPage } from './hr';
import {
  AdminUsersPage,
  AdminRolesPage,
  AdminSodPage,
  AdminAuditPage,
  AdminTenantPage,
  isAdminPage,
} from './admin';
// BL4784: home dashboard with role-based KPI tiles and saved layouts
import { HomePage } from './home';
// BL4785: report builder page
import { ReportsView } from './reports';
import { FinanceView } from './finance';
// BL4786: i18n — locale picker in the top bar, translated nav labels
import { I18nProvider, LocaleSelect, useI18n } from './i18n';

const NAV_I18N_KEYS: Record<string, string> = {
  'sankasi.home': 'nav.home',
  'sankasi.manufacturing': 'nav.manufacturing',
  'sankasi.projects': 'nav.projects',
  'service-cases': 'nav.cases',
  'service-knowledge': 'nav.knowledge',
  'service-inbox': 'nav.inbox',
  'service-work-orders': 'nav.workOrders',
};

// ---------------------------------------------------------------------------
// Global styles injected once
// ---------------------------------------------------------------------------

const GLOBAL_CSS = `
  *, *::before, *::after { box-sizing: border-box; margin: 0; padding: 0; }
  html, body, #root { height: 100%; width: 100%; }
  body {
    background-color: ${tokens.bg};
    color: ${tokens.fg};
    font-family: ${tokens.fontFamily};
    -webkit-font-smoothing: antialiased;
  }
  a { color: ${tokens.accent}; text-decoration: none; }
  a:hover { text-decoration: underline; }
  ::selection { background: ${tokens.accent}; color: #fff; }
  input:focus, select:focus, button:focus-visible {
    outline: 2px solid ${tokens.accent};
    outline-offset: 1px;
  }
`;

function useGlobalStyles() {
  React.useEffect(() => {
    applyTokens();
    const style = document.createElement('style');
    style.textContent = GLOBAL_CSS;
    document.head.appendChild(style);
    return () => { document.head.removeChild(style); };
  }, []);
}

// ---------------------------------------------------------------------------
// Login page
// ---------------------------------------------------------------------------

function LoginPage({ onLogin }: { onLogin: () => void }) {
  const [email, setEmail] = React.useState('');
  const [password, setPassword] = React.useState('');
  const [error, setError] = React.useState('');
  const [loading, setLoading] = React.useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setLoading(true);
    try {
      await api.login(email, password);
      onLogin();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Login failed');
    } finally {
      setLoading(false);
    }
  };

  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        height: '100vh',
        padding: tokens.space4,
      }}
    >
      <Card title="Sign in to Sankasi" style={{ width: '100%', maxWidth: '400px' }}>
        <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space4 }}>
          <Input
            label="Email"
            type="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            placeholder="you@example.com"
            required
            autoFocus
          />
          <Input
            label="Password"
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder="••••••••"
            required
          />
          {error && (
            <div style={{ color: tokens.danger, fontSize: tokens.fontSizeSm }}>{error}</div>
          )}
          <Button type="submit" variant="primary" disabled={loading} style={{ width: '100%' }}>
            {loading ? 'Signing in…' : 'Sign in'}
          </Button>
        </form>
      </Card>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Authenticated shell
// ---------------------------------------------------------------------------

// BL4776: role-based navigation visibility. Admin entries need an admin-ish
// profile (administrator/admin/platform/owner); everyone else never sees them.
const ADMIN_PROFILE = /admin|administrator|platform|owner|system/i;
const ADMIN_NAV = new Set(['admin-users', 'admin-roles', 'admin-sod', 'admin-audit', 'admin-tenant']);
export function isNavAllowedForProfile(apiName: string, profile?: string | null): boolean {
  if (!ADMIN_NAV.has(apiName)) return true;
  return !!profile && ADMIN_PROFILE.test(profile);
}

function AppShell({ user, onLogout }: { user: User; onLogout: () => void }) {
  const [tenants, setTenants] = React.useState<Tenant[]>([]);
  const [currentTenantId, setCurrentTenantId] = React.useState('');
  const [objects, setObjects] = React.useState<ObjectDefinition[]>([]);
  const [activeObject, setActiveObject] = React.useState('');
  const [fields, setFields] = React.useState<FieldDefinition[]>([]);
  const [records, setRecords] = React.useState<Record<string, unknown>[]>([]);
  const [totalRecords, setTotalRecords] = React.useState(0);
  const [page, setPage] = React.useState(1);
  const [selectedRecordId, setSelectedRecordId] = React.useState<string | null>(null);
  const [selectedRecord, setSelectedRecord] = React.useState<Record<string, unknown> | null>(null);
  const [loading, setLoading] = React.useState(false);

  // Load tenants on mount
  React.useEffect(() => {
    api.listTenants().then((ts) => {
      setTenants(ts);
      if (ts.length > 0) setCurrentTenantId(ts[0].id);
    }).catch(() => {});
  }, []);

  // Load objects when tenant changes
  React.useEffect(() => {
    if (!currentTenantId) return;
    api.listObjects().then((objs) => {
      setObjects(objs.filter((o) => o.is_active));
      if (objs.length > 0 && !activeObject) {
        setActiveObject(objs[0].api_name);
      }
    }).catch(() => {});
  }, [currentTenantId]);

  // Load fields + records when active object changes
  React.useEffect(() => {
    if (!activeObject || !currentTenantId) return;
    setLoading(true);
    setSelectedRecordId(null);
    setSelectedRecord(null);
    setPage(1);

    Promise.all([
      api.getObjectFields(activeObject),
      api.listRecords(activeObject, 1, 25),
    ])
      .then(([flds, list]) => {
        setFields(flds);
        setRecords(list.records);
        setTotalRecords(list.total);
      })
      .catch(() => {
        setFields([]);
        setRecords([]);
        setTotalRecords(0);
      })
      .finally(() => setLoading(false));
  }, [activeObject, currentTenantId]);

  // Load records on page change
  React.useEffect(() => {
    if (!activeObject || !currentTenantId || page === 1) return;
    setLoading(true);
    api.listRecords(activeObject, page, 25)
      .then((list) => {
        setRecords(list.records);
        setTotalRecords(list.total);
      })
      .catch(() => {})
      .finally(() => setLoading(false));
  }, [page]);

  // Load selected record detail
  React.useEffect(() => {
    if (!selectedRecordId || !activeObject) return;
    api.getRecord(activeObject, selectedRecordId)
      .then((rec) => setSelectedRecord(rec))
      .catch(() => setSelectedRecord(null));
  }, [selectedRecordId, activeObject]);

  const handleSwitchTenant = async (tenantId: string) => {
    try {
      await api.switchTenant(tenantId);
      setCurrentTenantId(tenantId);
      setActiveObject('');
      setRecords([]);
      setFields([]);
    } catch {
      // stay on current tenant
    }
  };

  const handleLogout = async () => {
    try { await api.logout(); } catch {}
    onLogout();
  };

  const currentTenant = tenants.find((t) => t.id === currentTenantId);
  const navItems = [
    ...objects.map((o) => ({ apiName: o.api_name, label: o.label_plural || o.label })),
    // BL4782: dedicated manufacturing and projects pages.
    { apiName: 'sankasi.manufacturing', label: 'Manufacturing' },
    { apiName: 'sankasi.projects', label: 'Projects' },
    // BL4784: home dashboard entry
    { apiName: 'sankasi.home', label: 'Home' },
    // BL4778: fixed service navigation entries
    { apiName: 'service-cases', label: 'Cases' },
    { apiName: 'service-knowledge', label: 'Knowledge' },
    { apiName: 'service-inbox', label: 'Inbox' },
    { apiName: 'service-work-orders', label: 'Work Orders' },
    // BL4874: quality and logistics navigation entries
    { apiName: 'quality-inspections', label: 'Quality' },
    { apiName: 'logistics-shipments', label: 'Logistics' },
    { apiName: 'trade-screening', label: 'Trade Screening' },
    // BL4785: report builder
    { apiName: 'sankasi.reports', label: 'Reports' },
    { apiName: 'sankasi.finance', label: 'Finance' },
    // BL4871: inventory and warehouse entries
    { apiName: 'sankasi.inventory', label: 'Inventory' },
    { apiName: 'sankasi.warehouse', label: 'Warehouse' },
    // BL4783: admin and security pages
    { apiName: 'admin-users', label: 'Users' },
    { apiName: 'admin-roles', label: 'Roles' },
    { apiName: 'admin-sod', label: 'SoD Conflicts' },
    { apiName: 'admin-audit', label: 'Audit Log' },
    { apiName: 'admin-tenant', label: 'Tenant Settings' },
    // BL4781: HR pages
    { apiName: 'hr-employees', label: 'Employees' },
    { apiName: 'hr-org-units', label: 'Org Units' },
    { apiName: 'hr-leave', label: 'Leave Requests' },
    { apiName: 'hr-payroll', label: 'Payroll' },
  ];

  // BL4786: translated sidebar labels for the fixed entries (en/de/fr/es/hi).
  const { t } = useI18n();
  // BL4776: role-based visibility — admin entries only for admin profiles.
  const translatedNav = navItems
    .filter((item) => isNavAllowedForProfile(item.apiName, user.profile))
    .map((item) => {
      const key = NAV_I18N_KEYS[item.apiName];
      return key ? { ...item, label: t(key) } : item;
    });

  const totalPages = Math.max(1, Math.ceil(totalRecords / 25));

  // Columns for list view: show first 6 fields
  const columns = fields.slice(0, 6).map((f) => ({
    apiName: f.api_name,
    label: f.label,
    fieldType: f.field_type,
  }));

  // BL4622: phone viewport uses bottom nav + record cards instead of sidebar + table
  const isPhone = useIsPhone();
  const [mobileTab, setMobileTab] = React.useState('records');
  const [quickActionsOpen, setQuickActionsOpen] = React.useState(false);
  const [, setQuickActionsRecord] = React.useState<{id: string; primary: string} | null>(null);

  if (isPhone) {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', height: '100vh', paddingBottom: 56 }}>
        <TopBar
          userName={user.display_name}
          tenantName={currentTenant?.name || 'Loading…'}
          tenants={tenants.map((t) => ({ id: t.id, name: t.name }))}
          onSwitchTenant={handleSwitchTenant}
          onLogout={handleLogout}
          onNavigate={setActiveObject}
          navItems={translatedNav}
        />
        <main style={{ flex: 1, overflow: 'auto', padding: tokens.space4 }}>
          {mobileTab === 'records' && !loading && records.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space3 }}>
              {records.map((r) => {
                const rid = String(r.id);
                const primary = String(r[fields[0]?.api_name] || rid);
                const secondary = fields[1] ? String(r[fields[1].api_name] || '') : undefined;
                return (
                  <RecordCard
                    key={rid}
                    primary={primary}
                    secondary={secondary}
                    onClick={() => { setSelectedRecordId(rid); setSelectedRecord({ id: rid, ...r }); }}
                    onLongPress={() => { setQuickActionsRecord({ id: rid, primary }); setQuickActionsOpen(true); }}
                  />
                );
              })}
            </div>
          )}
          {mobileTab === 'drafts' && (
            <div style={{ color: tokens.fgMuted, padding: tokens.space4 }}>Drafts synced via IndexedDB (BL4622)</div>
          )}
        </main>
        <FAB onClick={() => setQuickActionsOpen(true)} label="Quick actions" />
        <BottomNav active={mobileTab} onNavigate={setMobileTab} />
        <QuickActionSheet
          open={quickActionsOpen}
          onClose={() => setQuickActionsOpen(false)}
          actions={[
            { label: 'Edit', onClick: () => {} },
            { label: 'Delete', onClick: () => {} },
            { label: 'Share', onClick: () => {} },
          ]}
        />
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100vh' }}>
      <TopBar
        userName={user.display_name}
        tenantName={currentTenant?.name || 'Loading…'}
        tenants={tenants.map((t) => ({ id: t.id, name: t.name }))}
        onSwitchTenant={handleSwitchTenant}
        onLogout={handleLogout}
        trailing={<LocaleSelect />}
        onNavigate={setActiveObject}
        navItems={translatedNav}
      />

      <div style={{ display: 'flex', flex: 1, overflow: 'hidden' }}>
        <Sidebar items={translatedNav} active={activeObject} onSelect={setActiveObject} />

        <main style={{ flex: 1, overflow: 'auto', padding: tokens.space6, minWidth: 0 }}>
          {loading && (
            <div style={{ color: tokens.fgMuted, padding: tokens.space4 }}>Loading…</div>
          )}

          {!loading && activeObject && (
            <>
              <h2
                style={{
                  fontFamily: tokens.fontFamily,
                  fontSize: tokens.fontSizeXl,
                  marginBottom: tokens.space4,
                  color: tokens.fg,
                }}
              >
                {objects.find((o) => o.api_name === activeObject)?.label_plural || activeObject}
              </h2>

              {/* BL4572: CRM objects use specialized views (kanban, related lists, lead convert) */}
              {activeObject === 'sankasi.home' ? (
                <HomePage userId={user.id} onOpenObject={setActiveObject} />
              ) : activeObject === 'sankasi.reports' ? (
                <ReportsView tenantId={currentTenantId} />
              ) : activeObject === 'sankasi.finance' ? (
                <FinanceView />
              ) : isAdminPage(activeObject) ? (
                activeObject === 'admin-users' ? (
                  <AdminUsersPage />
                ) : activeObject === 'admin-roles' ? (
                  <AdminRolesPage />
                ) : activeObject === 'admin-sod' ? (
                  <AdminSodPage />
                ) : activeObject === 'admin-audit' ? (
                  <AdminAuditPage />
                ) : (
                  <AdminTenantPage />
                )
              ) : isHrPage(activeObject) ? (
                activeObject === 'hr-employees' ? (
                  <HrEmployeesPage />
                ) : activeObject === 'hr-org-units' ? (
                  <HrOrgUnitsPage />
                ) : activeObject === 'hr-leave' ? (
                  <HrLeavePage />
                ) : (
                  <HrPayrollPage />
                )
              ) : isServicePage(activeObject) ? (
                activeObject === 'service-cases' ? (
                  <CasesPage />
                ) : activeObject === 'service-knowledge' ? (
                  <KnowledgePage />
                ) : activeObject === 'service-inbox' ? (
                  <InboxPage />
                ) : (
                  <WorkOrdersPage />
                )
              ) : isQualityPage(activeObject) ? (
                activeObject === 'quality-inspections' ? (
                  <QualityPage tenantId={currentTenantId} />
                ) : activeObject === 'logistics-shipments' ? (
                  <LogisticsPage tenantId={currentTenantId} />
                ) : (
                  <TradePage tenantId={currentTenantId} />
                )
              ) : isProcurementObject(activeObject) ? (
                <ProcurementView objectApiName={activeObject} tenantId={currentTenantId || null} />
              ) : activeObject === 'sankasi.inventory' || activeObject === 'sankasi.warehouse' ? (
                <InventoryView objectApiName={activeObject} tenantId={currentTenantId || null} />
              ) : activeObject === 'sankasi.manufacturing' ? (
                <ManufacturingView tenantId={currentTenantId} />
              ) : activeObject === 'sankasi.projects' ? (
                <ProjectsView tenantId={currentTenantId} currentUserId={user.id} />
              ) : isCrmObject(activeObject) ? (
                <CrmView
                  objectApiName={activeObject}
                  records={records as { id: string }[]}
                  fields={fields}
                  selectedRecordId={selectedRecordId as string | null}
                  selectedRecord={selectedRecord as { id: string } | null}
                  onSelectRecord={setSelectedRecordId}
                  onBack={() => { setSelectedRecordId(null); setSelectedRecord(null); }}
                  page={page}
                  totalPages={totalPages}
                  onPageChange={setPage}
                />
              ) : selectedRecordId && selectedRecord ? (
                <RecordDetail
                  fields={fields.map((f) => ({
                    apiName: f.api_name,
                    label: f.label,
                    fieldType: f.field_type,
                    required: f.required,
                  }))}
                  record={selectedRecord}
                  onBack={() => { setSelectedRecordId(null); setSelectedRecord(null); }}
                />
              ) : (
                <RecordTable
                  columns={columns}
                  records={records}
                  onSelectRecord={setSelectedRecordId}
                  page={page}
                  totalPages={totalPages}
                  onPageChange={setPage}
                />
              )}
            </>
          )}

          {!loading && !activeObject && navItems.length === 0 && (
            <div style={{ color: tokens.fgMuted, padding: tokens.space8, textAlign: 'center' }}>
              No objects available. Create objects via the platform API.
            </div>
          )}
        </main>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Root App
// ---------------------------------------------------------------------------

function App() {
  // BL4786: the whole shell runs under the i18n provider (en/de/fr/es/hi).
  return (
    <I18nProvider>
      <AppInner />
    </I18nProvider>
  );
}

function AppInner() {
  useGlobalStyles();
  const [user, setUser] = React.useState<User | null>(null);
  const [checking, setChecking] = React.useState(true);

  // Check for existing session on mount
  React.useEffect(() => {
    api.me()
      .then((u) => setUser(u))
      .catch(() => setUser(null))
      .finally(() => setChecking(false));
  }, []);

  if (checking) {
    return (
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          height: '100vh',
          color: tokens.fgMuted,
          fontFamily: tokens.fontFamily,
        }}
      >
        Loading…
      </div>
    );
  }

  if (!user) {
    return <LoginPage onLogin={() => {
      api.me().then(setUser).catch(() => {});
    }} />;
  }

  return <AppShell user={user} onLogout={() => setUser(null)} />;
}

export default App;