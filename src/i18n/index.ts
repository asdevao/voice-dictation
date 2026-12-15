import { useMemo, useSyncExternalStore } from 'react';
import { en } from './en';
import { zh, type I18nDictionary, type I18nKey } from './zh';

export type UiLanguage = 'zh' | 'en';
export type I18nParams = Record<string, string | number>;
export type { I18nDictionary, I18nKey };

const dictionaries: Record<UiLanguage, I18nDictionary> = {
  zh,
  en,
};

let currentLanguage: UiLanguage = 'zh';
const listeners = new Set<() => void>();

function syncDocumentLang(lang: UiLanguage): void {
  if (typeof document !== 'undefined' && document.documentElement) {
    document.documentElement.lang = lang === 'zh' ? 'zh-CN' : 'en';
  }
}

export function getLanguage(): UiLanguage {
  return currentLanguage;
}

export function setLanguage(lang: UiLanguage): void {
  if (currentLanguage === lang) {
    syncDocumentLang(lang);
    return;
  }
  currentLanguage = lang;
  syncDocumentLang(lang);
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeLanguage(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function interpolate(template: string, params?: I18nParams): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{\{\s*(\w+)\s*\}\}/g, (match, name: string) => {
    if (Object.prototype.hasOwnProperty.call(params, name)) {
      return String(params[name]);
    }
    return match;
  });
}

export function translate(lang: UiLanguage, key: I18nKey, params?: I18nParams): string {
  const dict = dictionaries[lang];
  return interpolate(dict[key], params);
}

export function t(key: I18nKey, params?: I18nParams): string {
  return translate(currentLanguage, key, params);
}

const HOTKEY_LABELS: Record<UiLanguage, Record<string, string>> = {
  zh: {
    LeftAlt: '左 Alt',
    RightAlt: '右 Alt',
    Alt: 'Alt',
    LeftCtrl: '左 Ctrl',
    RightCtrl: '右 Ctrl',
    Ctrl: 'Ctrl',
    LeftShift: '左 Shift',
    RightShift: '右 Shift',
    Shift: 'Shift',
    Win: 'Win',
    LeftWin: '左 Win',
    RightWin: '右 Win',
    MouseMiddle: '鼠标中键',
    MouseSide1: '鼠标侧键 1',
    MouseSide2: '鼠标侧键 2',
    Space: '空格',
    Tab: 'Tab',
    CapsLock: 'CapsLock',
    Escape: 'Esc',
    Enter: 'Enter',
    Backspace: 'Backspace',
  },
  en: {
    LeftAlt: 'Left Alt',
    RightAlt: 'Right Alt',
    Alt: 'Alt',
    LeftCtrl: 'Left Ctrl',
    RightCtrl: 'Right Ctrl',
    Ctrl: 'Ctrl',
    LeftShift: 'Left Shift',
    RightShift: 'Right Shift',
    Shift: 'Shift',
    Win: 'Win',
    LeftWin: 'Left Win',
    RightWin: 'Right Win',
    MouseMiddle: 'Mouse Middle',
    MouseSide1: 'Mouse Side 1',
    MouseSide2: 'Mouse Side 2',
    Space: 'Space',
    Tab: 'Tab',
    CapsLock: 'CapsLock',
    Escape: 'Esc',
    Enter: 'Enter',
    Backspace: 'Backspace',
  },
};

function formatSingleKey(key: string, lang: UiLanguage): string {
  const mapped = HOTKEY_LABELS[lang][key];
  if (mapped) {
    return mapped;
  }
  const letterMatch = /^Key([A-Z])$/.exec(key);
  if (letterMatch) {
    return letterMatch[1];
  }
  const digitMatch = /^Digit([0-9])$/.exec(key);
  if (digitMatch) {
    return digitMatch[1];
  }
  return key;
}

export function formatHotkey(keys: readonly string[], lang: UiLanguage = currentLanguage): string {
  return keys.map((key) => formatSingleKey(key, lang)).join(' + ');
}

export function useI18n(): {
  lang: UiLanguage;
  t: (key: I18nKey, params?: I18nParams) => string;
  setLanguage: (lang: UiLanguage) => void;
  formatHotkey: (keys: readonly string[]) => string;
} {
  const lang = useSyncExternalStore(subscribeLanguage, getLanguage, getLanguage);

  return useMemo(
    () => ({
      lang,
      t: (key: I18nKey, params?: I18nParams) => translate(lang, key, params),
      setLanguage,
      formatHotkey: (keys: readonly string[]) => formatHotkey(keys, lang),
    }),
    [lang],
  );
}

export { en, zh };
