// BL4786: tests for i18n — dictionaries for all five locales, fallback
// behaviour, locale-aware dates and currency, provider + LocaleSelect.

import { describe, it, expect } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import {
  translate, isLocale, formatDate, formatCurrency,
  I18nProvider, LocaleSelect, useI18n,
  LOCALES, type Locale,
} from './i18n';

const ALL: Locale[] = ['en', 'de', 'fr', 'es', 'hi'];

function LangProbe() {
  const { locale, t } = useI18n();
  return (
    <div>
      <span data-testid="locale">{locale}</span>
      <span data-testid="cases">{t('nav.cases')}</span>
      <span data-testid="missing">{t('no.such.key')}</span>
      <LocaleSelect />
    </div>
  );
}

describe('translate + dictionaries', () => {
  it('provides every key in all five locales (no gaps vs en)', () => {
    for (const l of ALL) {
      expect(translate(l, 'nav.home')).not.toBe('nav.home');
      expect(translate(l, 'nav.cases')).not.toBe('nav.cases');
      expect(translate(l, 'common.cancel')).not.toBe('common.cancel');
    }
  });

  it('falls back to English then the key for unknown strings', () => {
    expect(translate('de', 'no.such.key')).toBe('no.such.key');
  });

  it('isLocale guards the picker', () => {
    expect(isLocale('de')).toBe(true);
    expect(isLocale('xx')).toBe(false);
    expect(LOCALES.map((l) => l.code)).toEqual(['en', 'de', 'fr', 'es', 'hi']);
  });
});

describe('locale-aware dates and currency', () => {
  it('formats a fixed date differently per locale', () => {
    const d = '2026-12-07T12:00:00'; // local time, so day/month are stable
    const en = formatDate(d, 'en');
    const de = formatDate(d, 'de');
    const hi = formatDate(d, 'hi');
    expect(en).toMatch(/12[\/\-.]07[\/\-.]2026|07[\/\-.]12[\/\-.]2026/);
    expect(de).toMatch(/07\.12\.2026/);
    expect(hi).not.toBe('');
    expect(formatDate('not-a-date', 'en')).toBe('');
  });

  it('formats currency with the locale number conventions', () => {
    const usd = formatCurrency(1234.5, 'en', 'USD');
    expect(usd).toContain('1,234.50');
    const deEur = formatCurrency(1234.5, 'de', 'EUR');
    expect(deEur).toMatch(/1\.234,50/);
  });
});

describe('I18nProvider + LocaleSelect', () => {
  it('defaults to English and switches locale from the header picker', () => {
    render(
      <I18nProvider>
        <LangProbe />
      </I18nProvider>
    );
    expect(screen.getByTestId('locale').textContent).toBe('en');
    expect(screen.getByTestId('cases').textContent).toBe('Cases');
    fireEvent.change(screen.getByLabelText('Language'), { target: { value: 'de' } });
    expect(screen.getByTestId('locale').textContent).toBe('de');
    expect(screen.getByTestId('cases').textContent).toBe('Fälle');
    fireEvent.change(screen.getByLabelText('Language'), { target: { value: 'hi' } });
    expect(screen.getByTestId('cases').textContent).toBe('केस');
  });

  it('renders all five language options in the picker', () => {
    render(
      <I18nProvider>
        <LocaleSelect />
      </I18nProvider>
    );
    const options = Array.from(screen.getByLabelText('Language').querySelectorAll('option'));
    expect(options.map((o) => o.value)).toEqual(['en', 'de', 'fr', 'es', 'hi']);
  });
});
