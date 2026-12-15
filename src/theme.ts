export type ThemePreference = 'system' | 'light' | 'dark';
export type ResolvedTheme = 'light' | 'dark';

export interface ThemeSnapshot {
  preference: ThemePreference;
  resolved: ResolvedTheme;
}

type ThemeListener = (snapshot: ThemeSnapshot) => void;

const DARK_MEDIA_QUERY = '(prefers-color-scheme: dark)';

let currentPreference: ThemePreference = 'system';
let currentResolved: ResolvedTheme = 'light';
let mediaQueryList: MediaQueryList | null = null;
const listeners = new Set<ThemeListener>();

function getSystemTheme(): ResolvedTheme {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return 'light';
  }
  return window.matchMedia(DARK_MEDIA_QUERY).matches ? 'dark' : 'light';
}

export function resolveTheme(preference: ThemePreference): ResolvedTheme {
  if (preference === 'light' || preference === 'dark') {
    return preference;
  }
  return getSystemTheme();
}

function writeThemeAttribute(resolved: ResolvedTheme): void {
  if (typeof document !== 'undefined' && document.documentElement) {
    document.documentElement.dataset.theme = resolved;
  }
}

function notify(): void {
  const snapshot: ThemeSnapshot = {
    preference: currentPreference,
    resolved: currentResolved,
  };
  for (const listener of listeners) {
    listener(snapshot);
  }
}

const handleSystemThemeChange = (event: MediaQueryListEvent): void => {
  if (currentPreference !== 'system') {
    return;
  }
  const next: ResolvedTheme = event.matches ? 'dark' : 'light';
  if (next !== currentResolved) {
    currentResolved = next;
    writeThemeAttribute(next);
    notify();
  }
};

function detachSystemListener(): void {
  if (mediaQueryList) {
    mediaQueryList.removeEventListener('change', handleSystemThemeChange);
    mediaQueryList = null;
  }
}

function attachSystemListener(): void {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return;
  }
  if (!mediaQueryList) {
    mediaQueryList = window.matchMedia(DARK_MEDIA_QUERY);
    mediaQueryList.addEventListener('change', handleSystemThemeChange);
  }
}

export function applyTheme(preference: ThemePreference): ResolvedTheme {
  currentPreference = preference;

  if (preference === 'system') {
    attachSystemListener();
  } else {
    detachSystemListener();
  }

  const nextResolved = resolveTheme(preference);
  currentResolved = nextResolved;
  writeThemeAttribute(nextResolved);
  notify();
  return nextResolved;
}

export function getThemePreference(): ThemePreference {
  return currentPreference;
}

export function getResolvedTheme(): ResolvedTheme {
  return currentResolved;
}

export function subscribeTheme(listener: ThemeListener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
