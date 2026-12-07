// BL4622: Mobile-first responsive components — bottom nav, record cards,
// quick-action bottom sheet, FAB. All touch targets ≥ 44 px per WCAG 2.2.

import React from 'react';
import { tokens } from '../src/tokens';

// ---------------------------------------------------------------------------
// Responsive layout wrapper
// ---------------------------------------------------------------------------

const PHONE_BP = 639;

export function useIsPhone(): boolean {
  const [isPhone, setIsPhone] = React.useState(
    typeof window !== 'undefined' ? window.innerWidth <= PHONE_BP : true,
  );
  React.useEffect(() => {
    const mq = window.matchMedia(`(max-width: ${PHONE_BP}px)`);
    const handler = (e: MediaQueryListEvent) => setIsPhone(e.matches);
    mq.addEventListener('change', handler);
    setIsPhone(mq.matches);
    return () => mq.removeEventListener('change', handler);
  }, []);
  return isPhone;
}

// ---------------------------------------------------------------------------
// Bottom Navigation
// ---------------------------------------------------------------------------

interface NavItem {
  id: string;
  label: string;
  icon: string; // emoji placeholder for icons
}

const NAV_ITEMS: NavItem[] = [
  { id: 'home', label: 'Home', icon: '🏠' },
  { id: 'records', label: 'Records', icon: '📋' },
  { id: 'drafts', label: 'Drafts', icon: '✏️' },
  { id: 'settings', label: 'Settings', icon: '⚙️' },
];

export function BottomNav({ active, onNavigate }: { active: string; onNavigate: (id: string) => void }) {
  return (
    <nav
      role="navigation"
      aria-label="Main navigation"
      style={{
        position: 'fixed',
        bottom: 0,
        left: 0,
        right: 0,
        height: 56,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-around',
        backgroundColor: tokens.bgPanel,
        borderTop: `1px solid ${tokens.border}`,
        zIndex: 100,
      }}
    >
      {NAV_ITEMS.map((item) => {
        const isActive = active === item.id;
        return (
          <button
            key={item.id}
            onClick={() => onNavigate(item.id)}
            aria-current={isActive ? 'page' : undefined}
            style={{
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'center',
              flex: 1,
              minHeight: 44,
              minWidth: 44,
              background: 'none',
              border: 'none',
              color: isActive ? tokens.accent : tokens.fgMuted,
              fontSize: tokens.fontSizeXs,
              cursor: 'pointer',
              padding: `${tokens.space1} 0`,
            }}
          >
            <span style={{ fontSize: '1.25rem', marginBottom: 2 }} aria-hidden="true">{item.icon}</span>
            <span>{item.label}</span>
          </button>
        );
      })}
    </nav>
  );
}

// ---------------------------------------------------------------------------
// Record Card (phone list item)
// ---------------------------------------------------------------------------

interface RecordCardProps {
  primary: string;
  secondary?: string;
  status?: string;
  onClick?: () => void;
  onLongPress?: () => void;
}

export function RecordCard({ primary, secondary, status, onClick, onLongPress }: RecordCardProps) {
  const timerRef = React.useRef<ReturnType<typeof setTimeout>>();

  const handlePointerDown = () => {
    if (onLongPress) {
      timerRef.current = setTimeout(onLongPress, 500);
    }
  };

  const handlePointerUp = () => {
    if (timerRef.current) clearTimeout(timerRef.current);
  };

  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onClick}
      onPointerDown={handlePointerDown}
      onPointerUp={handlePointerUp}
      onPointerLeave={handlePointerUp}
      onKeyDown={(e) => { if (e.key === 'Enter' && onClick) onClick(); }}
      style={{
        minHeight: 48,
        padding: `${tokens.space3} ${tokens.space4}`,
        backgroundColor: tokens.bgPanel,
        borderRadius: tokens.radiusMd,
        border: `1px solid ${tokens.border}`,
        cursor: 'pointer',
        display: 'flex',
        flexDirection: 'column',
        gap: tokens.space1,
      }}
    >
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <span style={{ fontWeight: 600, color: tokens.fg }}>{primary}</span>
        {status && (
          <span style={{
            fontSize: tokens.fontSizeXs,
            padding: '2px 8px',
            borderRadius: tokens.radiusSm,
            backgroundColor: tokens.bgRaised,
            color: tokens.fgMuted,
          }}>{status}</span>
        )}
      </div>
      {secondary && <span style={{ fontSize: tokens.fontSizeSm, color: tokens.fgMuted }}>{secondary}</span>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Quick Action Bottom Sheet
// ---------------------------------------------------------------------------

interface QuickActionSheetProps {
  open: boolean;
  actions: { label: string; onClick: () => void }[];
  onClose: () => void;
}

export function QuickActionSheet({ open, actions, onClose }: QuickActionSheetProps) {
  if (!open) return null;
  return (
    <>
      {/* Backdrop */}
      <div
        onClick={onClose}
        style={{
          position: 'fixed', inset: 0, backgroundColor: 'rgba(0,0,0,0.5)', zIndex: 200,
        }}
      />
      {/* Sheet */}
      <div
        role="dialog"
        aria-label="Quick actions"
        style={{
          position: 'fixed', bottom: 0, left: 0, right: 0,
          backgroundColor: tokens.bgPanel,
          borderTopLeftRadius: tokens.radiusLg,
          borderTopRightRadius: tokens.radiusLg,
          padding: tokens.space4,
          zIndex: 201,
          display: 'flex', flexDirection: 'column', gap: tokens.space2,
        }}
      >
        <div style={{ width: 40, height: 4, backgroundColor: tokens.border, borderRadius: 2, margin: '0 auto 8px' }} />
        {actions.map((a, i) => (
          <button
            key={i}
            onClick={() => { a.onClick(); onClose(); }}
            style={{
              minHeight: 44, padding: `${tokens.space3} ${tokens.space4}`,
              backgroundColor: tokens.bgRaised, color: tokens.fg,
              border: 'none', borderRadius: tokens.radiusMd,
              fontSize: tokens.fontSizeBase, cursor: 'pointer', textAlign: 'left',
            }}
          >{a.label}</button>
        ))}
        <button
          onClick={onClose}
          style={{
            minHeight: 44, padding: `${tokens.space3} ${tokens.space4}`,
            backgroundColor: 'transparent', color: tokens.fgMuted,
            border: 'none', fontSize: tokens.fontSizeBase, cursor: 'pointer', marginTop: tokens.space2,
          }}
        >Cancel</button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------
// Floating Action Button
// ---------------------------------------------------------------------------

export function FAB({ onClick, label = 'Add' }: { onClick: () => void; label?: string }) {
  return (
    <button
      onClick={onClick}
      aria-label={label}
      style={{
        position: 'fixed', bottom: 72, right: 16,
        width: 56, height: 56, borderRadius: '50%',
        backgroundColor: tokens.accent, color: '#fff',
        border: 'none', fontSize: '1.5rem',
        display: 'flex', alignItems: 'center', justifyContent: 'center',
        boxShadow: tokens.shadowMd, cursor: 'pointer', zIndex: 99,
      }}
    >+</button>
  );
}