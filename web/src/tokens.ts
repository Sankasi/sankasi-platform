// BL4535: Sankasi OS design tokens — flat UI kit, no gloss.
// Maps to the compositor's theme palette (crates/sankasi-ui/src/theme.rs).

export const tokens = {
  // Colours (dark mode default; light mode via prefers-color-scheme)
  bg: '#1a1a2e',
  bgPanel: '#16213e',
  bgRaised: '#0f3460',
  fg: '#e8e8e8',
  fgMuted: '#a0a0b0',
  accent: '#4a9eff',
  accentHover: '#3a8eef',
  border: '#2a2a4a',
  danger: '#e74c3c',
  success: '#2ecc71',

  // Typography
  fontFamily: "'Inter', system-ui, -apple-system, sans-serif",
  fontSizeXs: '0.75rem',
  fontSizeSm: '0.875rem',
  fontSizeBase: '1rem',
  fontSizeLg: '1.125rem',
  fontSizeXl: '1.5rem',
  fontSize2xl: '2rem',

  // Spacing (4px grid)
  space1: '0.25rem',
  space2: '0.5rem',
  space3: '0.75rem',
  space4: '1rem',
  space6: '1.5rem',
  space8: '2rem',

  // Radii (flat = minimal rounding)
  radiusSm: '4px',
  radiusMd: '6px',
  radiusLg: '8px',

  // Shadows (subtle, no gloss)
  shadowSm: '0 1px 2px rgba(0,0,0,0.3)',
  shadowMd: '0 2px 8px rgba(0,0,0,0.4)',
} as const;

export type TokenKey = keyof typeof tokens;

/** CSS custom properties injection for runtime theming. */
export function applyTokens(root: HTMLElement = document.documentElement) {
  for (const [key, value] of Object.entries(tokens)) {
    root.style.setProperty(`--sankasi-${camelToKebab(key)}`, value);
  }
}

function camelToKebab(s: string): string {
  return s.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
}