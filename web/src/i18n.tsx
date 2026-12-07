// BL4786: i18n — en, de, fr, es, hi string files, locale-aware dates and
// currency via Intl. Flat, dependency-free; the App consumes this through
// the I18nProvider and the HeaderLangSelect.

export type Locale = 'en' | 'de' | 'fr' | 'es' | 'hi';

export const LOCALES: { code: Locale; label: string }[] = [
  { code: 'en', label: 'English' },
  { code: 'de', label: 'Deutsch' },
  { code: 'fr', label: 'Français' },
  { code: 'es', label: 'Español' },
  { code: 'hi', label: 'हिन्दी' },
];

type Dict = Record<string, string>;

const en: Dict = {
  'nav.home': 'Home',
  'nav.cases': 'Cases',
  'nav.knowledge': 'Knowledge',
  'nav.inbox': 'Inbox',
  'nav.workOrders': 'Work Orders',
  'nav.manufacturing': 'Manufacturing',
  'nav.projects': 'Projects',
  'home.title': 'Home',
  'home.saveLayout': 'Save layout',
  'home.saved': 'Layout saved',
  'home.loading': 'Loading dashboard…',
  'home.empty': 'No KPI tiles yet',
  'cases.search': 'Search cases',
  'cases.new': 'New case',
  'cases.empty': 'No cases found. Create the first case to get started.',
  'common.create': 'Create',
  'common.cancel': 'Cancel',
  'common.retry': 'Retry',
  'common.saving': 'Saving…',
};

const de: Dict = {
  'nav.home': 'Start',
  'nav.cases': 'Fälle',
  'nav.knowledge': 'Wissen',
  'nav.inbox': 'Posteingang',
  'nav.workOrders': 'Arbeitsaufträge',
  'nav.manufacturing': 'Fertigung',
  'nav.projects': 'Projekte',
  'home.title': 'Start',
  'home.saveLayout': 'Layout speichern',
  'home.saved': 'Layout gespeichert',
  'home.loading': 'Dashboard wird geladen…',
  'home.empty': 'Noch keine KPI-Kacheln',
  'cases.search': 'Fälle suchen',
  'cases.new': 'Neuer Fall',
  'cases.empty': 'Keine Fälle gefunden. Legen Sie den ersten Fall an.',
  'common.create': 'Erstellen',
  'common.cancel': 'Abbrechen',
  'common.retry': 'Erneut versuchen',
  'common.saving': 'Speichern…',
};

const fr: Dict = {
  'nav.home': 'Accueil',
  'nav.cases': 'Dossiers',
  'nav.knowledge': 'Base de connaissances',
  'nav.inbox': 'Boîte de réception',
  'nav.workOrders': 'Ordres de travail',
  'nav.manufacturing': 'Fabrication',
  'nav.projects': 'Projets',
  'home.title': 'Accueil',
  'home.saveLayout': 'Enregistrer la disposition',
  'home.saved': 'Disposition enregistrée',
  'home.loading': 'Chargement du tableau de bord…',
  'home.empty': 'Aucune tuile KPI pour le moment',
  'cases.search': 'Rechercher des dossiers',
  'cases.new': 'Nouveau dossier',
  'cases.empty': 'Aucun dossier trouvé. Créez le premier dossier.',
  'common.create': 'Créer',
  'common.cancel': 'Annuler',
  'common.retry': 'Réessayer',
  'common.saving': 'Enregistrement…',
};

const es: Dict = {
  'nav.home': 'Inicio',
  'nav.cases': 'Casos',
  'nav.knowledge': 'Conocimiento',
  'nav.inbox': 'Bandeja de entrada',
  'nav.workOrders': 'Órdenes de trabajo',
  'nav.manufacturing': 'Fabricación',
  'nav.projects': 'Proyectos',
  'home.title': 'Inicio',
  'home.saveLayout': 'Guardar diseño',
  'home.saved': 'Diseño guardado',
  'home.loading': 'Cargando panel…',
  'home.empty': 'Aún no hay mosaicos KPI',
  'cases.search': 'Buscar casos',
  'cases.new': 'Nuevo caso',
  'cases.empty': 'No se encontraron casos. Cree el primer caso.',
  'common.create': 'Crear',
  'common.cancel': 'Cancelar',
  'common.retry': 'Reintentar',
  'common.saving': 'Guardando…',
};

const hi: Dict = {
  'nav.home': 'होम',
  'nav.cases': 'केस',
  'nav.knowledge': 'ज्ञान',
  'nav.inbox': 'इनबॉक्स',
  'nav.workOrders': 'कार्य आदेश',
  'nav.manufacturing': 'विनिर्माण',
  'nav.projects': 'परियोजनाएँ',
  'home.title': 'होम',
  'home.saveLayout': 'लेआउट सहेजें',
  'home.saved': 'लेआउट सहेजा गया',
  'home.loading': 'डैशबोर्ड लोड हो रहा है…',
  'home.empty': 'अभी कोई KPI टाइल नहीं',
  'cases.search': 'केस खोजें',
  'cases.new': 'नया केस',
  'cases.empty': 'कोई केस नहीं मिला। पहला केस बनाएँ।',
  'common.create': 'बनाएँ',
  'common.cancel': 'रद्द करें',
  'common.retry': 'पुनः प्रयास',
  'common.saving': 'सहेज रहा है…',
};

const DICTS: Record<Locale, Dict> = { en, de, fr, es, hi };

export function isLocale(v: string): v is Locale {
  return v in DICTS;
}

/** Translate `key` into `locale`, falling back to English, then the key. */
export function translate(locale: Locale, key: string): string {
  return DICTS[locale][key] ?? en[key] ?? key;
}

/** Locale-aware date, e.g. 07/12/2026 (en-GB style) — deterministic per locale. */
export function formatDate(value: string | Date, locale: Locale): string {
  const d = typeof value === 'string' ? new Date(value) : value;
  if (isNaN(d.getTime())) return '';
  return new Intl.DateTimeFormat(locale, { year: 'numeric', month: '2-digit', day: '2-digit' }).format(d);
}

/** Locale-aware currency in the tenant currency (default USD). */
export function formatCurrency(value: number, locale: Locale, currency = 'USD'): string {
  return new Intl.NumberFormat(locale, { style: 'currency', currency }).format(value);
}

// ---------------------------------------------------------------------------
// React context
// ---------------------------------------------------------------------------

import React from 'react';

interface I18nContextValue {
  locale: Locale;
  setLocale: (l: Locale) => void;
  t: (key: string) => string;
}

export const I18nContext = React.createContext<I18nContextValue>({
  locale: 'en',
  setLocale: () => {},
  t: (key) => translate('en', key),
});

export function I18nProvider({ children, initial = 'en' }: { children: React.ReactNode; initial?: Locale }) {
  const [locale, setLocale] = React.useState<Locale>(initial);
  const t = React.useCallback((key: string) => translate(locale, key), [locale]);
  const value = React.useMemo(() => ({ locale, setLocale, t }), [locale, t]);
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  return React.useContext(I18nContext);
}

/** Language picker rendered in the app header (a real shipped path for i18n). */
export function LocaleSelect() {
  const { locale, setLocale } = useI18n();
  return (
    <select
      aria-label="Language"
      value={locale}
      onChange={(e) => {
        const v = e.target.value;
        if (isLocale(v)) setLocale(v);
      }}
      style={{
        fontFamily: 'inherit',
        fontSize: '0.85rem',
        padding: '4px 6px',
        borderRadius: 4,
        border: '1px solid rgba(127,127,127,0.4)',
        background: 'transparent',
        color: 'inherit',
      }}
    >
      {LOCALES.map((l) => (
        <option key={l.code} value={l.code}>{l.label}</option>
      ))}
    </select>
  );
}
