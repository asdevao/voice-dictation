import type { I18nKey } from '../../i18n';
import type { IpcError, Settings } from '../../types/ipc';

export type SettingsPatch = Partial<Omit<Settings, 'hotkeys'>>;

export function isIpcError(err: unknown): err is IpcError {
  return (
    typeof err === 'object' &&
    err !== null &&
    'code' in err &&
    typeof (err as { code?: unknown }).code === 'string' &&
    'message' in err &&
    typeof (err as { message?: unknown }).message === 'string'
  );
}

export type SettingsTabId =
  | 'general'
  | 'shortcuts'
  | 'permissions'
  | 'services'
  | 'diagnostics'
  | 'about';

export const SETTINGS_TABS: readonly SettingsTabId[] = [
  'general',
  'shortcuts',
  'permissions',
  'services',
  'diagnostics',
  'about',
] as const;

export function isSettingsTabId(value: string | null | undefined): value is SettingsTabId {
  return (
    value === 'general' ||
    value === 'shortcuts' ||
    value === 'permissions' ||
    value === 'services' ||
    value === 'diagnostics' ||
    value === 'about'
  );
}

export type SaveFeedbackState =
  | { kind: 'idle' }
  | { kind: 'saving'; message?: string }
  | { kind: 'error'; message: string };

const ERROR_CODE_KEY_MAP: Record<string, I18nKey> = {
  invalidHotkey: 'settings.error.invalidHotkey',
  tooManyKeys: 'settings.error.tooManyKeys',
  duplicateBinding: 'settings.error.duplicateBinding',
  duplicateHotkey: 'settings.error.duplicateHotkey',
  reservedHotkey: 'settings.error.reservedHotkey',
  reservedSystemHotkey: 'settings.error.reservedSystemHotkey',
  forbiddenMouseButton: 'settings.error.forbiddenMouseButton',
  noModifierRequired: 'settings.error.noModifierRequired',
  invalidArgument: 'settings.error.invalidArgument',
  invalidSettingsPatch: 'settings.error.invalidSettingsPatch',
  notImplemented: 'settings.error.notImplemented',
};

export function extractErrorCode(err: unknown): string | null {
  if (isIpcError(err)) {
    return err.code;
  }
  if (typeof err === 'string') {
    return err;
  }
  if (err && typeof err === 'object' && 'code' in err && typeof (err as { code?: unknown }).code === 'string') {
    return (err as { code: string }).code;
  }
  return null;
}

export function formatSettingsError(
  err: unknown,
  t: (key: I18nKey, params?: Record<string, string | number>) => string,
): string {
  const code = extractErrorCode(err);
  if (code && code in ERROR_CODE_KEY_MAP) {
    return t(ERROR_CODE_KEY_MAP[code]);
  }
  if (isIpcError(err) && err.message.trim().length > 0) {
    return err.message;
  }
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  return t('settings.error.unknown');
}

export function getParentDirectory(filePath: string): string {
  const normalized = filePath.replace(/[\\/]+$/, '');
  const idx = Math.max(normalized.lastIndexOf('\\'), normalized.lastIndexOf('/'));
  if (idx <= 0) {
    return normalized;
  }
  return normalized.slice(0, idx);
}
