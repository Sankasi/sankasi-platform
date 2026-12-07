// BL4535: Flat UI kit components using Sankasi OS design tokens.
// No gloss, no gradients — clean surfaces with subtle borders and shadows.

import React from 'react';
import { tokens } from './tokens';

const baseStyle: React.CSSProperties = {
  fontFamily: tokens.fontFamily,
  fontSize: tokens.fontSizeSm,
  color: tokens.fg,
};

// ---------------------------------------------------------------------------
// Button
// ---------------------------------------------------------------------------

interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'danger' | 'ghost';
}

export function Button({ variant = 'secondary', style, ...props }: ButtonProps) {
  const variants: Record<string, React.CSSProperties> = {
    primary: {
      backgroundColor: tokens.accent,
      color: '#fff',
      border: 'none',
    },
    secondary: {
      backgroundColor: tokens.bgRaised,
      color: tokens.fg,
      border: `1px solid ${tokens.border}`,
    },
    danger: {
      backgroundColor: tokens.danger,
      color: '#fff',
      border: 'none',
    },
    ghost: {
      backgroundColor: 'transparent',
      color: tokens.fgMuted,
      border: 'none',
    },
  };

  return (
    <button
      {...props}
      style={{
        ...baseStyle,
        padding: `${tokens.space2} ${tokens.space4}`,
        borderRadius: tokens.radiusMd,
        cursor: props.disabled ? 'not-allowed' : 'pointer',
        opacity: props.disabled ? 0.5 : 1,
        transition: 'background-color 0.15s ease',
        ...variants[variant],
        ...style,
      }}
    />
  );
}

// ---------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------

interface InputProps extends React.InputHTMLAttributes<HTMLInputElement> {
  label?: string;
}

export function Input({ label, style, id, ...props }: InputProps) {

  // BL4778: associate the label with the input so screen readers and tests can find it.
  const autoId = React.useId();
  const inputId = id || autoId;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space1 }}>
      {label && (
        <label htmlFor={inputId} style={{ ...baseStyle, fontSize: tokens.fontSizeXs, color: tokens.fgMuted }}>
          {label}
        </label>
      )}
      <input
        id={inputId}
        {...props}
        style={{
          ...baseStyle,
          padding: `${tokens.space2} ${tokens.space3}`,
          backgroundColor: tokens.bgPanel,
          border: `1px solid ${tokens.border}`,
          borderRadius: tokens.radiusMd,
          outline: 'none',
          ...style,
        }}
      />
    </div>
  );
}

// ---------------------------------------------------------------------------
// Select
// ---------------------------------------------------------------------------

interface SelectProps extends React.SelectHTMLAttributes<HTMLSelectElement> {
  label?: string;
  options: { value: string; label: string }[];
}

export function Select({ label, options, style, id, ...props }: SelectProps) {
  // BL4778: associate the label with the select for accessibility.
  const autoId = React.useId();
  const selectId = id || autoId;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: tokens.space1 }}>
      {label && (
        <label htmlFor={selectId} style={{ ...baseStyle, fontSize: tokens.fontSizeXs, color: tokens.fgMuted }}>
          {label}
        </label>
      )}
      <select
        id={selectId}
        {...props}
        style={{
          ...baseStyle,
          padding: `${tokens.space2} ${tokens.space3}`,
          backgroundColor: tokens.bgPanel,
          border: `1px solid ${tokens.border}`,
          borderRadius: tokens.radiusMd,
          outline: 'none',
          ...style,
        }}
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Card
// ---------------------------------------------------------------------------

interface CardProps {
  children: React.ReactNode;
  title?: string;
  style?: React.CSSProperties;
}

export function Card({ children, title, style }: CardProps) {
  return (
    <div
      style={{
        backgroundColor: tokens.bgPanel,
        border: `1px solid ${tokens.border}`,
        borderRadius: tokens.radiusLg,
        padding: tokens.space6,
        boxShadow: tokens.shadowSm,
        ...style,
      }}
    >
      {title && (
        <h3
          style={{
            ...baseStyle,
            fontSize: tokens.fontSizeLg,
            margin: `0 0 ${tokens.space4} 0`,
          }}
        >
          {title}
        </h3>
      )}
      {children}
    </div>
  );
}

// ---------------------------------------------------------------------------
// TopBar (with business switcher)
// ---------------------------------------------------------------------------

interface TopBarProps {
  userName: string;
  tenantName: string;
  tenants: { id: string; name: string }[];
  onSwitchTenant: (id: string) => void;
  onLogout: () => void;
  /** BL4786: optional trailing slot (language picker) rendered at the right edge. */
  trailing?: React.ReactNode;
  /** BL4776: navigate on a top-search hit or a user-menu item. */
  onNavigate?: (apiName: string) => void;
}

export function TopBar({ userName, tenantName, tenants, onSwitchTenant, onLogout, trailing, onNavigate, navItems = [] }: TopBarProps & { navItems?: { apiName: string; label: string }[] }) {
  const [open, setOpen] = React.useState(false);
  // BL4776: top search and user menu state.
  const [search, setSearch] = React.useState('');
  const [menuOpen, setMenuOpen] = React.useState(false);
  const hits = React.useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    return navItems.filter((n) => n.label.toLowerCase().includes(q)).slice(0, 8);
  }, [search, navItems]);

  return (
    <header
      style={{
        ...baseStyle,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        height: '48px',
        padding: `0 ${tokens.space6}`,
        backgroundColor: tokens.bgPanel,
        borderBottom: `1px solid ${tokens.border}`,
        position: 'sticky',
        top: 0,
        zIndex: 100,
      }}
    >
      {/* Left: logo + app name */}
      <div style={{ display: 'flex', alignItems: 'center', gap: tokens.space3 }}>
        <span style={{ fontSize: tokens.fontSizeLg, fontWeight: 600 }}>Sankasi</span>
      </div>

      {/* BL4776: top search across the navigation; keyboard accessible */}
      <div style={{ position: 'relative', flex: 1, maxWidth: 420 }}>
        <input
          type="search"
          aria-label="Global search"
          placeholder="Search"
          value={search}
          onChange={(e) => { setSearch(e.target.value); setMenuOpen(false); }}
          style={{
            ...baseStyle,
            width: '100%',
            padding: `${tokens.space1} ${tokens.space3}`,
            backgroundColor: tokens.bgRaised,
            border: `1px solid ${tokens.border}`,
            borderRadius: tokens.radiusMd,
            color: tokens.fg,
          }}
        />
        {search.trim() && (
          <div
            role="listbox"
            aria-label="Search results"
            style={{
              position: 'absolute',
              top: '100%',
              left: 0,
              right: 0,
              marginTop: tokens.space1,
              backgroundColor: tokens.bgPanel,
              border: `1px solid ${tokens.border}`,
              borderRadius: tokens.radiusMd,
              boxShadow: tokens.shadowMd,
              zIndex: 200,
            }}
          >
            {hits.length === 0 && (
              <div style={{ ...baseStyle, padding: tokens.space3, color: tokens.fgMuted }} role="status">No matches</div>
            )}
            {hits.map((h) => (
              <button
                key={h.apiName}
                role="option"
                aria-selected={false}
                onClick={() => { onNavigate?.(h.apiName); setSearch(''); }}
                style={{
                  ...baseStyle,
                  display: 'block',
                  width: '100%',
                  padding: `${tokens.space2} ${tokens.space4}`,
                  backgroundColor: 'transparent',
                  border: 'none',
                  textAlign: 'left',
                  cursor: 'pointer',
                  color: tokens.fg,
                }}
              >
                {h.label}
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Centre: business switcher */}
      <div style={{ position: 'relative' }}>
        <button
          onClick={() => setOpen(!open)}
          style={{
            ...baseStyle,
            display: 'flex',
            alignItems: 'center',
            gap: tokens.space2,
            padding: `${tokens.space1} ${tokens.space3}`,
            backgroundColor: tokens.bgRaised,
            border: `1px solid ${tokens.border}`,
            borderRadius: tokens.radiusMd,
            cursor: 'pointer',
            color: tokens.fg,
          }}
        >
          <span>{tenantName}</span>
          <span style={{ fontSize: tokens.fontSizeXs }}>▼</span>
        </button>

        {open && tenants.length > 1 && (
          <div
            style={{
              position: 'absolute',
              top: '100%',
              left: 0,
              marginTop: tokens.space1,
              backgroundColor: tokens.bgPanel,
              border: `1px solid ${tokens.border}`,
              borderRadius: tokens.radiusMd,
              boxShadow: tokens.shadowMd,
              minWidth: '200px',
              zIndex: 200,
            }}
          >
            {tenants.map((t) => (
              <button
                key={t.id}
                onClick={() => {
                  onSwitchTenant(t.id);
                  setOpen(false);
                }}
                style={{
                  ...baseStyle,
                  display: 'block',
                  width: '100%',
                  padding: `${tokens.space2} ${tokens.space4}`,
                  backgroundColor: t.name === tenantName ? tokens.bgRaised : 'transparent',
                  border: 'none',
                  textAlign: 'left',
                  cursor: 'pointer',
                  color: tokens.fg,
                }}
              >
                {t.name}
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Right: trailing slot (BL4786 language picker) + user + logout */}
      <div style={{ display: 'flex', alignItems: 'center', gap: tokens.space3 }}>
        {trailing}
      </div>

      {/* Right: user menu (BL4776) with the user's name and a Log out item */}
      <div style={{ position: 'relative', display: 'flex', alignItems: 'center' }}>
        <button
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          aria-label="User menu"
          onClick={() => { setMenuOpen(!menuOpen); }}
          style={{
            ...baseStyle,
            display: 'flex',
            alignItems: 'center',
            gap: tokens.space2,
            padding: `${tokens.space1} ${tokens.space3}`,
            backgroundColor: tokens.bgRaised,
            border: `1px solid ${tokens.border}`,
            borderRadius: tokens.radiusMd,
            cursor: 'pointer',
            color: tokens.fg,
          }}
        >
          <span style={{ color: tokens.fgMuted, fontSize: tokens.fontSizeSm }}>{userName}</span>
          <span aria-hidden="true" style={{ fontSize: tokens.fontSizeXs }}>▾</span>
        </button>
        {menuOpen && (
          <div
            role="menu"
            aria-label="User menu items"
            style={{
              position: 'absolute',
              top: '100%',
              right: 0,
              marginTop: tokens.space1,
              backgroundColor: tokens.bgPanel,
              border: `1px solid ${tokens.border}`,
              borderRadius: tokens.radiusMd,
              boxShadow: tokens.shadowMd,
              minWidth: 160,
              zIndex: 200,
            }}
          >
            <button
              role="menuitem"
              onClick={() => { setMenuOpen(false); onLogout(); }}
              style={{
                ...baseStyle,
                display: 'block',
                width: '100%',
                padding: `${tokens.space2} ${tokens.space4}`,
                backgroundColor: 'transparent',
                border: 'none',
                textAlign: 'left',
                cursor: 'pointer',
                color: tokens.fg,
              }}
            >
              Log out
            </button>
          </div>
        )}
      </div>
    </header>
  );
}

// ---------------------------------------------------------------------------
// Sidebar navigation
// ---------------------------------------------------------------------------

interface NavItem {
  apiName: string;
  label: string;
}

interface SidebarProps {
  items: NavItem[];
  active: string;
  onSelect: (apiName: string) => void;
}

export function Sidebar({ items, active, onSelect }: SidebarProps) {
  return (
    <nav
      style={{
        width: '220px',
        backgroundColor: tokens.bgPanel,
        borderRight: `1px solid ${tokens.border}`,
        padding: `${tokens.space4} 0`,
        flexShrink: 0,
        overflowY: 'auto',
      }}
    >
      <div
        style={{
          ...baseStyle,
          padding: `0 ${tokens.space4} ${tokens.space3}`,
          fontSize: tokens.fontSizeXs,
          color: tokens.fgMuted,
          textTransform: 'uppercase',
          letterSpacing: '0.05em',
        }}
      >
        Objects
      </div>
      {items.map((item) => (
        <button
          key={item.apiName}
          onClick={() => onSelect(item.apiName)}
          style={{
            ...baseStyle,
            display: 'block',
            width: '100%',
            padding: `${tokens.space2} ${tokens.space4}`,
            backgroundColor: item.apiName === active ? tokens.bgRaised : 'transparent',
            border: 'none',
            borderLeft: item.apiName === active ? `3px solid ${tokens.accent}` : '3px solid transparent',
            textAlign: 'left',
            cursor: 'pointer',
            color: item.apiName === active ? tokens.fg : tokens.fgMuted,
            fontSize: tokens.fontSizeSm,
          }}
        >
          {item.label}
        </button>
      ))}
    </nav>
  );
}

// ---------------------------------------------------------------------------
// Record table (list view)
// ---------------------------------------------------------------------------

interface Column {
  apiName: string;
  label: string;
  fieldType: string;
}

interface RecordTableProps {
  columns: Column[];
  records: Record<string, unknown>[];
  onSelectRecord: (id: string) => void;
  page: number;
  totalPages: number;
  onPageChange: (page: number) => void;
}

export function RecordTable({ columns, records, onSelectRecord, page, totalPages, onPageChange }: RecordTableProps) {
  if (records.length === 0) {
    return (
      <div style={{ ...baseStyle, padding: tokens.space8, textAlign: 'center', color: tokens.fgMuted }}>
        No records found.
      </div>
    );
  }

  return (
    <div>
      <table
        style={{
          ...baseStyle,
          width: '100%',
          borderCollapse: 'collapse',
          fontSize: tokens.fontSizeSm,
        }}
      >
        <thead>
          <tr>
            {columns.map((col) => (
              <th
                key={col.apiName}
                style={{
                  padding: `${tokens.space3} ${tokens.space4}`,
                  textAlign: 'left',
                  borderBottom: `2px solid ${tokens.border}`,
                  color: tokens.fgMuted,
                  fontWeight: 600,
                  fontSize: tokens.fontSizeXs,
                  textTransform: 'uppercase',
                  letterSpacing: '0.03em',
                }}
              >
                {col.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {records.map((record, idx) => (
            <tr
              key={String(record.id || idx)}
              onClick={() => onSelectRecord(String(record.id))}
              style={{
                cursor: 'pointer',
                borderBottom: `1px solid ${tokens.border}`,
                transition: 'background-color 0.1s ease',
              }}
              onMouseEnter={(e) => {
                e.currentTarget.style.backgroundColor = tokens.bgRaised;
              }}
              onMouseLeave={(e) => {
                e.currentTarget.style.backgroundColor = 'transparent';
              }}
            >
              {columns.map((col) => (
                <td
                  key={col.apiName}
                  style={{
                    padding: `${tokens.space3} ${tokens.space4}`,
                    maxWidth: '300px',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {formatCellValue(record[col.apiName], col.fieldType)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>

      {/* Pagination */}
      {totalPages > 1 && (
        <div
          style={{
            display: 'flex',
            justifyContent: 'center',
            alignItems: 'center',
            gap: tokens.space3,
            padding: tokens.space4,
          }}
        >
          <Button
            variant="secondary"
            disabled={page <= 1}
            onClick={() => onPageChange(page - 1)}
            style={{ fontSize: tokens.fontSizeXs }}
          >
            ← Prev
          </Button>
          <span style={{ ...baseStyle, color: tokens.fgMuted, fontSize: tokens.fontSizeSm }}>
            Page {page} of {totalPages}
          </span>
          <Button
            variant="secondary"
            disabled={page >= totalPages}
            onClick={() => onPageChange(page + 1)}
            style={{ fontSize: tokens.fontSizeXs }}
          >
            Next →
          </Button>
        </div>
      )}
    </div>
  );
}

function formatCellValue(value: unknown, fieldType: string): string {
  if (value === null || value === undefined) return '';
  if (fieldType === 'checkbox') return value ? '✓' : '';
  if (fieldType === 'datetime' || fieldType === 'date') {
    try {
      return new Date(String(value)).toLocaleString();
    } catch {
      return String(value);
    }
  }
  if (typeof value === 'object') return JSON.stringify(value);
  return String(value);
}

// ---------------------------------------------------------------------------
// Record detail view
// ---------------------------------------------------------------------------

interface FieldDef {
  apiName: string;
  label: string;
  fieldType: string;
  required: boolean;
}

interface RecordDetailProps {
  fields: FieldDef[];
  record: Record<string, unknown>;
  onBack: () => void;
}

export function RecordDetail({ fields, record, onBack }: RecordDetailProps) {
  return (
    <div>
      <Button variant="ghost" onClick={onBack} style={{ marginBottom: tokens.space4, fontSize: tokens.fontSizeXs }}>
        ← Back to list
      </Button>
      <Card>
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))',
            gap: tokens.space6,
          }}
        >
          {fields.map((field) => (
            <div key={field.apiName} style={{ display: 'flex', flexDirection: 'column', gap: tokens.space1 }}>
              <span
                style={{
                  ...baseStyle,
                  fontSize: tokens.fontSizeXs,
                  color: tokens.fgMuted,
                  textTransform: 'uppercase',
                  letterSpacing: '0.03em',
                }}
              >
                {field.label}
                {field.required && <span style={{ color: tokens.danger }}> *</span>}
              </span>
              <span style={{ ...baseStyle, fontSize: tokens.fontSizeBase, wordBreak: 'break-word' }}>
                {formatCellValue(record[field.apiName], field.fieldType) || (
                  <span style={{ color: tokens.fgMuted, fontStyle: 'italic' }}>—</span>
                )}
              </span>
            </div>
          ))}
        </div>
      </Card>
    </div>
  );
}