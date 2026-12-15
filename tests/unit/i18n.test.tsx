import { act, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { en, formatHotkey, getLanguage, setLanguage, t, useI18n, zh } from '../../src/i18n';
import {
  enCommon,
  enLanguagePicker,
  enMain,
  enRecorder,
  enSettings,
  enToastNotice,
} from '../../src/i18n/en';
import {
  zhCommon,
  zhLanguagePicker,
  zhMain,
  zhRecorder,
  zhSettings,
  zhToastNotice,
} from '../../src/i18n/zh';

function I18nProbe() {
  const { lang, t: translate, formatHotkey: fmt } = useI18n();
  return (
    <div>
      <span data-testid="lang">{lang}</span>
      <span data-testid="app-name">{translate('appName')}</span>
      <span data-testid="hotkey">{fmt(['RightAlt', 'RightShift'])}</span>
    </div>
  );
}

describe('i18n engine', () => {
  afterEach(() => {
    setLanguage('zh');
  });

  it('keeps zh and en key sets strictly identical at runtime with no cross-module collisions', () => {
    const zhKeys = Object.keys(zh).sort();
    const enKeys = Object.keys(en).sort();
    expect(enKeys).toEqual(zhKeys);

    const zhModules = [zhCommon, zhMain, zhSettings, zhRecorder, zhLanguagePicker, zhToastNotice];
    const enModules = [enCommon, enMain, enSettings, enRecorder, enLanguagePicker, enToastNotice];

    const seen = new Set<string>();
    for (const mod of zhModules) {
      for (const key of Object.keys(mod)) {
        expect(seen.has(key)).toBe(false);
        seen.add(key);
      }
    }
    expect(seen.size).toBe(zhKeys.length);

    zhModules.forEach((zhMod, idx) => {
      expect(Object.keys(enModules[idx]).sort()).toEqual(Object.keys(zhMod).sort());
    });
  });

  it('interpolates {{name}} placeholders and preserves unknown placeholders', () => {
    setLanguage('zh');
    expect(t('toastNotice.typingHint', { hotkey: '右 Alt' })).toBe(
      '可以试试直接按 右 Alt 语音输入',
    );
    expect(t('common.errorBoundary.details', { message: 'Boom' })).toBe('错误信息：Boom');

    setLanguage('en');
    expect(t('toastNotice.typingHint', { hotkey: 'Right Alt' })).toBe(
      'Try pressing Right Alt for voice input',
    );
    expect(t('toastNotice.hotWordAdded', {})).toBe('Auto-added hot words: {{words}}');
  });

  it('formats hotkeys accurately in both Chinese and English', () => {
    setLanguage('zh');
    expect(formatHotkey(['LeftAlt', 'KeyA'])).toBe('左 Alt + A');
    expect(formatHotkey(['RightAlt', 'RightShift'])).toBe('右 Alt + 右 Shift');
    expect(formatHotkey(['LeftCtrl', 'Digit5'])).toBe('左 Ctrl + 5');
    expect(formatHotkey(['RightCtrl', 'LeftShift', 'F12'])).toBe('右 Ctrl + 左 Shift + F12');
    expect(formatHotkey(['Win', 'MouseMiddle'])).toBe('Win + 鼠标中键');
    expect(formatHotkey(['MouseSide1'])).toBe('鼠标侧键 1');
    expect(formatHotkey(['MouseSide2'])).toBe('鼠标侧键 2');

    setLanguage('en');
    expect(formatHotkey(['LeftAlt', 'KeyA'])).toBe('Left Alt + A');
    expect(formatHotkey(['RightAlt', 'RightShift'])).toBe('Right Alt + Right Shift');
    expect(formatHotkey(['LeftCtrl', 'Digit5'])).toBe('Left Ctrl + 5');
    expect(formatHotkey(['RightCtrl', 'LeftShift', 'F12'])).toBe('Right Ctrl + Left Shift + F12');
    expect(formatHotkey(['Win', 'MouseMiddle'])).toBe('Win + Mouse Middle');
    expect(formatHotkey(['MouseSide1'])).toBe('Mouse Side 1');
    expect(formatHotkey(['MouseSide2'])).toBe('Mouse Side 2');
  });

  it('updates getLanguage, document lang attribute, and re-renders useI18n subscribers', () => {
    render(<I18nProbe />);
    expect(getLanguage()).toBe('zh');
    expect(screen.getByTestId('app-name')).toHaveTextContent('语音听写');
    expect(screen.getByTestId('hotkey')).toHaveTextContent('右 Alt + 右 Shift');

    act(() => {
      setLanguage('en');
    });

    expect(getLanguage()).toBe('en');
    expect(document.documentElement.lang).toBe('en');
    expect(screen.getByTestId('lang')).toHaveTextContent('en');
    expect(screen.getByTestId('app-name')).toHaveTextContent('VoiceDictation');
    expect(screen.getByTestId('hotkey')).toHaveTextContent('Right Alt + Right Shift');
  });
});
