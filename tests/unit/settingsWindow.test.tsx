import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '../../src/bridge';
import { createDefaultSettings } from '../../src/bridge/mock';
import { setLanguage } from '../../src/i18n';
import { applyTheme } from '../../src/theme';
import type { HotkeyConfig, TestResult } from '../../src/types/ipc';
import {
  DEFAULT_HOTKEYS,
  mapBrowserKeyCode,
  mapBrowserMouseButton,
  normalizeBinding,
  validateHotkeyCandidate,
  validateSingleBinding,
} from '../../src/windows/settings/hotkeyUtils';
import { Root as SettingsRoot } from '../../src/windows/settings/Root';

function setUrlSearch(search: string): void {
  const next = search ? `/${search.startsWith('?') ? search : `?${search}`}` : '/';
  window.history.replaceState({}, '', next);
}

async function resetMockState(): Promise<void> {
  const defaults = createDefaultSettings();
  const { hotkeys, ...rest } = defaults;
  await bridge.updateSettings({ patch: rest });
  await bridge.updateHotkeys({ hotkeys });
}

const ALL_TABS = ['general', 'shortcuts', 'permissions', 'services', 'diagnostics', 'about'];

describe('hotkeyUtils', () => {
  it('normalizes duplicate keys and sorts modifiers ahead of trigger keys', () => {
    expect(normalizeBinding(['A', 'LeftCtrl', 'A', 'LeftShift'])).toEqual([
      'LeftCtrl',
      'LeftShift',
      'A',
    ]);
    expect(normalizeBinding(['RightAlt'])).toEqual(['RightAlt']);
  });

  it('rejects invalid, oversized, forbidden mouse, reserved system, and bare non-modifier bindings', () => {
    expect(validateSingleBinding([])).toEqual({ ok: false, code: 'invalidHotkey' });
    expect(validateSingleBinding(['LeftCtrl', 'LeftShift', 'LeftAlt', 'K'])).toEqual({
      ok: false,
      code: 'tooManyKeys',
    });
    expect(validateSingleBinding(['MouseLeft'])).toEqual({
      ok: false,
      code: 'forbiddenMouseButton',
    });
    expect(validateSingleBinding(['LeftCtrl', 'LeftAlt', 'Delete'])).toEqual({
      ok: false,
      code: 'reservedSystemHotkey',
    });
    expect(validateSingleBinding(['LeftAlt', 'Tab'])).toEqual({
      ok: false,
      code: 'reservedSystemHotkey',
    });
    expect(validateSingleBinding(['LeftAlt', 'F4'])).toEqual({
      ok: false,
      code: 'reservedSystemHotkey',
    });
    expect(validateSingleBinding(['LeftWin', 'L'])).toEqual({
      ok: false,
      code: 'reservedSystemHotkey',
    });
    expect(validateSingleBinding(['A'])).toEqual({ ok: false, code: 'noModifierRequired' });
    expect(validateSingleBinding(['RightAlt'])).toEqual({ ok: true, normalized: ['RightAlt'] });
    expect(validateSingleBinding(['MouseSide1'])).toEqual({
      ok: true,
      normalized: ['MouseSide1'],
    });
    expect(validateSingleBinding(['F9'])).toEqual({ ok: true, normalized: ['F9'] });
    expect(validateSingleBinding(['LeftCtrl', 'Space'])).toEqual({
      ok: true,
      normalized: ['LeftCtrl', 'Space'],
    });
  });

  it('detects duplicate bindings within the same action and across actions', () => {
    const base: HotkeyConfig = {
      dictate: [['RightAlt'], ['LeftCtrl', 'D']],
      translate: [['RightAlt', 'RightShift']],
    };
    expect(validateHotkeyCandidate(base, 'dictate', 1, ['RightAlt'])).toEqual({
      ok: false,
      code: 'duplicateBinding',
    });
    expect(validateHotkeyCandidate(base, 'dictate', 1, ['RightShift', 'RightAlt'])).toEqual({
      ok: false,
      code: 'duplicateHotkey',
      conflictAction: 'translate',
    });
    expect(validateHotkeyCandidate(base, 'translate', 0, ['RightAlt'])).toEqual({
      ok: false,
      code: 'duplicateHotkey',
      conflictAction: 'dictate',
    });
    const ok = validateHotkeyCandidate(base, 'dictate', 1, ['LeftCtrl', 'M']);
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      expect(ok.normalized).toEqual(['LeftCtrl', 'M']);
    }
  });

  it('maps browser keyboard codes and mouse buttons into canonical HotkeyKey names', () => {
    expect(mapBrowserKeyCode('AltRight')).toBe('RightAlt');
    expect(mapBrowserKeyCode('ControlLeft')).toBe('LeftCtrl');
    expect(mapBrowserKeyCode('MetaLeft')).toBe('LeftWin');
    expect(mapBrowserKeyCode('KeyQ')).toBe('Q');
    expect(mapBrowserKeyCode('Digit5')).toBe('5');
    expect(mapBrowserKeyCode('F12')).toBe('F12');
    expect(mapBrowserKeyCode('Space')).toBe('Space');
    expect(mapBrowserMouseButton(1)).toBe('MouseMiddle');
    expect(mapBrowserMouseButton(3)).toBe('MouseSide1');
    expect(mapBrowserMouseButton(4)).toBe('MouseSide2');
    expect(mapBrowserMouseButton(0)).toBeNull();
  });
});

describe('Settings Window', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    await resetMockState();
    setLanguage('zh');
    applyTheme('light');
    setUrlSearch('?window=settings');
  });

  afterEach(async () => {
    cleanup();
    vi.restoreAllMocks();
    window.localStorage.clear();
    await resetMockState();
    setLanguage('zh');
    applyTheme('light');
    setUrlSearch('');
  });

  it('renders shell with all 6 sidebar items, one page title, and switches tabs via sidebar and ?tab= URL', async () => {
    setUrlSearch('?window=settings&tab=about');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-about')).toBeInTheDocument();
    });

    const root = screen.getByRole('main');
    expect(root).toHaveAttribute('data-window', 'settings');

    // The only h1 is the page title of the selected page
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1);
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('关于');

    const expectedLabels: Record<string, string> = {
      general: '常规',
      shortcuts: '快捷键',
      permissions: '权限设置',
      services: '服务配置',
      diagnostics: '诊断',
      about: '关于',
    };
    for (const id of ALL_TABS) {
      const item = screen.getByTestId(`settings-nav-${id}`);
      expect(item).toBeInTheDocument();
      expect(item).toHaveTextContent(expectedLabels[id]);
      expect(item.querySelector('svg')).not.toBeNull();
    }
    expect(screen.getByTestId('settings-nav-about')).toHaveAttribute('aria-current', 'page');

    fireEvent.click(screen.getByTestId('settings-nav-general'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-general')).toBeInTheDocument();
      expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('常规');
      expect(screen.getByTestId('settings-nav-general')).toHaveAttribute('aria-current', 'page');
      expect(screen.getByTestId('settings-nav-about')).not.toHaveAttribute('aria-current');
    });
  });

  it.each(ALL_TABS)('uses the common page layout on the %s tab (title + scroll area, no subtitle)', async (tab) => {
    setUrlSearch(`?window=settings&tab=${tab}`);
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId(`settings-tab-${tab}`)).toBeInTheDocument();
    });

    const page = screen.getByTestId(`settings-tab-${tab}`);
    expect(page).toHaveClass('settings-page');

    const title = page.querySelector('h1.settings-page__title');
    expect(title).not.toBeNull();
    expect(title?.parentElement).toBe(page);
    expect(title).toHaveTextContent(screen.getByTestId(`settings-nav-${tab}`).textContent ?? '');

    const scroll = page.querySelector('.settings-page__scroll');
    expect(scroll).not.toBeNull();
    expect(scroll?.parentElement).toBe(page);

    // Cards live inside the scroll area only
    expect(page.querySelector('h1.settings-page__title')).not.toBeNull();
    expect(scroll?.querySelector('.settings-card')).not.toBeNull();
    expect(
      Array.from(page.children).filter((el) => el.classList.contains('settings-card')),
    ).toHaveLength(0);

    // No grey subtitle under the page title
    expect(page.querySelector('.settings-page__subtitle')).toBeNull();
    expect(page.querySelector('.settings-card__head')).toBeNull();
    expect(page.querySelector('.settings-section-title')).toBeNull();
  });

  it('updates general settings (theme, language, startup dependency, result display)', async () => {
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-general')).toBeInTheDocument();
    });

    // Page layout: one general card holding the「音频」group heading, then the audio card
    const page = screen.getByTestId('settings-tab-general');
    const generalCard = page.querySelector('.settings-card--general');
    expect(generalCard).not.toBeNull();
    expect(
      generalCard?.querySelector('.settings-section-heading h2'),
    ).toHaveTextContent('音频');
    expect(generalCard?.querySelector('.settings-section-heading svg')).not.toBeNull();
    expect(generalCard?.querySelector('[data-testid="audio-devices-refresh-btn"]')).not.toBeNull();
    expect(page.querySelectorAll('.settings-card')).toHaveLength(2);
    expect(generalCard?.nextElementSibling).toHaveClass('settings-card--audio');
    // Plain rows carry a title only (no grey description)
    const polishRow = screen.getByText('智能润色', { selector: 'strong' }).closest('.settings-row');
    expect(polishRow?.querySelector('.settings-row__desc, .settings-row__copy')).toBeNull();

    // Default mock has launchAtLogin=true, hiddenOnLaunch=true
    const launchSwitch = screen.getByRole('switch', { name: '开机自启动' });
    const hiddenSwitch = screen.getByRole('switch', { name: '开机启动时不显示主窗口' });
    expect(launchSwitch).toHaveAttribute('aria-checked', 'true');
    expect(hiddenSwitch).not.toBeDisabled();

    // Turning launchAtLogin off disables hiddenOnLaunch
    fireEvent.click(launchSwitch);
    await waitFor(() => {
      expect(launchSwitch).toHaveAttribute('aria-checked', 'false');
      expect(hiddenSwitch).toBeDisabled();
    });

    // Theme segment: three text-only options inside one radiogroup
    const themeGroup = screen.getByRole('radiogroup', { name: '皮肤主题' });
    expect(themeGroup.querySelectorAll('[role="radio"] svg')).toHaveLength(0);
    expect(screen.getByTestId('theme-option-system')).toHaveTextContent('跟随系统');
    expect(screen.getByTestId('theme-option-light')).toHaveTextContent('浅色');
    expect(screen.getByTestId('theme-option-dark')).toHaveTextContent('深色');

    // Switch theme to dark
    fireEvent.click(screen.getByTestId('theme-option-dark'));
    await waitFor(() => {
      expect(document.documentElement).toHaveAttribute('data-theme', 'dark');
    });

    // Result display: three inline thumbnails with their labels
    const resultGroup = screen.getByRole('radiogroup', { name: '识别结果展示' });
    expect(resultGroup.querySelectorAll('[role="radio"]')).toHaveLength(3);
    expect(screen.getByTestId('result-display-none')).toHaveTextContent('不展示');
    expect(screen.getByTestId('result-display-dictation')).toHaveTextContent('口述结果');
    expect(screen.getByTestId('result-display-translation')).toHaveTextContent('翻译结果');
    // The two selectable kinds show a preview thumbnail, the "none" kind shows no result panel
    expect(
      screen.getByTestId('result-display-dictation').querySelector('.settings-result-panel'),
    ).not.toBeNull();
    expect(
      screen.getByTestId('result-display-translation').querySelector('.settings-result-panel'),
    ).not.toBeNull();
    expect(
      screen.getByTestId('result-display-none').querySelector('.settings-result-option__label'),
    ).toHaveTextContent('不展示');

    fireEvent.click(screen.getByTestId('result-display-dictation'));
    await waitFor(() => {
      expect(screen.getByTestId('result-display-dictation')).toHaveAttribute(
        'aria-checked',
        'true',
      );
    });
    await waitFor(async () => {
      const updated = await bridge.getSettings();
      expect(updated.resultDisplay).toBe('dictation');
    });

    // Switch UI language to English
    const langSelect = screen.getByRole('combobox', { name: '系统语言' });
    fireEvent.change(langSelect, { target: { value: 'en' } });
    await waitFor(() => {
      expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('General');
      expect(screen.getByTestId('settings-nav-general')).toHaveTextContent('General');
      expect(screen.getByTestId('settings-nav-shortcuts')).toHaveTextContent('Hotkeys');
      expect(screen.getByTestId('result-display-none')).toHaveTextContent("Don't show");
      expect(screen.getByTestId('result-display-dictation')).toHaveTextContent('Dictation result');
      expect(screen.getByTestId('result-display-translation')).toHaveTextContent('Translation result');
    });
  });

  it('changes the translation language with the select on the General tab', async () => {
    const openPickerSpy = vi.spyOn(bridge, 'openLanguagePicker').mockResolvedValue();
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('target-language-select')).toBeInTheDocument();
    });

    const select = screen.getByTestId('target-language-select');
    const before = await bridge.getSettings();
    const optionValues = Array.from(select.querySelectorAll('option')).map((o) => (o as HTMLOptionElement).value);
    const next = optionValues.find((value) => value !== before.targetLanguage);
    expect(next).toBeTruthy();

    fireEvent.change(select, { target: { value: next } });
    await waitFor(async () => {
      const updated = await bridge.getSettings();
      expect(updated.targetLanguage).toBe(next);
    });

    // The language is chosen in place; no separate picker window is opened
    expect(openPickerSpy).not.toHaveBeenCalled();
  });

  it('opens the microphone test in place as a dialog from the General tab', async () => {
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('mic-test-open-btn')).toBeInTheDocument();
    });

    const trigger = screen.getByTestId('mic-test-open-btn');
    expect(trigger).toHaveTextContent('试音');
    expect(trigger).toHaveClass('vd-mic-test-trigger');
    expect(screen.queryByTestId('mic-test-start-btn')).not.toBeInTheDocument();

    fireEvent.click(trigger);
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toBeInTheDocument();
      expect(screen.getByTestId('settings-mic-test-panel')).toBeInTheDocument();
    });

    const panel = screen.getByTestId('settings-mic-test-panel');
    expect(panel).toHaveAttribute('data-phase', 'idle');

    // Start interactive mic test
    fireEvent.click(screen.getByTestId('mic-test-start-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('mic-test-stop-btn')).toBeInTheDocument();
      expect(screen.getByTestId('mic-test-volume-bar')).toBeInTheDocument();
    });
    expect(panel).toHaveAttribute('data-phase', 'recording');

    // Stop mic test -> completion state with the playback row
    fireEvent.click(screen.getByTestId('mic-test-stop-btn'));
    await waitFor(() => {
      expect(panel).toHaveAttribute('data-phase', 'done');
    });
    expect(screen.getByTestId('mic-test-player')).toBeInTheDocument();
    expect(screen.queryByTestId('mic-test-stop-btn')).not.toBeInTheDocument();

    // Close the dialog -> still on the General tab
    fireEvent.click(screen.getByTestId('mic-test-close-btn'));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('settings-tab-general')).toBeInTheDocument();
  });

  it('handles shortcut capture via browser mock keyboard fallback, conflict rejection, add/remove', async () => {
    setUrlSearch('?window=settings&tab=shortcuts');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-shortcuts')).toBeInTheDocument();
    });

    // One card with a plain-text hint and two hotkey rows; no reset button
    const page = screen.getByTestId('settings-tab-shortcuts');
    expect(page.querySelectorAll('.settings-card')).toHaveLength(1);
    expect(page.querySelectorAll('.settings-shortcut-row')).toHaveLength(2);
    expect(page.querySelector('p.settings-shortcut-hint')).toHaveTextContent(
      '支持键盘快捷键、鼠标中键或侧键。',
    );
    expect(screen.getByText('语音润色快捷键', { selector: 'strong' })).toBeInTheDocument();
    expect(screen.getByText('翻译快捷键', { selector: 'strong' })).toBeInTheDocument();
    expect(screen.queryByTestId('shortcuts-reset-btn')).not.toBeInTheDocument();

    // Initially 1 binding per action -> remove button disabled
    expect(screen.getByTestId('shortcut-remove-dictate-0')).toBeDisabled();

    // Add a second dictate binding via browser keydown+keyup (LeftCtrl + K)
    fireEvent.click(screen.getByTestId('shortcut-add-dictate'));
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-capture-dictate-add')).toBeInTheDocument();
    });

    act(() => {
      fireEvent.keyDown(window, { code: 'ControlLeft' });
      fireEvent.keyDown(window, { code: 'KeyK' });
      fireEvent.keyUp(window, { code: 'KeyK' });
      fireEvent.keyUp(window, { code: 'ControlLeft' });
    });

    await waitFor(() => {
      expect(screen.queryByTestId('shortcut-capture-dictate-add')).not.toBeInTheDocument();
      expect(screen.getByTestId('shortcut-slot-dictate-1')).toBeInTheDocument();
    });

    // Attempt to bind conflicting translate key (RightAlt + RightShift) onto dictate slot 1
    const slotBtn = screen
      .getByTestId('shortcut-slot-dictate-1')
      .querySelector('button.settings-hotkey-keys');
    expect(slotBtn).not.toBeNull();
    fireEvent.click(slotBtn as HTMLElement);
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-capture-dictate-1')).toBeInTheDocument();
    });

    act(() => {
      fireEvent.keyDown(window, { code: 'AltRight' });
      fireEvent.keyDown(window, { code: 'ShiftRight' });
      fireEvent.keyUp(window, { code: 'ShiftRight' });
      fireEvent.keyUp(window, { code: 'AltRight' });
    });

    await waitFor(() => {
      expect(screen.getByTestId('shortcut-error-dictate')).toHaveTextContent(
        '“翻译”已经在用这个快捷键，请换一个',
      );
    });

    // Removing the extra slot restores the single default binding
    fireEvent.click(screen.getByTestId('shortcut-remove-dictate-1'));
    await waitFor(async () => {
      const updated = await bridge.getSettings();
      expect(updated.hotkeys).toEqual(DEFAULT_HOTKEYS);
    });
    await waitFor(() => {
      expect(screen.queryByTestId('shortcut-slot-dictate-1')).not.toBeInTheDocument();
    });
  });

  it('checks the microphone on the Permissions tab and offers「打开设置」only for problem states', async () => {
    setUrlSearch('?window=settings&tab=permissions');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-permissions')).toBeInTheDocument();
    });

    // Single card with a single microphone row; the embedded mic test is gone
    const page = screen.getByTestId('settings-tab-permissions');
    expect(page.querySelectorAll('.settings-card')).toHaveLength(1);
    expect(page.querySelectorAll('.settings-permission-row')).toHaveLength(1);
    expect(screen.getByText('麦克风', { selector: 'strong' })).toBeInTheDocument();
    expect(screen.queryByTestId('mic-test-start-btn')).not.toBeInTheDocument();

    // Initial checkMicrophone succeeds in mock bridge
    await waitFor(() => {
      expect(screen.getByTestId('mic-check-result')).toHaveTextContent(
        '麦克风可用，已检测到声音。',
      );
    });
    expect(screen.getByTestId('mic-granted')).toHaveTextContent('已开启');
    expect(screen.getByTestId('mic-check-result')).toHaveAttribute('data-state', 'ok');
    // Healthy state: no「打开设置」, only the re-check button
    expect(screen.queryByTestId('open-windows-mic-settings-btn')).not.toBeInTheDocument();
    const recheck = screen.getByTestId('mic-recheck-btn');
    expect(recheck).toHaveTextContent('重新检测');

    // Re-check works
    fireEvent.click(recheck);
    await waitFor(() => {
      expect(screen.getByTestId('mic-check-result')).toHaveTextContent(
        '麦克风可用，已检测到声音。',
      );
      expect(screen.getByTestId('mic-recheck-btn')).not.toBeDisabled();
    });

    // Problem state:「打开设置」appears and opens the Windows microphone settings
    const openSpy = vi.spyOn(bridge, 'openWindowsMicrophoneSettings').mockResolvedValue();
    const problem: TestResult = {
      ok: false,
      code: 'notFound',
      message: 'not found',
      elapsedMs: 0,
    };
    vi.spyOn(bridge, 'checkMicrophone').mockResolvedValue(problem);
    fireEvent.click(screen.getByTestId('mic-recheck-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('mic-check-result')).toHaveTextContent(
        '未找到麦克风，请连接输入设备后重试。',
      );
      expect(screen.getByTestId('mic-check-result')).toHaveAttribute('data-state', 'notFound');
    });
    expect(screen.queryByTestId('mic-granted')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('open-windows-mic-settings-btn'));
    await waitFor(() => {
      expect(openSpy).toHaveBeenCalledTimes(1);
    });
  });

  it('validates, saves, and tests ASR and LLM connections on Services tab', async () => {
    setUrlSearch('?window=settings&tab=services');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-services')).toBeInTheDocument();
    });

    // Enter invalid ASR URL -> validation blocks save
    const asrUrlInput = document.getElementById('asr-url-input') as HTMLInputElement;
    expect(asrUrlInput).not.toBeNull();
    fireEvent.change(asrUrlInput, { target: { value: 'ftp://invalid-endpoint' } });
    fireEvent.click(screen.getByTestId('services-save-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('services-asr-section')).toHaveTextContent('wss://');
    });

    // Fix ASR URL and set LLM Base URL, then save
    fireEvent.change(asrUrlInput, { target: { value: 'wss://asr.example.test/ws' } });
    const llmBaseInput = document.getElementById('llm-baseurl-input') as HTMLInputElement;
    expect(llmBaseInput).not.toBeNull();
    fireEvent.change(llmBaseInput, { target: { value: 'https://llm.example.test/v1' } });
    fireEvent.click(screen.getByTestId('services-save-btn'));

    await waitFor(async () => {
      const updated = await bridge.getSettings();
      expect(updated.asr.url).toBe('wss://asr.example.test/ws');
      expect(updated.llm.baseUrl).toBe('https://llm.example.test/v1');
    });

    // Run ASR & LLM connection tests
    fireEvent.click(screen.getByTestId('test-asr-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('asr-test-result')).toHaveTextContent('120 ms');
    });

    fireEvent.click(screen.getByTestId('test-llm-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('llm-test-result')).toHaveTextContent('185 ms');
    });
  });

  it('loads connection diagnostics, filters/exports/clears logs on Diagnostics tab, and displays About info', async () => {
    setUrlSearch('?window=settings&tab=diagnostics');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-diagnostics')).toBeInTheDocument();
      expect(screen.getByTestId('metric-last-connect')).toHaveTextContent('142 ms');
    });

    // Logs list renders initial seeded logs
    expect(screen.getAllByTestId('log-entry-row').length).toBeGreaterThan(0);

    // Export logs shows exported path
    fireEvent.click(screen.getByTestId('logs-export-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('logs-exported-banner')).toHaveTextContent(
        'VoiceDictation-logs.txt',
      );
    });

    // Clear log view empties list
    fireEvent.click(screen.getByTestId('logs-clear-btn'));
    await waitFor(() => {
      expect(screen.queryAllByTestId('log-entry-row')).toHaveLength(0);
    });

    // Switch to About tab: product card, version, link rows and directories
    fireEvent.click(screen.getByTestId('settings-nav-about'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-about')).toBeInTheDocument();
      expect(screen.getByTestId('about-version-badge')).toHaveTextContent('0.1.0');
      expect(screen.getByTestId('about-data-dir')).toHaveTextContent('VoiceDictation');
      expect(screen.getByTestId('about-log-dir')).toHaveTextContent('logs');
    });
    expect(screen.getByTestId('about-product-card').querySelector('svg')).not.toBeNull();
    expect(screen.getByTestId('about-product-card').querySelector('h2')).not.toBeNull();
    expect(screen.getAllByTestId('about-privacy-link')[0].querySelector('svg')).not.toBeNull();

    // Privacy notes expand in place
    expect(screen.queryByTestId('about-privacy-detail')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('about-privacy-link'));
    await waitFor(() => {
      expect(screen.getByTestId('about-privacy-detail')).toBeInTheDocument();
    });
  });

  it('jumps to requested tab via settings:select-tab event and displays localized error banner on save failure', async () => {
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-general')).toBeInTheDocument();
    });

    // Bridge openSettings emits settings:select-tab in mock mode
    await act(async () => {
      await bridge.openSettings({ tab: 'services' });
    });

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-services')).toBeInTheDocument();
    });

    // Switch back to general and simulate a backend validation failure on updateSettings
    fireEvent.click(screen.getByTestId('settings-nav-general'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-general')).toBeInTheDocument();
    });

    const spy = vi
      .spyOn(bridge, 'updateSettings')
      .mockRejectedValueOnce({ code: 'invalidArgument', message: 'Invalid setting' });

    fireEvent.click(screen.getByTestId('theme-option-dark'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-save-feedback')).toHaveTextContent('参数格式不正确');
    });
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it('shows the conflicting action name in shortcut conflict hints for both Chinese and English', async () => {
    setUrlSearch('?window=settings&tab=shortcuts');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('settings-tab-shortcuts')).toBeInTheDocument();
    });

    // Chinese: binding dictate's default hotkey (RightAlt) onto translate shows "语音润色"
    fireEvent.click(screen.getByTestId('shortcut-add-translate'));
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-capture-translate-add')).toBeInTheDocument();
    });

    act(() => {
      fireEvent.keyDown(window, { code: 'AltRight' });
      fireEvent.keyUp(window, { code: 'AltRight' });
    });

    await waitFor(() => {
      expect(screen.getByTestId('shortcut-error-translate')).toHaveTextContent(
        '“语音润色”已经在用这个快捷键，请换一个',
      );
    });

    // Switch to English and check both conflict directions and updated titles
    act(() => {
      setLanguage('en');
    });

    await waitFor(() => {
      expect(screen.getByText('Voice polish hotkey', { selector: 'strong' })).toBeInTheDocument();
      expect(screen.getByText('Translate hotkey', { selector: 'strong' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('shortcut-add-dictate'));
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-capture-dictate-add')).toBeInTheDocument();
    });
    act(() => {
      fireEvent.keyDown(window, { code: 'AltRight' });
      fireEvent.keyDown(window, { code: 'ShiftRight' });
      fireEvent.keyUp(window, { code: 'ShiftRight' });
      fireEvent.keyUp(window, { code: 'AltRight' });
    });
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-error-dictate')).toHaveTextContent(
        'Translate already uses this shortcut. Pick a different one.',
      );
    });

    fireEvent.click(screen.getByTestId('shortcut-add-translate'));
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-capture-translate-add')).toBeInTheDocument();
    });
    act(() => {
      fireEvent.keyDown(window, { code: 'AltRight' });
      fireEvent.keyUp(window, { code: 'AltRight' });
    });
    await waitFor(() => {
      expect(screen.getByTestId('shortcut-error-translate')).toHaveTextContent(
        'Voice polish already uses this shortcut. Pick a different one.',
      );
    });
  });

  it('sends a test system notification on Diagnostics tab with disabled loading state and result feedback', async () => {
    setUrlSearch('?window=settings&tab=diagnostics');
    render(<SettingsRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('diagnostics-notification-card')).toBeInTheDocument();
    });

    expect(screen.getByTestId('diagnostics-notification-card')).toHaveTextContent('系统通知');
    expect(screen.getByTestId('diagnostics-notification-card')).toHaveTextContent(
      '发送一条“系统默认麦克风已切换”系统通知，用来检查通知样式和“打开设置”按钮。',
    );

    let resolvePreview!: () => void;
    const previewSpy = vi
      .spyOn(bridge, 'previewMicrophoneSwitchNotification')
      .mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            resolvePreview = resolve;
          }),
      );

    const button = screen.getByTestId('diagnostics-test-notification-btn');
    expect(button).toHaveTextContent('发送测试通知');
    expect(button).not.toBeDisabled();

    fireEvent.click(button);

    await waitFor(() => {
      expect(previewSpy).toHaveBeenCalledTimes(1);
      expect(button).toBeDisabled();
    });

    await act(async () => {
      resolvePreview();
    });

    await waitFor(() => {
      expect(button).not.toBeDisabled();
      expect(screen.getByTestId('diagnostics-notification-result')).toHaveTextContent(
        '测试通知已发送',
      );
    });

    // Failure path displays error badge and details and re-enables the button
    previewSpy.mockRejectedValueOnce({
      code: 'internal',
      message: 'Notification service unavailable',
    });

    fireEvent.click(button);

    await waitFor(() => {
      expect(previewSpy).toHaveBeenCalledTimes(2);
      expect(button).not.toBeDisabled();
      expect(screen.getByTestId('diagnostics-notification-result')).toHaveTextContent('发送失败');
      expect(screen.getByTestId('diagnostics-notification-result')).toHaveTextContent(
        'Notification service unavailable',
      );
    });
  });
});
