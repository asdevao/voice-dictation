import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '../../src/bridge';
import { createDefaultSettings, createIdleDictationState } from '../../src/bridge/mock';
import { setLanguage } from '../../src/i18n';
import { applyTheme } from '../../src/theme';
import type {
  DictationState,
  HeatmapDay,
  HistoryDetail,
  HistoryItem,
  HotWord,
  MicTestUpdatePayload,
  Settings,
  UsageOverview,
} from '../../src/types/ipc';
import { Root as MainRoot } from '../../src/windows/main/Root';
import { OnboardingOverlay } from '../../src/windows/main/components/OnboardingOverlay';
import { ShareCardModal } from '../../src/windows/main/components/ShareCardModal';
import {
  ModeBadge,
  ToneBadge,
  type ToneBadgeTone,
} from '../../src/windows/main/components/ToneBadge';
import { DictionaryPage } from '../../src/windows/main/pages/DictionaryPage';
import { HistoryPage } from '../../src/windows/main/pages/HistoryPage';
import { HomePage } from '../../src/windows/main/pages/HomePage';
import { UsagePage } from '../../src/windows/main/pages/UsagePage';

const PROHIBITED_BRAND_PATTERN = /网易|叭哥|有道|Bage|Youdao|NetEase/i;

function setUrlSearch(search: string): void {
  const next = search ? `/${search.startsWith('?') ? search : `?${search}`}` : '/';
  window.history.replaceState({}, '', next);
}

function makeSampleOverview(): UsageOverview {
  return {
    week: {
      asrChars: 1420,
      byMode: { dictate: 980, translate: 440 },
      days: [
        { date: '2026-12-07', chars: 120 },
        { date: '2026-12-08', chars: 260 },
        { date: '2026-12-09', chars: 0 },
        { date: '2026-12-10', chars: 310 },
        { date: '2026-12-11', chars: 180 },
        { date: '2026-12-12', chars: 340 },
        { date: '2026-12-13', chars: 210 },
      ],
    },
    totals: {
      speechDurationMs: 420_000,
      speedImprovementPercent: 185,
      completedCount: 18,
      timeSavedMs: 1_320_000,
      asrChars: 4860,
      averageSpeedCpm: 114,
    },
    streaks: {
      currentDays: 4,
      longestDays: 9,
      activeDays: 14,
    },
  };
}

function makeSampleHistoryItem(overrides: Partial<HistoryItem> = {}): HistoryItem {
  return {
    id: 'hist-1',
    createdAt: Date.now() - 30 * 60_000,
    mode: 'dictate',
    sourceText: '测试原始听写文本',
    resultText: '测试润色后的听写结果。',
    targetLanguage: null,
    contextText: '会议纪要上下文',
    appName: 'Code.exe',
    durationMs: 4500,
    charCount: 11,
    polishApplied: true,
    status: 'success',
    failureCode: null,
    failureRetryable: false,
    hasAudio: true,
    audioSaveFailed: false,
    ...overrides,
  };
}

function makeSampleHistoryDetail(overrides: Partial<HistoryDetail> = {}): HistoryDetail {
  return {
    ...makeSampleHistoryItem(overrides),
    audioPath: 'C:\\MockData\\VoiceDictation\\audio\\hist-1.wav',
    ...overrides,
  };
}

function makeSampleHeatmap(): HeatmapDay[] {
  return [
    { date: '2026-12-01', chars: 0, level: 0 },
    { date: '2026-12-02', chars: 42, level: 1 },
    { date: '2026-12-03', chars: 180, level: 2 },
    { date: '2026-12-04', chars: 360, level: 3 },
  ];
}

function mockClipboardWriteText() {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText },
  });
  return writeText;
}

describe('Main Window Shell (Root)', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    setLanguage('zh');
    applyTheme('light');
    setUrlSearch('?window=main');
    await bridge.updateSettings({
      patch: {
        uiLanguage: 'zh',
        theme: 'light',
        onboardingCompleted: true,
        historyRetention: 'forever',
      },
    });
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    setUrlSearch('');
    window.localStorage.clear();
  });

  it('renders shell with accessible h1, 4 nav items, weekly summary, settings trigger, and zero prohibited brands', async () => {
    const openSettingsSpy = vi.spyOn(bridge, 'openSettings');
    render(<MainRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('page-home')).toBeInTheDocument();
    });

    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('语音听写');
    expect(screen.getByTestId('nav-home')).toBeInTheDocument();
    expect(screen.getByTestId('nav-history')).toBeInTheDocument();
    expect(screen.getByTestId('nav-usage')).toBeInTheDocument();
    expect(screen.getByTestId('nav-dictionary')).toBeInTheDocument();
    expect(screen.getByTestId('sidebar-weekly-card')).toBeInTheDocument();

    // No prohibited brand names or desktop companion/login/VIP/mobile entries
    const bodyText = document.body.textContent ?? '';
    expect(bodyText).not.toMatch(PROHIBITED_BRAND_PATTERN);
    expect(bodyText).not.toMatch(/登录|会员|VIP|桌面宠物|下载手机/i);

    fireEvent.click(screen.getByTestId('sidebar-settings-btn'));
    expect(openSettingsSpy).toHaveBeenCalledWith({ tab: 'general' });
  });

  it('navigates between pages via sidebar, app:navigate event, and ?page query parameter', async () => {
    setUrlSearch('?window=main&page=usage');
    render(<MainRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('page-usage')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('nav-dictionary'));
    await waitFor(() => {
      expect(screen.getByTestId('page-dictionary')).toBeInTheDocument();
    });

    // IPC app:navigate event switches active page
    await act(async () => {
      await bridge.showMainWindow({ page: 'history' });
    });
    await waitFor(() => {
      expect(screen.getByTestId('page-history')).toBeInTheDocument();
    });
  });

  it('hides the main window to the tray through the bridge when the close button is clicked', async () => {
    const hideSpy = vi.spyOn(bridge, 'hideMainWindow');
    setUrlSearch('?window=main');
    render(<MainRoot />);

    fireEvent.click(await screen.findByRole('button', { name: '关闭窗口' }));

    await waitFor(() => {
      expect(hideSpy).toHaveBeenCalledTimes(1);
    });
    const logs = await bridge.listLogs({ limit: 50 });
    expect(logs.some((entry) => entry.message === 'Main window hidden to tray.')).toBe(true);
  });

  it('has no language switch in the sidebar and follows a UI language change that arrives through settings', async () => {
    render(<MainRoot />);

    await waitFor(() => {
      expect(screen.getByTestId('page-home')).toBeInTheDocument();
    });

    // The interface language is chosen in the settings window; the sidebar carries no toggle.
    expect(screen.queryByTestId('sidebar-lang-en')).not.toBeInTheDocument();
    expect(screen.queryByTestId('sidebar-lang-zh')).not.toBeInTheDocument();

    await act(async () => {
      await bridge.updateSettings({ patch: { uiLanguage: 'en' } });
    });

    await waitFor(() => {
      expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('VoiceDictation');
      expect(screen.getByTestId('nav-home')).toHaveTextContent('Home');
      expect(screen.getByTestId('nav-history')).toHaveTextContent('History');
      expect(screen.getByTestId('nav-usage')).toHaveTextContent('Usage');
      expect(screen.getByTestId('nav-dictionary')).toHaveTextContent('Dictionary');
    });

    // Switch back to zh
    await act(async () => {
      await bridge.updateSettings({ patch: { uiLanguage: 'zh' } });
    });
    await waitFor(() => {
      expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('语音听写');
    });
  });

  it('opens onboarding overlay on ?onboarding=1 and via Home Watch demo button', async () => {
    // Without a microphone the first step offers the skip button and explains why.
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([]);
    setUrlSearch('?window=main&onboarding=1');
    render(<MainRoot />);

    const overlay = await screen.findByTestId('onboarding-overlay');
    expect(within(overlay).getByRole('heading', { level: 1 })).toHaveTextContent('麦克风试音');
    expect(within(overlay).getByTestId('onboarding-next-btn')).toBeDisabled();
    expect(within(overlay).getByTestId('onboarding-next-btn')).toHaveTextContent('试音后继续');
    expect(await within(overlay).findByTestId('onboarding-device-error')).toHaveTextContent(
      '未检测到麦克风，请检查连接或系统设置。',
    );

    fireEvent.click(screen.getByTestId('onboarding-skip-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('onboarding-overlay')).not.toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('home-watch-demo-btn'));
    expect(screen.getByTestId('onboarding-overlay')).toBeInTheDocument();
  });
});

describe('HomePage', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('renders the two mode cards as single buttons with their hotkeys, keeps the workbench closed while idle, and shows today records', async () => {
    const todayRecord = makeSampleHistoryItem({
      id: 'today-rec-1',
      resultText: '今天完成的听写内容。',
    });
    const listSpy = vi
      .spyOn(bridge, 'listHistory')
      .mockResolvedValue({ items: [todayRecord], nextCursor: null });
    const startSpy = vi.spyOn(bridge, 'startDictation').mockResolvedValue();
    const openSettingsSpy = vi.spyOn(bridge, 'openSettings').mockResolvedValue();
    const openPickerSpy = vi.spyOn(bridge, 'openLanguagePicker').mockResolvedValue();

    const onReplayOnboarding = vi.fn();
    const onOpenHistory = vi.fn();
    const onDataMutated = vi.fn();
    const onNotify = vi.fn();

    const settings: Settings = {
      ...createDefaultSettings(),
      targetLanguage: 'ja',
    };

    render(
      <HomePage
        settings={settings}
        dictationState={createIdleDictationState()}
        onReplayOnboarding={onReplayOnboarding}
        onOpenHistory={onOpenHistory}
        onDataMutated={onDataMutated}
        onNotify={onNotify}
      />,
    );

    await waitFor(() => {
      expect(listSpy).toHaveBeenCalled();
      expect(screen.getByTestId('today-record-today-rec-1')).toBeInTheDocument();
    });

    // One tap on the card starts the mode and a second tap ends it: each card is one button that
    // holds only the mode name, the description and the hotkey. There is no "edit shortcut" link,
    // no colour strip and no separate full-width start button.
    for (const id of ['home-start-dictate-btn', 'home-start-translate-btn']) {
      const card = screen.getByTestId(id);
      expect(card.tagName).toBe('BUTTON');
      expect(card.querySelectorAll('a, button')).toHaveLength(0);
      expect(card.querySelector('.vd-mode-card__strip')).toBeNull();
    }
    expect(screen.getByTestId('home-start-dictate-btn')).toHaveTextContent('口述');
    expect(screen.getByTestId('home-start-translate-btn')).toHaveTextContent('翻译');
    expect(screen.queryByText('修改快捷键')).not.toBeInTheDocument();
    expect(openSettingsSpy).not.toHaveBeenCalled();

    // The workbench stays closed while idle and the title row offers only the demo button (§3.2.2):
    // the workbench opens by itself for a session started by the hotkey.
    expect(screen.queryByTestId('home-workbench')).not.toBeInTheDocument();
    expect(screen.queryByTestId('home-context-input')).not.toBeInTheDocument();
    expect(screen.queryByTestId('home-change-language-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('home-open-workbench-btn')).not.toBeInTheDocument();
    expect(
      (document.querySelector('.vd-home-intro__actions') as HTMLElement).querySelectorAll('button'),
    ).toHaveLength(1);

    // Click today record navigates to History detail
    const todayCard = screen.getByTestId('today-record-today-rec-1');
    fireEvent.click(todayCard.querySelector('.vd-hrow__main') as HTMLElement);
    expect(onOpenHistory).toHaveBeenCalledWith('today-rec-1');

    // Replay onboarding trigger
    fireEvent.click(screen.getByTestId('home-watch-demo-btn'));
    expect(onReplayOnboarding).toHaveBeenCalledTimes(1);
    expect(startSpy).not.toHaveBeenCalled();
    expect(openPickerSpy).not.toHaveBeenCalled();
  });

  it('starts dictate and translate from their cards, passes the translate context to startDictation, and copies the latest result', async () => {
    const listSpy = vi.spyOn(bridge, 'listHistory').mockResolvedValue({ items: [], nextCursor: null });
    const startSpy = vi.spyOn(bridge, 'startDictation').mockResolvedValue();
    const openPickerSpy = vi.spyOn(bridge, 'openLanguagePicker').mockResolvedValue();
    const writeText = mockClipboardWriteText();

    const settings: Settings = {
      ...createDefaultSettings(),
      targetLanguage: 'ja',
    };
    const doneTranslate: DictationState = {
      ...createIdleDictationState('translate'),
      phase: 'done',
      result: { kind: 'translation', text: '最新生成的翻译结果' },
    };

    render(
      <HomePage
        settings={settings}
        dictationState={doneTranslate}
        onReplayOnboarding={vi.fn()}
        onOpenHistory={vi.fn()}
        onDataMutated={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(listSpy).toHaveBeenCalled();
    });

    // A finished session keeps its workbench open: the target language and the context belong to the translate workbench.
    expect(screen.getByTestId('home-workbench')).toBeInTheDocument();
    expect(screen.getByTestId('home-change-language-btn')).toHaveTextContent('日语');
    fireEvent.click(screen.getByTestId('home-change-language-btn'));
    expect(openPickerSpy).toHaveBeenCalledTimes(1);

    // Context textarea passed to startDictation for the translate mode
    fireEvent.change(screen.getByTestId('home-context-input'), {
      target: { value: '技术评审关键词：WebView2、SQLite' },
    });
    fireEvent.click(screen.getByTestId('home-workbench-record'));
    expect(startSpy).toHaveBeenLastCalledWith({
      mode: 'translate',
      context: '技术评审关键词：WebView2、SQLite',
      source: 'card',
    });

    // Copy latest output
    await act(async () => {
      fireEvent.click(screen.getByTestId('home-copy-latest-btn'));
    });
    expect(writeText).toHaveBeenCalledWith('最新生成的翻译结果');

    // The dictate card starts a dictation; the context is only ever sent for the translate mode.
    fireEvent.click(screen.getByTestId('home-start-dictate-btn'));
    expect(startSpy).toHaveBeenLastCalledWith({
      mode: 'dictate',
      context: undefined,
      source: 'card',
    });

    // The translate card starts the translate mode with the typed context
    fireEvent.click(screen.getByTestId('home-start-translate-btn'));
    expect(startSpy).toHaveBeenLastCalledWith({
      mode: 'translate',
      context: '技术评审关键词：WebView2、SQLite',
      source: 'card',
    });
  });

  it('opens the workbench for a session started by the hotkey, shows the live status in the mode card, and offers stop and cancel', async () => {
    vi.spyOn(bridge, 'listHistory').mockResolvedValue({ items: [], nextCursor: null });
    const stopSpy = vi.spyOn(bridge, 'stopDictation').mockResolvedValue();
    const cancelSpy = vi.spyOn(bridge, 'cancelDictation').mockResolvedValue();
    const startSpy = vi.spyOn(bridge, 'startDictation').mockResolvedValue();

    const recordingState: DictationState = {
      ...createIdleDictationState('translate'),
      phase: 'recording',
      transcript: '正在进行实时语音翻译测试',
      translatePreview: 'Running a live voice translation test',
    };

    render(
      <HomePage
        settings={createDefaultSettings()}
        dictationState={recordingState}
        onReplayOnboarding={vi.fn()}
        onOpenHistory={vi.fn()}
        onDataMutated={vi.fn()}
        onNotify={vi.fn()}
      />,
    );

    // No separate recording bar: the active mode card carries the status and the workbench follows the session.
    expect(screen.queryByTestId('home-live-bar')).not.toBeInTheDocument();
    expect(screen.queryByTestId('home-live-stop-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('home-open-workbench-btn')).not.toBeInTheDocument();
    const activeCard = screen.getByTestId('home-start-translate-btn');
    expect(activeCard).toHaveClass('is-active');
    expect(screen.getByTestId('home-dictation-status')).toHaveTextContent('正在录音');
    expect(activeCard).toHaveAttribute('aria-label', '结束翻译');
    expect(screen.getByTestId('home-start-dictate-btn')).toBeDisabled();

    const transcript = screen.getByTestId('home-transcript-output') as HTMLTextAreaElement;
    expect(transcript.value).toBe('正在进行实时语音翻译测试');
    expect(screen.getByTestId('home-latest-output')).toHaveTextContent(
      'Running a live voice translation test',
    );
    const recordButton = screen.getByTestId('home-workbench-record');
    expect(recordButton).toHaveTextContent('停止录音');

    fireEvent.click(screen.getByTestId('home-live-cancel-btn'));
    expect(cancelSpy).toHaveBeenCalledTimes(1);

    fireEvent.click(recordButton);
    expect(stopSpy).toHaveBeenCalledTimes(1);

    // A second tap on the active mode card ends the session instead of starting a new one.
    fireEvent.click(activeCard);
    expect(stopSpy).toHaveBeenCalledTimes(2);
    expect(startSpy).not.toHaveBeenCalled();
  });

  it('follows the mode of the running session in the workbench after a card click for another mode', async () => {
    vi.spyOn(bridge, 'listHistory').mockResolvedValue({ items: [], nextCursor: null });
    const startSpy = vi.spyOn(bridge, 'startDictation').mockResolvedValue();
    const props = {
      settings: createDefaultSettings(),
      onReplayOnboarding: vi.fn(),
      onOpenHistory: vi.fn(),
      onDataMutated: vi.fn(),
      onNotify: vi.fn(),
    };

    const view = render(<HomePage {...props} dictationState={createIdleDictationState()} />);

    // The last card click was for dictation: its session keeps the workbench collapsed.
    fireEvent.click(screen.getByTestId('home-start-dictate-btn'));
    await waitFor(() => {
      expect(startSpy).toHaveBeenCalledWith(expect.objectContaining({ mode: 'dictate' }));
    });
    const dictateSession: DictationState = {
      ...createIdleDictationState('dictate'),
      sessionId: 'session-dictate',
      phase: 'recording',
      transcript: '通过卡片开始的听写内容',
    };
    view.rerender(<HomePage {...props} dictationState={dictateSession} />);
    expect(screen.getByTestId('home-start-dictate-btn')).toHaveClass('is-active');
    expect(screen.queryByTestId('home-workbench')).not.toBeInTheDocument();

    // A translate session that the hotkey starts afterwards opens the workbench in the translate
    // layout (context field and target language), whatever the last card click was.
    const translateSession: DictationState = {
      ...createIdleDictationState('translate'),
      sessionId: 'session-translate',
      phase: 'recording',
      transcript: '通过快捷键开始的实时翻译',
      translatePreview: 'A live translation started from the hotkey',
    };
    view.rerender(<HomePage {...props} dictationState={translateSession} />);
    expect(screen.getByTestId('home-workbench')).toBeInTheDocument();
    expect(screen.getByTestId('home-start-translate-btn')).toHaveClass('is-active');
    expect(screen.getByTestId('home-start-dictate-btn')).not.toHaveClass('is-active');
    expect(screen.getByTestId('home-change-language-btn')).toBeInTheDocument();
    expect(screen.getByTestId('home-context-input')).toBeInTheDocument();
    expect(screen.getByTestId('home-transcript-output')).toHaveValue('通过快捷键开始的实时翻译');
  });

  it('waits for a retry to finish processing and reports a still-failed record as an error', async () => {
    const failedRecord = makeSampleHistoryItem({
      id: 'today-failed',
      status: 'failed',
      failureCode: 'llmFailed',
      failureRetryable: true,
    });
    const listSpy = vi
      .spyOn(bridge, 'listHistory')
      .mockResolvedValue({ items: [failedRecord], nextCursor: null });
    const retrySpy = vi.spyOn(bridge, 'retryDictation').mockResolvedValue();
    // The backend resolves the retry while the processing phase is still running.
    vi.spyOn(bridge, 'getDictationState').mockResolvedValue({
      ...createIdleDictationState(),
      phase: 'processing',
    });
    const settleListeners: Array<(state: DictationState) => void> = [];
    vi.spyOn(bridge, 'on').mockImplementation(((
      name: string,
      handler: (state: DictationState) => void,
    ) => {
      if (name === 'dictation:state') {
        settleListeners.push(handler);
      }
      return () => {};
    }) as unknown as typeof bridge.on);

    const onNotify = vi.fn();
    const onDataMutated = vi.fn();

    render(
      <HomePage
        settings={createDefaultSettings()}
        dictationState={createIdleDictationState()}
        onReplayOnboarding={vi.fn()}
        onOpenHistory={vi.fn()}
        onDataMutated={onDataMutated}
        onNotify={onNotify}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId('today-record-today-failed')).toBeInTheDocument();
    });

    // Retry: today's records are re-read only after the processing phase settles.
    const callsBeforeRetry = listSpy.mock.calls.length;
    // The retry action sits in the "more" menu of the row.
    fireEvent.click(screen.getByTestId('today-more-today-failed'));
    fireEvent.click(screen.getByTestId('today-retry-today-failed'));
    await waitFor(() => {
      expect(settleListeners.length).toBe(1);
    });
    expect(retrySpy).toHaveBeenCalledWith({ historyId: 'today-failed' });
    expect(listSpy.mock.calls.length).toBe(callsBeforeRetry);
    expect(onNotify).not.toHaveBeenCalled();

    act(() => {
      for (const notify of settleListeners) {
        notify({ ...createIdleDictationState(), phase: 'done' });
      }
    });

    // The record still reads as failed after the retry: reported as an error, not as a success.
    await waitFor(() => {
      expect(onNotify).toHaveBeenCalledWith('error', '重试失败，请检查网络或模型配置');
    });
    expect(onNotify).not.toHaveBeenCalledWith('success', expect.anything());
    expect(onDataMutated).toHaveBeenCalledTimes(1);
  });
});

describe('HistoryPage', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('groups records by date, paginates, opens the record page with the audioSaveFailed notice, retries, saves audio from the row menu, searches and filters by mode', async () => {
    const item1 = makeSampleHistoryItem({
      id: 'h-1',
      mode: 'dictate',
      resultText: '第一条听写记录',
    });
    const item2 = makeSampleHistoryItem({
      id: 'h-2',
      createdAt: Date.now() - 86_400_000,
      mode: 'translate',
      status: 'failed',
      failureCode: 'llmFailed',
      failureRetryable: true,
      resultText: '失败的翻译记录',
      targetLanguage: 'en',
      audioSaveFailed: true,
    });
    const item3 = makeSampleHistoryItem({
      id: 'h-3',
      createdAt: Date.now() - 2 * 86_400_000,
      resultText: '第二页加载的记录',
    });

    const listSpy = vi.spyOn(bridge, 'listHistory').mockImplementation(async (req) => {
      if (req.cursor === '20') {
        return { items: [item3], nextCursor: null };
      }
      const all = [item1, item2];
      const filtered = all.filter(
        (it) =>
          (req.mode === 'all' || it.mode === req.mode) &&
          (!req.query || it.resultText.includes(req.query)),
      );
      return { items: filtered, nextCursor: req.mode === 'all' && !req.query ? '20' : null };
    });

    const retrySpy = vi.spyOn(bridge, 'retryDictation').mockResolvedValue();
    // The record reads as failed until a retry has been requested, then as a success.
    const getSpy = vi.spyOn(bridge, 'getHistory').mockImplementation(async () => {
      const retried = retrySpy.mock.calls.length > 0;
      return makeSampleHistoryDetail({
        ...item2,
        status: retried ? 'success' : 'failed',
        failureCode: retried ? null : 'llmFailed',
        failureRetryable: retried ? false : true,
        resultText: retried ? '重试后生成的译文' : item2.resultText,
        contextText: '产品发布会演讲稿',
        audioSaveFailed: true,
      });
    });
    const saveAudioSpy = vi
      .spyOn(bridge, 'saveHistoryAudio')
      .mockResolvedValue({ path: 'C:\\Exports\\h-1.wav' });

    const onNotify = vi.fn();
    const onDataMutated = vi.fn();

    render(
      <HistoryPage
        settings={createDefaultSettings()}
        initialSelectedId={null}
        onConsumeInitialSelectedId={vi.fn()}
        onSetHistoryRetention={vi.fn().mockResolvedValue(undefined)}
        refreshVersion={0}
        onDataMutated={onDataMutated}
        onNotify={onNotify}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId('history-item-h-1')).toBeInTheDocument();
      expect(screen.getByTestId('history-item-h-2')).toBeInTheDocument();
    });

    // Page structure: one title row (title, segmented filter, search and more buttons), the
    // retention card, then the date groups of the timeline. No subtitle, no always-open search.
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(/^历史$/);
    expect(screen.getByRole('tablist', { name: '历史筛选' })).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: '全部' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByTestId('history-search-input')).not.toBeInTheDocument();
    expect(screen.getByText('保存历史')).toBeInTheDocument();
    expect(screen.getByText('历史记录仅保存在本地')).toBeInTheDocument();
    const groups = screen.getByTestId('history-timeline').querySelectorAll('.vd-history__group');
    expect(groups).toHaveLength(2);
    expect(groups[0].querySelector('h2')).toHaveTextContent('今天');
    expect(groups[1].querySelector('h2')).toHaveTextContent('昨天');

    // Pagination「加载更多」; the older record starts a third group with a M月d日 heading
    fireEvent.click(screen.getByTestId('history-load-more'));
    await waitFor(() => {
      expect(screen.getByTestId('history-item-h-3')).toBeInTheDocument();
    });
    const groupsAfter = screen.getByTestId('history-timeline').querySelectorAll('.vd-history__group');
    expect(groupsAfter).toHaveLength(3);
    expect(groupsAfter[2].querySelector('h2')).toHaveTextContent(/^\d{1,2}月\d{1,2}日$/);

    // Open the record page of the failed item: it carries the audioSaveFailed notice
    fireEvent.click(screen.getByTestId('history-open-h-2'));
    await waitFor(() => {
      expect(getSpy).toHaveBeenCalledWith({ id: 'h-2' });
      const body = screen.getByTestId('history-detail-body');
      expect(body).toHaveTextContent('原文');
      expect(body).toHaveTextContent('产品发布会演讲稿');
      expect(body).toHaveTextContent('该条记录的本地音频文件未能保存成功');
    });
    expect(document.getElementById('history-detail-title')).toHaveTextContent('翻译内容');
    expect(screen.getByTestId('history-detail-close')).toHaveAccessibleName('返回记录列表');
    expect(screen.queryByTestId('history-timeline')).not.toBeInTheDocument();

    // The detail page only offers back and copy: retry lives in the row menu
    expect(screen.queryByTestId('history-retry-h-2')).not.toBeInTheDocument();
    expect(screen.queryByTestId('history-delete-h-2')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('history-detail-close'));
    await waitFor(() => {
      expect(screen.getByTestId('history-item-h-2')).toBeInTheDocument();
    });

    // Retry failed item: the toast reflects the record's real status after the retry
    fireEvent.click(screen.getByTestId('history-more-h-2'));
    fireEvent.click(screen.getByTestId('history-retry-h-2'));
    await waitFor(() => {
      expect(retrySpy).toHaveBeenCalledWith({ historyId: 'h-2' });
      expect(onNotify).toHaveBeenCalledWith('success', '重试已完成');
    });
    fireEvent.click(screen.getByTestId('history-open-h-2'));
    await waitFor(() => {
      expect(screen.getByTestId('history-detail-body')).toHaveTextContent('重试后生成的译文');
    });

    // Back to the list; row actions sit in the row menu instead of being always visible
    fireEvent.click(screen.getByTestId('history-detail-close'));
    await waitFor(() => {
      expect(screen.getByTestId('history-item-h-1')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('history-save-audio-h-1')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('history-more-h-1'));
    fireEvent.click(screen.getByTestId('history-save-audio-h-1'));
    await waitFor(() => {
      expect(saveAudioSpy).toHaveBeenCalledWith({ id: 'h-1' });
      expect(onNotify).toHaveBeenCalledWith('success', '音频已保存至：C:\\Exports\\h-1.wav');
    });

    // Search opens from the toolbar button; a query without matches shows the empty state
    fireEvent.click(screen.getByTestId('history-search-btn'));
    fireEvent.change(screen.getByTestId('history-search-input'), { target: { value: '失败' } });
    await waitFor(() => {
      expect(listSpy).toHaveBeenCalledWith(expect.objectContaining({ query: '失败' }));
    });
    fireEvent.change(screen.getByTestId('history-search-input'), {
      target: { value: '不存在的记录' },
    });
    await waitFor(() => {
      expect(screen.getByText('没有匹配的历史记录')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('history-clear-filters'));
    await waitFor(() => {
      expect(screen.queryByText('没有匹配的历史记录')).not.toBeInTheDocument();
    });

    // Filter mode
    fireEvent.click(screen.getByTestId('history-filter-translate'));
    await waitFor(() => {
      expect(listSpy).toHaveBeenCalledWith(expect.objectContaining({ mode: 'translate' }));
    });
  });

  it('waits for retry processing to settle, keeps every loaded page on refresh, and reports a still-failed retry as an error', async () => {
    const firstPage = Array.from({ length: 20 }, (_, index) =>
      makeSampleHistoryItem({ id: `p1-${index}`, createdAt: Date.now() - index * 60_000 }),
    );
    const failedOnSecondPage = makeSampleHistoryItem({
      id: 'p2-0',
      createdAt: Date.now() - 3_600_000,
      status: 'failed',
      failureCode: 'llmFailed',
      failureRetryable: true,
      resultText: '第二页里失败的记录',
    });
    const settleListeners: Array<(state: DictationState) => void> = [];

    const listSpy = vi.spyOn(bridge, 'listHistory').mockImplementation(async (req) => {
      if (req.cursor === '20') {
        return { items: [failedOnSecondPage], nextCursor: null };
      }
      return { items: firstPage, nextCursor: '20' };
    });
    vi.spyOn(bridge, 'retryDictation').mockResolvedValue();
    // The backend resolves the retry while the processing phase is still running.
    vi.spyOn(bridge, 'getDictationState').mockResolvedValue({
      ...createIdleDictationState(),
      phase: 'processing',
    });
    vi.spyOn(bridge, 'on').mockImplementation(((name: string, handler: (state: DictationState) => void) => {
      if (name === 'dictation:state') {
        settleListeners.push(handler);
      }
      return () => {};
    }) as unknown as typeof bridge.on);
    vi.spyOn(bridge, 'getHistory').mockResolvedValue(
      makeSampleHistoryDetail({ ...failedOnSecondPage }),
    );

    const onNotify = vi.fn();
    const props = {
      settings: createDefaultSettings(),
      initialSelectedId: null,
      onConsumeInitialSelectedId: vi.fn(),
      onSetHistoryRetention: vi.fn().mockResolvedValue(undefined),
      onDataMutated: vi.fn(),
      onNotify,
    };
    const { rerender } = render(<HistoryPage {...props} refreshVersion={0} />);

    await waitFor(() => {
      expect(screen.getByTestId('history-item-p1-0')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('history-load-more'));
    await waitFor(() => {
      expect(screen.getByTestId('history-item-p2-0')).toBeInTheDocument();
    });

    // A refresh requested by the shell (for example a background dictation finished)
    // must not collapse the list back to the first page.
    const callsBeforeRefresh = listSpy.mock.calls.length;
    rerender(<HistoryPage {...props} refreshVersion={1} />);
    await waitFor(() => {
      expect(listSpy.mock.calls.length).toBeGreaterThan(callsBeforeRefresh);
    });
    await waitFor(() => {
      expect(screen.getByTestId('history-item-p1-0')).toBeInTheDocument();
      expect(screen.getByTestId('history-item-p2-0')).toBeInTheDocument();
    });

    // Retry from the row menu: history is re-read only after the processing phase settles.
    const callsBeforeRetry = listSpy.mock.calls.length;
    fireEvent.click(screen.getByTestId('history-more-p2-0'));
    fireEvent.click(screen.getByTestId('history-retry-p2-0'));
    await waitFor(() => {
      expect(settleListeners.length).toBe(1);
    });
    expect(listSpy.mock.calls.length).toBe(callsBeforeRetry);
    expect(onNotify).not.toHaveBeenCalled();

    act(() => {
      for (const notify of settleListeners) {
        notify({ ...createIdleDictationState(), phase: 'done' });
      }
    });

    await waitFor(() => {
      expect(onNotify).toHaveBeenCalledWith('error', '重试失败，请检查网络或模型配置');
    });
    expect(screen.getByTestId('history-item-p2-0')).toBeInTheDocument();
  });

  it('asks for confirmation when shortening retention and applies directly when lengthening', async () => {
    vi.spyOn(bridge, 'listHistory').mockResolvedValue({ items: [], nextCursor: null });
    const onSetHistoryRetention = vi.fn().mockResolvedValue(undefined);
    const onNotify = vi.fn();

    const { rerender } = render(
      <HistoryPage
        settings={{ ...createDefaultSettings(), historyRetention: 'forever' }}
        initialSelectedId={null}
        onConsumeInitialSelectedId={vi.fn()}
        onSetHistoryRetention={onSetHistoryRetention}
        refreshVersion={0}
        onDataMutated={vi.fn()}
        onNotify={onNotify}
      />,
    );

    const select = screen.getByRole('combobox', { name: '历史保留期限' });

    // The options use the original wording
    expect(Array.from((select as HTMLSelectElement).options).map((option) => option.text)).toEqual([
      '永久',
      '1 个月',
      '7 天',
      '24 小时',
      '不保存新记录',
    ]);

    // Shortening forever -> 7 requires confirmation dialog
    fireEvent.change(select, { target: { value: '7' } });
    expect(screen.getByRole('dialog')).toHaveTextContent('确定更改保留期限？');
    expect(screen.getByRole('dialog')).toHaveTextContent('选择「7 天」后');
    expect(onSetHistoryRetention).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('retention-confirm-btn'));
    await waitFor(() => {
      expect(onSetHistoryRetention).toHaveBeenCalledWith('7');
    });

    // Lengthening 7 -> 30 updates immediately without confirmation dialog
    rerender(
      <HistoryPage
        settings={{ ...createDefaultSettings(), historyRetention: '7' }}
        initialSelectedId={null}
        onConsumeInitialSelectedId={vi.fn()}
        onSetHistoryRetention={onSetHistoryRetention}
        refreshVersion={1}
        onDataMutated={vi.fn()}
        onNotify={onNotify}
      />,
    );
    fireEvent.change(screen.getByRole('combobox', { name: '历史保留期限' }), {
      target: { value: '30' },
    });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    await waitFor(() => {
      expect(onSetHistoryRetention).toHaveBeenCalledWith('30');
    });
  });

  it('supports batch select all, export Word, batch delete, and clear history with confirmation', async () => {
    const items = [
      makeSampleHistoryItem({ id: 'b-1', resultText: '批量记录一' }),
      makeSampleHistoryItem({ id: 'b-2', resultText: '批量记录二' }),
    ];
    vi.spyOn(bridge, 'listHistory').mockResolvedValue({ items, nextCursor: null });
    const exportSpy = vi
      .spyOn(bridge, 'exportHistoryDocx')
      .mockResolvedValue({ path: 'C:\\MockExports\\report.docx' });
    const deleteSpy = vi.spyOn(bridge, 'deleteHistory').mockResolvedValue();
    const clearSpy = vi.spyOn(bridge, 'clearHistory').mockResolvedValue();
    const onNotify = vi.fn();

    render(
      <HistoryPage
        settings={createDefaultSettings()}
        initialSelectedId={null}
        onConsumeInitialSelectedId={vi.fn()}
        onSetHistoryRetention={vi.fn().mockResolvedValue(undefined)}
        refreshVersion={0}
        onDataMutated={vi.fn()}
        onNotify={onNotify}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId('history-item-b-1')).toBeInTheDocument();
    });

    // Batch selection is an entry of the page menu; it replaces the toolbar with its own bar
    expect(screen.queryByTestId('history-batch-toggle')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('history-more-btn'));
    fireEvent.click(screen.getByTestId('history-batch-toggle'));
    const bar = screen.getByRole('toolbar', { name: '批量选择' });
    expect(bar).toHaveTextContent('已选 0 项');
    expect(screen.queryByTestId('history-filter-all')).not.toBeInTheDocument();
    expect(screen.queryByTestId('history-more-btn')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('history-select-all'));
    expect(screen.getByTestId('history-batch-bar')).toHaveTextContent('已选 2 项');
    expect(screen.getByTestId('history-export-docx-btn')).toHaveTextContent(/^导出$/);
    expect(screen.getByTestId('history-batch-delete-btn')).toHaveTextContent('删除');

    // Export Word
    fireEvent.click(screen.getByTestId('history-export-docx-btn'));
    await waitFor(() => {
      expect(exportSpy).toHaveBeenCalledWith({ ids: ['b-1', 'b-2'] });
      expect(onNotify).toHaveBeenCalledWith('success', '已导出 Word 文档：C:\\MockExports\\report.docx');
    });

    // Batch delete with confirm dialog
    fireEvent.click(screen.getByTestId('history-batch-delete-btn'));
    expect(screen.getByRole('dialog')).toHaveTextContent('删除选中的 2 条记录？');
    fireEvent.click(screen.getByTestId('history-delete-confirm-btn'));
    await waitFor(() => {
      expect(deleteSpy).toHaveBeenCalledWith({ ids: ['b-1', 'b-2'] });
    });

    // The deletion leaves batch mode; clearing the history is an entry of the page menu
    await waitFor(() => {
      expect(screen.queryByTestId('history-batch-bar')).not.toBeInTheDocument();
      expect(screen.getByTestId('history-more-btn')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('history-more-btn'));
    fireEvent.click(screen.getByTestId('history-clear-btn'));
    expect(screen.getByRole('dialog')).toHaveTextContent('清空历史？');
    fireEvent.click(screen.getByTestId('history-clear-confirm-btn'));
    await waitFor(() => {
      expect(clearSpy).toHaveBeenCalledWith({ mode: 'all' });
    });
  });

  it('selects records in batch mode with Escape leaving it, and deletes one record from its row menu', async () => {
    const items = [
      makeSampleHistoryItem({ id: 's-1', resultText: '单条记录一' }),
      makeSampleHistoryItem({ id: 's-2', resultText: '单条记录二' }),
    ];
    vi.spyOn(bridge, 'listHistory').mockResolvedValue({ items, nextCursor: null });
    const deleteSpy = vi.spyOn(bridge, 'deleteHistory').mockResolvedValue();
    const onNotify = vi.fn();

    render(
      <HistoryPage
        settings={createDefaultSettings()}
        initialSelectedId={null}
        onConsumeInitialSelectedId={vi.fn()}
        onSetHistoryRetention={vi.fn().mockResolvedValue(undefined)}
        refreshVersion={0}
        onDataMutated={vi.fn()}
        onNotify={onNotify}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId('history-item-s-1')).toBeInTheDocument();
    });

    // A single record: delete sits in the row menu and asks for confirmation
    fireEvent.click(screen.getByTestId('history-more-s-1'));
    fireEvent.click(screen.getByTestId('history-delete-s-1'));
    expect(screen.getByRole('dialog')).toHaveTextContent('删除这条记录？');
    fireEvent.click(screen.getByTestId('history-delete-confirm-btn'));
    await waitFor(() => {
      expect(deleteSpy).toHaveBeenCalledWith({ ids: ['s-1'] });
    });

    // Batch mode: clicking a row toggles its checkbox; Escape leaves batch mode
    await waitFor(() => {
      expect(screen.getByTestId('history-more-btn')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('history-more-btn'));
    fireEvent.click(screen.getByTestId('history-batch-toggle'));
    const secondRow = screen.getByTestId('history-item-s-2');
    expect(within(secondRow).getByRole('checkbox', { name: '选择记录' })).not.toBeChecked();
    fireEvent.click(screen.getByTestId('history-checkbox-s-2'));
    expect(screen.getByTestId('history-batch-bar')).toHaveTextContent('已选 1 项');
    fireEvent.click(screen.getByTestId('history-batch-cancel'));
    expect(screen.queryByTestId('history-batch-bar')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('history-more-btn'));
    fireEvent.click(screen.getByTestId('history-batch-toggle'));
    fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('history-batch-bar')).not.toBeInTheDocument();
    });

    // Every row keeps a selection checkbox (revealed on hover): checking it outside batch
    // mode starts batch selection with that row selected.
    expect(screen.getByTestId('history-checkbox-s-2')).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(screen.getByTestId('history-checkbox-s-2'));
    expect(screen.getByTestId('history-batch-bar')).toHaveTextContent('已选 1 项');
    expect(screen.getByTestId('history-checkbox-s-2')).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByTestId('history-export-docx-btn')).not.toBeDisabled();
  });
});

describe('UsagePage & ShareCardModal', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('renders efficiency gauge, core metrics, 4-month heatmap navigation, mode filter, and 4-style share overlay', async () => {
    const overviewSpy = vi
      .spyOn(bridge, 'getUsageOverview')
      .mockResolvedValue(makeSampleOverview());
    const heatmapSpy = vi.spyOn(bridge, 'getUsageHeatmap').mockResolvedValue(makeSampleHeatmap());

    render(<UsagePage refreshVersion={0} onNotify={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByTestId('usage-weekly-card')).toBeInTheDocument();
    });

    expect(screen.getByTestId('usage-metric-sessions')).toHaveTextContent('18');
    expect(screen.getByTestId('usage-metric-chars')).toHaveTextContent('4,860');
    expect(screen.getByTestId('usage-metric-duration')).toHaveTextContent('7min');
    expect(screen.getByTestId('usage-metric-boost')).toHaveTextContent('185%');
    expect(screen.getByTestId('usage-metric-speed')).toHaveTextContent('114');
    expect(screen.getByTestId('usage-metric-longestStreak')).toHaveTextContent('9');

    // Initial 4-month heatmap window fetches 4 months
    await waitFor(() => {
      expect(heatmapSpy).toHaveBeenCalledTimes(4);
    });

    // Mode filter re-queries overview
    fireEvent.click(screen.getByTestId('usage-filter-dictate'));
    await waitFor(() => {
      expect(overviewSpy).toHaveBeenCalledWith({ mode: 'dictate' });
    });

    // Month navigation shifts the 4-month window and fetches only the newly revealed month
    const initialMonths = screen.getByTestId('heatmap-month-label').textContent;
    fireEvent.click(screen.getByTestId('heatmap-prev-month'));
    await waitFor(() => {
      expect(screen.getByTestId('heatmap-month-label').textContent).not.toBe(initialMonths);
      expect(heatmapSpy).toHaveBeenCalledTimes(5);
    });

    // Open Share overlay and cycle through styles
    fireEvent.click(screen.getByTestId('usage-share-btn'));
    const preview = screen.getByTestId('share-card-preview');
    expect(preview).toBeInTheDocument();
    expect(preview).toHaveAttribute('data-style', 'speed');
    expect(preview.textContent).not.toMatch(PROHIBITED_BRAND_PATTERN);

    fireEvent.click(screen.getByTestId('share-card-next'));
    expect(screen.getByTestId('share-card-preview')).toHaveAttribute('data-style', 'streak');

    fireEvent.click(screen.getByTestId('share-card-dot-2'));
    expect(screen.getByTestId('share-card-preview')).toHaveAttribute('data-style', 'companion');
  });

  it('uses singular English forms when active days or longest streak equals 1', async () => {
    setLanguage('en');
    const singleDayOverview = makeSampleOverview();
    singleDayOverview.streaks = { currentDays: 1, longestDays: 1, activeDays: 1 };
    vi.spyOn(bridge, 'getUsageOverview').mockResolvedValue(singleDayOverview);
    const today = new Date();
    const todayKey = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, '0')}-${String(today.getDate()).padStart(2, '0')}`;
    vi.spyOn(bridge, 'getUsageHeatmap').mockImplementation(async ({ month }) =>
      todayKey.startsWith(month) ? [{ date: todayKey, chars: 1, level: 1 }] : [],
    );

    render(<UsagePage refreshVersion={0} onNotify={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByTestId('usage-checkin-days')).toHaveTextContent('1 active day');
    });
    expect(screen.getByTestId('usage-metric-longestStreak')).toHaveTextContent('1 day');
    expect(screen.getByTestId('usage-metric-longestStreak').textContent).not.toContain('1 days');
  });

  it('downloads PNG and falls back to clipboard text copy on ShareCardModal', async () => {
    const writeText = mockClipboardWriteText();
    const onNotify = vi.fn();
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    const toDataURLSpy = vi
      .spyOn(HTMLCanvasElement.prototype, 'toDataURL')
      .mockReturnValue('data:image/png;base64,AAAA');
    const anchorClickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});

    render(
      <ShareCardModal
        open={true}
        onClose={vi.fn()}
        overview={makeSampleOverview()}
        mode="all"
        onNotify={onNotify}
      />,
    );

    fireEvent.click(screen.getByTestId('share-card-download-btn'));
    expect(toDataURLSpy).toHaveBeenCalledWith('image/png');
    expect(anchorClickSpy).toHaveBeenCalledTimes(1);
    expect(onNotify).toHaveBeenCalledWith('success', '图片保存成功');

    await act(async () => {
      fireEvent.click(screen.getByTestId('share-card-copy-btn'));
    });
    expect(writeText).toHaveBeenCalledTimes(1);
    expect(onNotify).toHaveBeenCalledWith('info', '当前环境不支持写入图片剪贴板，已复制统计摘要文本');
  });
});

describe('DictionaryPage', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  function setup(initial: HotWord[] = seedWords()) {
    let words = initial;
    vi.spyOn(bridge, 'listHotWords').mockImplementation(async (req) => {
      const filtered = words.filter((item) => {
        if (req.source === 'manual' && item.source !== 'manual' && item.source !== 'import') {
          return false;
        }
        if (req.source === 'auto' && item.source !== 'auto') {
          return false;
        }
        if (req.query && !item.word.toLowerCase().includes(req.query.toLowerCase())) {
          return false;
        }
        return true;
      });
      return { items: filtered, nextCursor: null };
    });
    const addSpy = vi.spyOn(bridge, 'addHotWords').mockImplementation(async (req) => {
      words = [
        ...req.words.map((word, index) => ({
          id: `w-new-${index}`,
          word,
          source: 'manual' as const,
          createdAt: 4000 + index,
          editable: true,
        })),
        ...words,
      ];
      return { total: req.words.length, added: req.words.length, duplicated: 0, failed: [] };
    });
    const updateSpy = vi.spyOn(bridge, 'updateHotWord').mockImplementation(async (req) => {
      words = words.map((item) => (item.id === req.id ? { ...item, word: req.word } : item));
      return { id: req.id, word: req.word, source: 'manual', createdAt: 3000, editable: true };
    });
    const deleteSpy = vi.spyOn(bridge, 'deleteHotWords').mockImplementation(async (req) => {
      const set = new Set(req.ids);
      words = words.filter((item) => !set.has(item.id));
    });
    const onNotify = vi.fn();
    render(<DictionaryPage onNotify={onNotify} />);
    return { addSpy, updateSpy, deleteSpy, onNotify };
  }

  function seedWords(): HotWord[] {
    return [
      { id: 'w-1', word: 'VoiceDictation', source: 'manual', createdAt: 3000, editable: true },
      { id: 'w-2', word: 'WebView2', source: 'import', createdAt: 2000, editable: true },
      { id: 'w-3', word: 'Tauri', source: 'auto', createdAt: 1000, editable: true },
    ];
  }

  async function openMoreMenu() {
    fireEvent.click(screen.getByTestId('dictionary-more-btn'));
    return screen.getByTestId('dictionary-more-menu');
  }

  it('lists entries as cards without source badges and opens the title info bubble', async () => {
    setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
      expect(screen.getByTestId('dictionary-word-w-3')).toBeInTheDocument();
    });
    // The source is no longer written as a badge under the word.
    expect(screen.queryByTestId('dictionary-source-badge')).not.toBeInTheDocument();
    expect(screen.getByTestId('dictionary-word-w-1')).toHaveTextContent('VoiceDictation');
    // Automatic entries carry the leaf mark, manual and imported ones do not.
    expect(screen.getByTestId('dictionary-word-w-3').querySelector('.vd-dict__leaf')).not.toBeNull();
    expect(screen.getByTestId('dictionary-word-w-1').querySelector('.vd-dict__leaf')).toBeNull();

    // Info bubble: opened by the button next to the title.
    expect(screen.getByTestId('dictionary-info')).not.toHaveClass('is-open');
    fireEvent.click(screen.getByTestId('dictionary-info-btn'));
    expect(screen.getByTestId('dictionary-info')).toHaveClass('is-open');
    expect(screen.getByTestId('dictionary-info-popover')).toHaveTextContent('语音识别会更准确');
    fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-info')).not.toHaveClass('is-open');
    });
  });

  it('filters by source: manual includes imported words, auto shows automatic words only', async () => {
    setup();
    const listSpy = vi.mocked(bridge.listHotWords);
    fireEvent.click(screen.getByTestId('dictionary-filter-manual'));
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-2')).toBeInTheDocument();
      expect(screen.queryByTestId('dictionary-word-w-3')).not.toBeInTheDocument();
    });
    // The manual filter also lists imported words.
    expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    expect(listSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({ source: 'manual', query: '' }),
    );

    fireEvent.click(screen.getByTestId('dictionary-filter-auto'));
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-3')).toBeInTheDocument();
      expect(screen.queryByTestId('dictionary-word-w-2')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('dictionary-filter-auto')).toHaveAttribute('aria-selected', 'true');

    fireEvent.click(screen.getByTestId('dictionary-filter-all'));
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });
  });

  it('adds words in the dialog: Enter or the confirm button turns a line into a token, submit sends the list', async () => {
    const { addSpy } = setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });

    // An empty dialog cannot be submitted; the error is shown under the field.
    fireEvent.click(screen.getByTestId('dictionary-add-btn'));
    expect(screen.getByRole('dialog')).toHaveTextContent('添加新词');
    fireEvent.click(screen.getByTestId('dictionary-add-submit'));
    expect(addSpy).not.toHaveBeenCalled();
    expect(screen.getByRole('alert')).toHaveTextContent('请至少输入一个词条');

    const input = screen.getByTestId('dictionary-add-input');
    fireEvent.change(input, { target: { value: 'SQLite' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-add-input')).toHaveValue('');
    });
    expect(screen.getByRole('dialog')).toHaveTextContent('1 / 100');

    // A repeated word is not added twice.
    fireEvent.change(input, { target: { value: 'SQLite' } });
    fireEvent.click(screen.getByTestId('dictionary-add-confirm'));
    expect(screen.getByRole('dialog')).toHaveTextContent('1 / 100');

    // Text pasted with line breaks becomes one token per line; a token can be removed again.
    fireEvent.paste(input, { clipboardData: { getData: () => 'PostgreSQL\nRedis' } });
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toHaveTextContent('3 / 100');
    });
    fireEvent.click(screen.getByRole('button', { name: '移除 Redis' }));
    expect(screen.getByRole('dialog')).toHaveTextContent('2 / 100');

    fireEvent.click(screen.getByTestId('dictionary-add-submit'));
    await waitFor(() => {
      expect(addSpy).toHaveBeenCalledWith({ words: ['SQLite', 'PostgreSQL'] });
    });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
      expect(screen.getByTestId('dictionary-word-w-new-1')).toHaveTextContent('PostgreSQL');
    });
  });

  it('keeps the keyboard focus in the add-dialog input while the user types', async () => {
    setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('dictionary-add-btn'));
    const input = screen.getByTestId<HTMLInputElement>('dictionary-add-input');
    (screen.getByTestId('dictionary-add-submit') as HTMLElement).focus();
    input.focus();
    fireEvent.change(input, { target: { value: '语' } });
    fireEvent.change(input, { target: { value: '语音' } });
    fireEvent.change(input, { target: { value: '语音听写' } });
    expect(document.activeElement).toBe(input);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toHaveTextContent('1 / 100');
    });
    expect(input).toHaveValue('');
    expect(document.activeElement).toBe(input);
  });

  it('rejects a word longer than 64 characters', async () => {
    const { addSpy } = setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('dictionary-add-btn'));
    fireEvent.change(screen.getByTestId('dictionary-add-input'), {
      target: { value: 'a'.repeat(65) },
    });
    fireEvent.click(screen.getByTestId('dictionary-add-submit'));
    expect(screen.getByRole('alert')).toHaveTextContent('单个词条不能超过 64 个字符');
    expect(addSpy).not.toHaveBeenCalled();
  });

  it('edits a word in the edit dialog and saves with the save button', async () => {
    const { updateSpy, onNotify } = setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('dictionary-edit-w-1'));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('编辑词条');
    const input = screen.getByTestId('dictionary-edit-input');
    expect(input).toHaveValue('VoiceDictation');
    fireEvent.change(input, { target: { value: 'VoiceDictationPro' } });
    fireEvent.click(screen.getByTestId('dictionary-edit-save'));
    await waitFor(() => {
      expect(updateSpy).toHaveBeenCalledWith({ id: 'w-1', word: 'VoiceDictationPro' });
      expect(screen.getByTestId('dictionary-word-w-1')).toHaveTextContent('VoiceDictationPro');
    });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(onNotify).toHaveBeenCalledWith('success', '词条已保存');
  });

  it('deletes one word after a confirmation', async () => {
    const { deleteSpy } = setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-3')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('dictionary-delete-w-3'));
    expect(screen.getByRole('dialog')).toHaveTextContent('删除所选词条？');
    fireEvent.click(screen.getByTestId('dictionary-delete-confirm'));
    await waitFor(() => {
      expect(deleteSpy).toHaveBeenCalledWith({ ids: ['w-3'] });
      expect(screen.queryByTestId('dictionary-word-w-3')).not.toBeInTheDocument();
    });
  });

  it('imports a TXT file from the more menu and shows the per-line summary', async () => {
    const { addSpy } = setup();
    void addSpy;
    const importSpy = vi.spyOn(bridge, 'importHotWordsFile').mockResolvedValue({
      total: 4,
      added: 2,
      duplicated: 1,
      failed: [{ line: 3, word: 'too-long-example', reason: 'wordTooLong' }],
    });
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });

    const menu = await openMoreMenu();
    expect(menu).toHaveTextContent('批量导入');
    expect(menu).toHaveTextContent('批量删除');
    fireEvent.click(screen.getByTestId('dictionary-import-btn'));

    // Drop zone step
    expect(screen.getByRole('dialog')).toHaveTextContent('点这里选 TXT 文件，或直接把它拖进来');
    fireEvent.click(screen.getByTestId('dictionary-import-pick'));
    await waitFor(() => {
      expect(importSpy).toHaveBeenCalledWith({ path: 'hotwords.txt' });
    });
    const summary = await screen.findByTestId('dictionary-import-summary');
    expect(summary).toHaveTextContent('第 3 行');
    expect(summary).toHaveTextContent('超过 64 个字符');
    expect(summary).toHaveTextContent('too-long-example');
    expect(screen.getByRole('dialog')).toHaveTextContent('导入完成');
    fireEvent.click(screen.getByTestId('dictionary-import-close'));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
  });

  it('enters batch mode from the more menu, deletes the selection and leaves with Escape', async () => {
    const { deleteSpy } = setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });
    await openMoreMenu();
    fireEvent.click(screen.getByTestId('dictionary-batch-toggle'));

    const bar = screen.getByTestId('dictionary-batch-bar');
    expect(bar).toHaveTextContent('已选 0 项');
    fireEvent.click(screen.getByTestId('dictionary-checkbox-w-2'));
    fireEvent.click(screen.getByTestId('dictionary-checkbox-w-3'));
    expect(bar).toHaveTextContent('已选 2 项');
    expect(screen.getByTestId('dictionary-checkbox-w-2')).toHaveAttribute('aria-checked', 'true');
    // Row actions are hidden while selecting.
    expect(screen.queryByTestId('dictionary-edit-w-1')).not.toBeInTheDocument();

    // Escape leaves batch mode without deleting.
    fireEvent.keyDown(document, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('dictionary-batch-bar')).not.toBeInTheDocument();
    });
    expect(deleteSpy).not.toHaveBeenCalled();

    // Again, this time through the delete button.
    fireEvent.click(screen.getByTestId('dictionary-checkbox-w-1'));
    expect(screen.getByTestId('dictionary-batch-bar')).toHaveTextContent('已选 1 项');
    fireEvent.click(screen.getByTestId('dictionary-select-all'));
    expect(screen.getByTestId('dictionary-batch-bar')).toHaveTextContent('已选 3 项');
    fireEvent.click(screen.getByTestId('dictionary-batch-delete-btn'));
    expect(screen.getByRole('dialog')).toHaveTextContent('删除所选词条？');
    fireEvent.click(screen.getByTestId('dictionary-delete-confirm'));
    await waitFor(() => {
      expect(deleteSpy).toHaveBeenCalledWith({ ids: ['w-1', 'w-2', 'w-3'] });
    });
    await waitFor(() => {
      expect(screen.queryByTestId('dictionary-batch-bar')).not.toBeInTheDocument();
      expect(screen.getByTestId('dictionary-empty')).toHaveTextContent('还没有添加词条');
    });
  });

  it('searches with a debounce, highlights the match and shows the empty search state', async () => {
    setup();
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });
    // The search box is folded until the magnifier is pressed.
    expect(screen.queryByTestId('dictionary-search-input')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('dictionary-search-btn'));
    const input = screen.getByTestId('dictionary-search-input');
    fireEvent.change(input, { target: { value: 'web' } });
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-2')).toBeInTheDocument();
      expect(screen.queryByTestId('dictionary-word-w-1')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('dictionary-word-w-2').querySelector('mark')).toHaveTextContent('Web');

    // The clear button empties the search.
    fireEvent.click(screen.getByTestId('dictionary-search-clear'));
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-word-w-1')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('dictionary-empty')).not.toBeInTheDocument();

    fireEvent.change(screen.getByTestId('dictionary-search-input'), {
      target: { value: 'zzz' },
    });
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-empty')).toHaveTextContent('没有匹配的词条');
    });
  });

  it('shows the empty state for a dictionary without words and disables batch delete', async () => {
    setup([]);
    await waitFor(() => {
      expect(screen.getByTestId('dictionary-empty')).toHaveTextContent('还没有添加词条');
    });
    await openMoreMenu();
    expect(screen.getByTestId('dictionary-batch-toggle')).toBeDisabled();
    expect(screen.getByTestId('dictionary-import-btn')).toBeEnabled();
  });
});

describe('ToneBadge', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('draws every tone with the same pill and carries the colour only on the tone class', () => {
    const tones: ToneBadgeTone[] = ['neutral', 'info', 'success', 'warning', 'danger'];
    const { container } = render(
      <>
        {tones.map((tone) => (
          <ToneBadge key={tone} tone={tone} data-testid={`tone-${tone}`}>
            {tone}
          </ToneBadge>
        ))}
        <ModeBadge mode="dictate" data-testid="mode-dictate" />
        <ModeBadge mode="translate" data-testid="mode-translate" />
      </>,
    );

    for (const tone of tones) {
      expect(screen.getByTestId(`tone-${tone}`)).toHaveClass(
        'vd-badge',
        'vd-badge--sm',
        'vd-tone-badge',
        `vd-tone-badge--${tone}`,
      );
    }

    // Shape and typography classes are identical for every tone: only colour classes differ
    // (`vd-tone-badge--{tone}` and the shared Badge variant it maps to).
    const colourClass = /^(vd-tone-badge--|vd-badge--(default|info|success|warning|danger)$)/;
    const shapeClasses = Array.from(container.querySelectorAll<HTMLElement>('.vd-tone-badge')).map(
      (element) =>
        Array.from(element.classList)
          .filter((name) => name !== 'vd-tone-badge' && !colourClass.test(name))
          .join(' '),
    );
    expect(new Set(shapeClasses)).toEqual(new Set(['vd-badge vd-badge--sm']));

    expect(screen.getByTestId('mode-dictate')).toHaveClass('vd-tone-badge--neutral');
    expect(screen.getByTestId('mode-dictate')).toHaveTextContent('口述');
    expect(screen.getByTestId('mode-translate')).toHaveClass('vd-tone-badge--info');
    expect(screen.getByTestId('mode-translate')).toHaveTextContent('翻译');

    // The base category is the neutral tone, never the outline-only `default` look on its own.
    expect(
      container.querySelectorAll('.vd-badge--default:not(.vd-tone-badge--neutral)'),
    ).toHaveLength(0);
  });
});

describe('OnboardingOverlay (3-step first-run flow)', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  // Starts the microphone test of step 1 and emits an update with a voice, which is
  // what unlocks the main button of the first step.
  async function passMicTest(deviceId: string) {
    let listener: ((payload: MicTestUpdatePayload) => void) | null = null;
    vi.spyOn(bridge, 'on').mockImplementation((eventName, handler) => {
      if (eventName === 'mic-test:update') {
        listener = handler as (payload: MicTestUpdatePayload) => void;
      }
      return () => {
        listener = null;
      };
    });
    const startMicSpy = vi.spyOn(bridge, 'startMicTest').mockResolvedValue(undefined);
    await waitFor(() => {
      expect(screen.getByTestId('mic-test-start-btn')).toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId('mic-test-start-btn'));
    await waitFor(() => {
      expect(startMicSpy).toHaveBeenCalledWith({ deviceId });
    });
    await waitFor(() => {
      expect(listener).not.toBeNull();
    });
    act(() => {
      listener?.({ state: 'recording', level: 0.7, elapsedMs: 900, hasVoice: true, audioPath: null });
    });
    await waitFor(() => {
      expect(screen.getByTestId('onboarding-next-btn')).toBeEnabled();
    });
  }

  it('completes step 1 mic test, step 2 dictate practice, step 3 translate practice, and persists onboardingCompleted', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([
      { id: 'mic-1', name: 'USB Mic', isDefault: true },
    ]);
    const startSpy = vi.spyOn(bridge, 'startDictation').mockResolvedValue();
    const stopSpy = vi.spyOn(bridge, 'stopDictation').mockResolvedValue();

    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };
    const onUpdateSettings = vi.fn().mockResolvedValue({ ...settings, onboardingCompleted: true });
    const onComplete = vi.fn();

    const { rerender } = render(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={createIdleDictationState('dictate')}
        onUpdateSettings={onUpdateSettings}
        onComplete={onComplete}
      />,
    );

    // Step 1: microphone test. The main button is locked until the test heard a voice.
    expect(screen.getByTestId('onboarding-step-1')).toBeInTheDocument();
    expect(screen.getByTestId('onboarding-next-btn')).toBeDisabled();
    expect(screen.getByTestId('onboarding-next-btn')).toHaveTextContent('试音后继续');
    expect(screen.queryByTestId('onboarding-skip-btn')).not.toBeInTheDocument();
    await passMicTest('mic-1');
    expect(screen.getByTestId('onboarding-next-btn')).toHaveTextContent('继续');

    // Advance to Step 2: dictate practice with the real shortcut
    fireEvent.click(screen.getByTestId('onboarding-next-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('onboarding-step-2')).toBeInTheDocument();
    });
    expect(screen.getByTestId('onboarding-hint')).toHaveTextContent('再按一下结束');
    expect(screen.getByTestId('onboarding-shortcut-btn')).toHaveTextContent('修改快捷键');

    fireEvent.click(screen.getByTestId('onboarding-dictate-btn'));
    expect(startSpy).toHaveBeenCalledWith({ mode: 'dictate', source: 'onboarding' });

    // Simulate active recording then stopping (the session id is assigned when the practice starts)
    rerender(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={{
          ...createIdleDictationState('dictate'),
          sessionId: 'practice-dictate',
          phase: 'recording',
          transcript: '今天下午三点同步一下语音听写。',
        }}
        onUpdateSettings={onUpdateSettings}
        onComplete={onComplete}
      />,
    );
    expect(screen.getByTestId('onboarding-dictate-output')).toHaveTextContent(
      '今天下午三点同步一下语音听写。',
    );
    fireEvent.click(screen.getByTestId('onboarding-dictate-btn'));
    expect(stopSpy).toHaveBeenCalledTimes(1);

    // Advance to Step 3: Live translate practice
    rerender(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={{
          ...createIdleDictationState('dictate'),
          sessionId: 'practice-dictate',
          phase: 'done',
          result: { kind: 'dictation', text: '今天下午三点同步一下语音听写。' },
        }}
        onUpdateSettings={onUpdateSettings}
        onComplete={onComplete}
      />,
    );
    // The finished practice stays in the card as the final text
    expect(screen.getByTestId('onboarding-dictate-output')).toHaveTextContent(
      '今天下午三点同步一下语音听写。',
    );
    fireEvent.click(screen.getByTestId('onboarding-next-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('onboarding-step-3')).toBeInTheDocument();
    });
    expect(screen.getByTestId('onboarding-finish-btn')).toHaveTextContent('完成');

    fireEvent.click(screen.getByTestId('onboarding-translate-btn'));
    expect(startSpy).toHaveBeenCalledWith({ mode: 'translate', source: 'onboarding' });

    // Finish onboarding persists onboardingCompleted: true
    fireEvent.click(screen.getByTestId('onboarding-finish-btn'));
    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ onboardingCompleted: true });
      expect(onComplete).toHaveBeenCalledTimes(1);
    });
  });

  it('persists onboardingCompleted: true when user skips first-run onboarding', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([]);
    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };
    const onUpdateSettings = vi.fn().mockResolvedValue({ ...settings, onboardingCompleted: true });
    const onComplete = vi.fn();

    render(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={createIdleDictationState('dictate')}
        onUpdateSettings={onUpdateSettings}
        onComplete={onComplete}
      />,
    );

    expect(await screen.findByTestId('onboarding-skip-btn')).toHaveTextContent('跳过教程');
    expect(screen.getByTestId('onboarding-next-btn')).toBeDisabled();

    fireEvent.click(screen.getByTestId('onboarding-skip-btn'));
    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ onboardingCompleted: true });
      expect(onComplete).toHaveBeenCalledTimes(1);
    });
  });

  it('does not present a dictation finished before the overlay opened as a practice result', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([
      { id: 'mic-1', name: 'USB Mic', isDefault: true },
    ]);
    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };

    render(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={{
          ...createIdleDictationState('dictate'),
          sessionId: 'earlier-session',
          phase: 'done',
          result: { kind: 'dictation', text: '首页里完成的听写结果' },
        }}
        onUpdateSettings={vi.fn().mockResolvedValue({ ...settings, onboardingCompleted: true })}
        onComplete={vi.fn()}
      />,
    );

    await passMicTest('mic-1');
    fireEvent.click(screen.getByTestId('onboarding-next-btn'));

    // The step switch awaits the stop of any running session, so it lands a tick later.
    const output = await screen.findByTestId('onboarding-dictate-output');
    expect(output).toHaveTextContent('我可以帮你自由说话，将你的语言转化为邮件文档，是你打字速度的4倍。');
    expect(output).not.toHaveTextContent('首页里完成的听写结果');
  });

  it('keeps step 1 locked until the microphone test reports a voice', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([
      { id: 'mic-1', name: 'USB Mic', isDefault: true },
    ]);
    let listener: ((payload: MicTestUpdatePayload) => void) | null = null;
    vi.spyOn(bridge, 'on').mockImplementation((eventName, handler) => {
      if (eventName === 'mic-test:update') {
        listener = handler as (payload: MicTestUpdatePayload) => void;
      }
      return () => {
        listener = null;
      };
    });
    vi.spyOn(bridge, 'startMicTest').mockResolvedValue(undefined);
    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };

    render(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={createIdleDictationState('dictate')}
        onUpdateSettings={vi.fn().mockResolvedValue(settings)}
        onComplete={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId('mic-test-start-btn')).toBeInTheDocument();
    });
    // The system default microphone is selected and named as in the original guide.
    expect(screen.getByLabelText('麦克风')).toHaveValue('mic-1');
    expect(within(screen.getByTestId('onboarding-step-1')).getByText('系统默认（USB Mic）')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('mic-test-start-btn'));
    act(() => {
      listener?.({ state: 'recording', level: 0.2, elapsedMs: 400, hasVoice: false, audioPath: null });
    });
    expect(screen.getByTestId('onboarding-next-btn')).toBeDisabled();

    act(() => {
      listener?.({ state: 'recording', level: 0.7, elapsedMs: 900, hasVoice: true, audioPath: null });
    });
    expect(screen.getByTestId('onboarding-next-btn')).toBeEnabled();
    expect(screen.getByTestId('onboarding-next-btn')).toHaveTextContent('继续');
  });

  it('shows the microphone switch failure and restores the previous choice', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([
      { id: 'mic-1', name: 'USB Mic', isDefault: true },
      { id: 'mic-2', name: 'Headset', isDefault: false },
    ]);
    const onUpdateSettings = vi.fn().mockRejectedValue(new Error('blocked'));
    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };

    render(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={createIdleDictationState('dictate')}
        onUpdateSettings={onUpdateSettings}
        onComplete={vi.fn()}
      />,
    );

    // The saved device is selected once the list has loaded; only then switch to another one.
    // (the select is mounted again together with its list, so it is queried again here)
    await waitFor(() => {
      expect(screen.getByLabelText('麦克风')).toHaveValue('mic-1');
    });
    expect(screen.getByTestId('onboarding-next-btn')).toBeDisabled();
    fireEvent.change(screen.getByLabelText('麦克风'), { target: { value: 'mic-2' } });

    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ inputDeviceId: 'mic-2' });
    });
    expect(await screen.findByTestId('onboarding-device-error')).toHaveTextContent(
      '麦克风切换失败，请重试。',
    );
    expect(screen.getByLabelText('麦克风')).toHaveValue('mic-1');
  });

  it('tells the backend that the guide is on screen, so hotkey starts are practice attempts', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([
      { id: 'mic-1', name: 'USB Mic', isDefault: true },
    ]);
    const activeSpy = vi.spyOn(bridge, 'setOnboardingActive').mockResolvedValue(undefined);
    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };
    const props = {
      settings,
      dictationState: createIdleDictationState('dictate'),
      onUpdateSettings: vi.fn().mockResolvedValue(settings),
      onComplete: vi.fn(),
    };

    const { rerender, unmount } = render(<OnboardingOverlay open={true} {...props} />);
    await waitFor(() => {
      expect(activeSpy).toHaveBeenCalledWith({ active: true });
    });

    // A closed guide (hidden or finished) gives the hotkey its normal meaning back.
    rerender(<OnboardingOverlay open={false} {...props} />);
    await waitFor(() => {
      expect(activeSpy).toHaveBeenLastCalledWith({ active: false });
    });

    rerender(<OnboardingOverlay open={true} {...props} />);
    await waitFor(() => {
      expect(activeSpy).toHaveBeenLastCalledWith({ active: true });
    });
    unmount();
    expect(activeSpy).toHaveBeenLastCalledWith({ active: false });
  });

  it('offers the skip button at step 1 after a microphone test heard no voice', async () => {
    vi.spyOn(bridge, 'listInputDevices').mockResolvedValue([
      { id: 'mic-1', name: 'USB Mic', isDefault: true },
    ]);
    vi.spyOn(bridge, 'setOnboardingActive').mockResolvedValue(undefined);
    let listener: ((payload: MicTestUpdatePayload) => void) | null = null;
    vi.spyOn(bridge, 'on').mockImplementation((eventName, handler) => {
      if (eventName === 'mic-test:update') {
        listener = handler as (payload: MicTestUpdatePayload) => void;
      }
      return () => {
        listener = null;
      };
    });
    vi.spyOn(bridge, 'startMicTest').mockResolvedValue(undefined);
    const settings: Settings = { ...createDefaultSettings(), onboardingCompleted: false };
    const onComplete = vi.fn();

    render(
      <OnboardingOverlay
        open={true}
        settings={settings}
        dictationState={createIdleDictationState('dictate')}
        onUpdateSettings={vi.fn().mockResolvedValue(settings)}
        onComplete={onComplete}
      />,
    );

    // Before a test ran, step 1 has no way around the microphone test.
    await waitFor(() => {
      expect(screen.getByTestId('mic-test-start-btn')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('onboarding-skip-btn')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('mic-test-start-btn'));
    await waitFor(() => {
      expect(listener).not.toBeNull();
    });
    act(() => {
      listener?.({ state: 'noSignal', level: 0.1, elapsedMs: 6000, hasVoice: false, audioPath: null });
    });

    expect(screen.getByTestId('mic-test-no-voice')).toBeInTheDocument();
    expect(screen.getByTestId('onboarding-next-btn')).toBeDisabled();
    expect(screen.getByTestId('onboarding-skip-btn')).toHaveTextContent('跳过教程');
  });
});
