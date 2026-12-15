export type WindowName =
  | 'main'
  | 'settings'
  | 'recorder'
  | 'language-picker'
  | 'toast-notice';

const VALID_WINDOWS = new Set<WindowName>([
  'main',
  'settings',
  'recorder',
  'language-picker',
  'toast-notice',
]);

export function resolveWindowName(search: string): WindowName {
  const params = new URLSearchParams(search);
  const raw = params.get('window');
  if (raw && VALID_WINDOWS.has(raw as WindowName)) {
    return raw as WindowName;
  }
  return 'main';
}
