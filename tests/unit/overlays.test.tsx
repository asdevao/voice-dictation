import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '../../src/bridge';
import { createIdleDictationState } from '../../src/bridge/mock';
import {
  AppLogo,
  Badge,
  Button,
  Dialog,
  EmptyState,
  Input,
  KeyCap,
  Select,
  Switch,
  Textarea,
  TitleBar,
  Tooltip,
} from '../../src/components';
import { setLanguage } from '../../src/i18n';
import { applyTheme } from '../../src/theme';
import type { DictationState } from '../../src/types/ipc';
import { Root as LanguagePickerRoot } from '../../src/windows/language-picker/Root';
import { FeedbackBanner } from '../../src/windows/recorder/FeedbackBanner';
import { LiveTranscriptPanel } from '../../src/windows/recorder/LiveTranscriptPanel';
import { RecordingCapsule } from '../../src/windows/recorder/RecordingCapsule';
import { resolvePasteKey } from '../../src/windows/recorder/helpers';
import { ResultCard } from '../../src/windows/recorder/ResultCard';
import { Root as RecorderRoot } from '../../src/windows/recorder/Root';
import { TranslateTargetBar } from '../../src/windows/recorder/TranslateTargetBar';
import { Waveform } from '../../src/windows/recorder/Waveform';
import { Root as ToastNoticeRoot } from '../../src/windows/toast-notice/Root';

function setUrlSearch(search: string): void {
  const next = search ? `/${search.startsWith('?') ? search : `?${search}`}` : '/';
  window.history.replaceState({}, '', next);
}

describe('Shared UI component library', () => {
  beforeEach(() => {
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    setLanguage('zh');
    applyTheme('light');
  });

  it('renders AppLogo with accessible title and decorative mode', () => {
    const { rerender } = render(<AppLogo title="VoiceDictation Logo" variant="accent" size={32} />);
    const svg = screen.getByRole('img', { name: 'VoiceDictation Logo' });
    expect(svg).toHaveAttribute('width', '32');
    expect(svg).toHaveClass('vd-app-logo--accent');

    rerender(<AppLogo size={20} variant="mono" />);
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
  });

  it('supports Button variants, loading state, and click handling', () => {
    const onClick = vi.fn();
    const { rerender } = render(
      <Button variant="primary" size="md" onClick={onClick}>
        保存
      </Button>,
    );

    const btn = screen.getByRole('button', { name: '保存' });
    expect(btn).toHaveClass('vd-btn--primary');
    fireEvent.click(btn);
    expect(onClick).toHaveBeenCalledTimes(1);

    rerender(
      <Button variant="danger" loading onClick={onClick}>
        删除
      </Button>,
    );
    const loadingBtn = screen.getByRole('button', { name: '删除' });
    expect(loadingBtn).toBeDisabled();
    expect(loadingBtn).toHaveAttribute('aria-busy', 'true');
    fireEvent.click(loadingBtn);
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it('toggles Switch with aria-checked, accessible label, and respects disabled', () => {
    const onChange = vi.fn();
    const { rerender } = render(<Switch checked={false} onChange={onChange} label="自动标点" />);

    const sw = screen.getByRole('switch', { name: '自动标点' });
    expect(sw).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(sw);
    expect(onChange).toHaveBeenCalledWith(true);

    rerender(<Switch checked={true} disabled onChange={onChange} label="自动标点" />);
    const disabledSw = screen.getByRole('switch', { name: '自动标点' });
    expect(disabledSw).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(disabledSw);
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it('renders Select options and notifies onChange', () => {
    const onChange = vi.fn();
    render(
      <Select
        ariaLabel="主题"
        value="light"
        onChange={onChange}
        options={[
          { value: 'light', label: '浅色' },
          { value: 'dark', label: '深色' },
        ]}
      />,
    );

    const select = screen.getByRole('combobox', { name: '主题' });
    expect(select).toHaveValue('light');
    fireEvent.change(select, { target: { value: 'dark' } });
    expect(onChange).toHaveBeenCalledWith('dark');
  });

  it('supports Input clearable button, password reveal toggle, and Textarea', () => {
    const onClear = vi.fn();
    const { rerender } = render(
      <Input value="abc" onChange={() => {}} clearable onClear={onClear} placeholder="搜索" />,
    );

    const clearBtn = screen.getByRole('button', { name: '清空输入' });
    fireEvent.click(clearBtn);
    expect(onClear).toHaveBeenCalledTimes(1);

    rerender(
      <Input
        type="password"
        passwordToggle
        value="secret-key"
        onChange={() => {}}
        aria-label="API Key"
        error
      />,
    );
    const pwdInput = screen.getByLabelText('API Key');
    expect(pwdInput).toHaveAttribute('type', 'password');
    expect(pwdInput).toHaveAttribute('aria-invalid', 'true');

    fireEvent.click(screen.getByRole('button', { name: '显示内容' }));
    expect(pwdInput).toHaveAttribute('type', 'text');

    render(<Textarea aria-label="备注" defaultValue="hello" error />);
    expect(screen.getByLabelText('备注')).toHaveAttribute('aria-invalid', 'true');
  });

  it('renders Dialog modal and closes on Escape and backdrop click', () => {
    const onClose = vi.fn();
    render(
      <Dialog open={true} onClose={onClose} title="确认操作" footer={<Button>确定</Button>}>
        <p>对话框内容</p>
      </Dialog>,
    );

    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByText('确认操作')).toBeInTheDocument();
    expect(screen.getByText('对话框内容')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);

    const backdrop = document.querySelector('.vd-dialog__backdrop') as HTMLElement;
    expect(backdrop).not.toBeNull();
    fireEvent.mouseDown(backdrop);
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('shows and hides Tooltip on hover/focus', () => {
    render(
      <Tooltip content="提示文本" delayMs={0}>
        <button type="button">触发器</button>
      </Tooltip>,
    );

    const trigger = screen.getByRole('button', { name: '触发器' });
    fireEvent.focus(trigger);
    expect(screen.getByRole('tooltip')).toHaveTextContent('提示文本');
    fireEvent.blur(trigger);
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument();
  });

  it('renders KeyCap localized in Chinese and English', () => {
    const { rerender } = render(<KeyCap keys={['Ctrl', 'RightAlt']} />);
    expect(screen.getByText('右 Alt')).toBeInTheDocument();
    expect(screen.getByText('Ctrl')).toBeInTheDocument();

    setLanguage('en');
    rerender(<KeyCap keys={['Ctrl', 'RightAlt']} />);
    expect(screen.getByText('Right Alt')).toBeInTheDocument();
  });

  it('renders EmptyState, Badge, and TitleBar with custom close handler', () => {
    const onClose = vi.fn();
    render(
      <>
        <TitleBar title="设置" hideMaximize onClose={onClose} />
        <Badge variant="success" dot>
          正常
        </Badge>
        <EmptyState title="暂无数据" description="开始录音后显示" action={<Button>重试</Button>} />
      </>,
    );

    expect(screen.getByText('设置')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '最大化' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '关闭窗口' }));
    expect(onClose).toHaveBeenCalledTimes(1);

    expect(screen.getByText('正常')).toBeInTheDocument();
    expect(screen.getByText('暂无数据')).toBeInTheDocument();
    expect(screen.getByText('开始录音后显示')).toBeInTheDocument();
  });
});

describe('Recorder overlay subcomponents & integration', () => {
  beforeEach(() => {
    window.localStorage.clear();
    setLanguage('zh');
    applyTheme('light');
    setUrlSearch('?window=recorder');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    setUrlSearch('');
    window.localStorage.clear();
  });

  it('renders 5-bar Waveform with speaking and waiting states', () => {
    const { container, rerender } = render(
      <Waveform level={0.75} voiceActive={true} mode="dictate" />,
    );
    const bars = container.querySelectorAll('.vd-waveform__bar');
    expect(bars).toHaveLength(5);
    expect(screen.getByRole('img', { name: '正在录入语音' })).toHaveAttribute(
      'data-voice-active',
      'true',
    );

    rerender(<Waveform level={0.02} voiceActive={false} mode="translate" />);
    expect(screen.getByRole('img', { name: '等待说话' })).toHaveAttribute(
      'data-voice-active',
      'false',
    );
  });

  it('renders RecordingCapsule dictate & translate modes with 5 bars only, countdown warning, and copy variant', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const noop = () => {};

    const dictateRecordingState: DictationState = {
      ...createIdleDictationState('dictate'),
      phase: 'recording',
      level: 0.6,
      voiceActive: true,
      startedAt: Date.now() - 4_000,
    };

    const { rerender } = render(
      <RecordingCapsule
        state={dictateRecordingState}
        onPointerEnter={noop}
        onPointerLeave={noop}
      />,
    );

    const capsule = screen.getByTestId('recorder-capsule');
    expect(capsule).toHaveAttribute('data-mode', 'dictate');
    expect(capsule).toHaveTextContent('直接说');
    expect(screen.queryByTestId('recorder-stop-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('recorder-cancel-btn')).not.toBeInTheDocument();

    const dictateWarningState: DictationState = {
      ...createIdleDictationState('dictate'),
      phase: 'recording',
      level: 0.6,
      voiceActive: true,
      startedAt: Date.now() - 550_500,
      hints: {
        ...createIdleDictationState('dictate').hints,
        durationWarning: true,
      },
    };

    rerender(
      <RecordingCapsule
        state={dictateWarningState}
        onPointerEnter={noop}
        onPointerLeave={noop}
      />,
    );

    const countdown = screen.getByTestId('recorder-countdown');
    expect(countdown).toHaveTextContent('50');
    expect(countdown).toHaveTextContent('录音即将结束');

    const doneState: DictationState = {
      ...createIdleDictationState('translate'),
      phase: 'done',
      result: { kind: 'translation', text: 'Hello world from voice dictation.' },
    };

    rerender(
      <RecordingCapsule
        state={doneState}
        variant="copy"
        onPointerEnter={noop}
        onPointerLeave={noop}
      />,
    );

    const copyBtn = screen.getByTestId('recorder-result-copy');
    expect(copyBtn).toHaveTextContent('点击复制');

    await act(async () => {
      fireEvent.click(copyBtn);
    });
    expect(writeText).toHaveBeenCalledWith('Hello world from voice dictation.');
    expect(copyBtn).toHaveTextContent('已复制');
  });

  it('renders TranslateTargetBar with 英语 label and opens language picker on click', () => {
    const openPickerSpy = vi.spyOn(bridge, 'openLanguagePicker');
    render(
      <TranslateTargetBar
        targetLanguage="en"
        onPointerEnter={() => {}}
        onPointerLeave={() => {}}
      />,
    );

    const trigger = screen.getByTestId('recorder-language-trigger');
    expect(trigger).toHaveTextContent('英语');
    fireEvent.click(trigger);
    expect(openPickerSpy).toHaveBeenCalledTimes(1);
  });

  it('renders LiveTranscriptPanel with embedded TranslateTargetBar in translate mode', () => {
    render(
      <LiveTranscriptPanel
        mode="translate"
        transcript="今天天气不错"
        translatePreview="The weather is nice today"
        onPointerEnter={() => {}}
        onPointerLeave={() => {}}
      >
        <TranslateTargetBar
          variant="embedded"
          targetLanguage="en"
          onPointerEnter={() => {}}
          onPointerLeave={() => {}}
        />
      </LiveTranscriptPanel>,
    );

    const panel = screen.getByTestId('recorder-live-preview');
    expect(panel).toHaveClass('vd-live-panel--translate');
    expect(screen.getByTestId('recorder-language-trigger')).toHaveTextContent('英语');
  });

  it('renders ResultCard with compact hint, dismiss action, and maps paste fallback keys', () => {
    const onDismiss = vi.fn();
    render(
      <ResultCard
        hint="以下是本次翻译的内容"
        hintTone="warning"
        label="本次处理结果"
        closeLabel="关闭结果"
        tone="translate"
        kind="translation"
        onDismiss={onDismiss}
        onPointerEnter={() => {}}
        onPointerLeave={() => {}}
        testId="recorder-result-card"
        dismissTestId="recorder-result-dismiss"
      >
        <p className="vd-result-card__text" data-testid="recorder-result-text">
          Hello world from voice dictation.
        </p>
      </ResultCard>,
    );

    const card = screen.getByTestId('recorder-result-card');
    expect(card).toHaveAttribute('data-kind', 'translation');
    expect(card).toHaveTextContent('以下是本次翻译的内容');
    expect(screen.getByTestId('recorder-result-text')).toHaveTextContent(
      'Hello world from voice dictation.',
    );

    fireEvent.click(screen.getByTestId('recorder-result-dismiss'));
    expect(onDismiss).toHaveBeenCalledTimes(1);

    expect(resolvePasteKey({ status: 'notInserted', code: 'blockedElevated' })).toBe(
      'recorder.paste.blockedElevated',
    );
    expect(resolvePasteKey({ status: 'clipboardChanged', code: 'clipboardChanged' })).toBe(
      'recorder.paste.clipboardChanged',
    );
  });

  it('renders FeedbackBanner with services shortcut for notConfigured', () => {
    const openSettingsSpy = vi.spyOn(bridge, 'openSettings');
    const onDismiss = vi.fn();
    const idleHints = createIdleDictationState('dictate').hints;

    render(
      <FeedbackBanner
        feedback={{ code: 'notConfigured', level: 'actionRequired', autoHideMs: 0 }}
        hints={idleHints}
        mode="dictate"
        dismissedHints={{}}
        onDismissFeedback={onDismiss}
        onDismissHint={() => {}}
        onPointerEnter={() => {}}
        onPointerLeave={() => {}}
      />,
    );

    const banner = screen.getByTestId('recorder-feedback-banner');
    expect(banner).toHaveTextContent('请先到设置 → 服务配置完成语音服务配置');
    fireEvent.click(screen.getByTestId('recorder-open-services'));
    expect(openSettingsSpy).toHaveBeenCalledWith({ tab: 'services' });

    fireEvent.click(screen.getByTestId('recorder-feedback-dismiss'));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('drives full RecorderRoot recording, reports spec window size, and cancels cleanly on Escape', async () => {
    const resizeSpy = vi.spyOn(bridge, 'resizeRecorder');
    setUrlSearch('?window=recorder&autostart=dictate');
    render(<RecorderRoot />);

    // Accessible h1 matches smoke.spec.ts
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('悬浮录音条');

    await waitFor(() => {
      expect(screen.getByTestId('recorder-capsule')).toBeInTheDocument();
    });

    await waitFor(() => {
      expect(resizeSpy).toHaveBeenCalled();
    });
    const lastSize = resizeSpy.mock.calls[resizeSpy.mock.calls.length - 1]?.[0];
    // R-01: reported size = max(265, content width) + 112 by max(134, content height) + 112.
    expect(lastSize).toEqual({ width: 265 + 112, height: 134 + 112 });

    fireEvent.keyDown(window, { key: 'Escape' });

    await waitFor(() => {
      const capsule = screen.getByTestId('recorder-capsule');
      expect(capsule).toHaveAttribute('data-phase', 'cancelled');
      expect(capsule).toHaveTextContent('已取消');
    });
    expect(screen.queryByTestId('recorder-feedback-banner')).not.toBeInTheDocument();
  });
});

describe('Language Picker overlay window', () => {
  beforeEach(() => {
    window.localStorage.clear();
    setLanguage('zh');
    applyTheme('light');
    setUrlSearch('?window=language-picker');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    setUrlSearch('');
    window.localStorage.clear();
  });

  it('renders 3-column common grid, floating index rail, searches accurately, and closes on Escape or blur', async () => {
    const selectSpy = vi.spyOn(bridge, 'selectTargetLanguage');
    const closeSpy = vi.spyOn(bridge, 'closeLanguagePicker');

    render(<LanguagePickerRoot />);

    // Wait for initial settings load from mock bridge; English shows nativeName + 英语 (R-08 / L-02)
    await waitFor(() => {
      const enOptions = screen.getAllByTestId('language-option-en');
      expect(enOptions[0]).toHaveAttribute('aria-selected', 'true');
      expect(enOptions[0]).toHaveTextContent('English');
      expect(enOptions[0]).toHaveTextContent('英语');
    });

    expect(screen.getByTestId('language-picker-common')).toBeInTheDocument();
    expect(screen.getByTestId('language-picker-rail')).toBeInTheDocument();
    expect(screen.queryByTestId('language-picker-close')).not.toBeInTheDocument();

    // Rail lists only existing groups and updates active state on click
    const railR = screen.getByTestId('language-rail-R');
    fireEvent.click(railR);
    expect(railR).toHaveAttribute('aria-current', 'true');

    const search = screen.getByTestId('language-picker-search');
    fireEvent.change(search, { target: { value: 'Japanese' } });

    expect(screen.getByTestId('language-picker-search-results')).toBeInTheDocument();
    expect(screen.queryByTestId('language-picker-common')).not.toBeInTheDocument();
    expect(screen.queryByTestId('language-picker-rail')).not.toBeInTheDocument();

    const jaOption = screen.getByTestId('language-option-ja');
    expect(jaOption).toHaveTextContent('日本語');
    expect(jaOption).toHaveTextContent('日语');

    fireEvent.click(jaOption);
    expect(selectSpy).toHaveBeenCalledWith({ code: 'ja' });

    await waitFor(() => {
      expect(screen.getByTestId('language-option-ja')).toHaveAttribute('aria-selected', 'true');
    });

    // Empty state on unmatched query
    fireEvent.change(search, { target: { value: 'zzzz-not-a-language' } });
    expect(screen.getByText('没有匹配的语种')).toBeInTheDocument();

    // Window blur closes picker (L-04)
    fireEvent(window, new Event('blur'));
    expect(closeSpy).toHaveBeenCalledTimes(1);

    // Refocus re-arms and Escape closes picker
    fireEvent(window, new Event('focus'));
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(closeSpy).toHaveBeenCalledTimes(2);
  });
});

describe('Toast Notice overlay window', () => {
  beforeEach(() => {
    window.localStorage.clear();
    setLanguage('zh');
    applyTheme('light');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    setUrlSearch('');
    window.localStorage.clear();
  });

  it('renders single-row dark typingHint toast with hotkey pill and dismisses on click', () => {
    const dismissSpy = vi.spyOn(bridge, 'dismissToastNotice');
    setUrlSearch('?window=toast-notice&demo=typingHint');

    const { container } = render(<ToastNoticeRoot />);

    expect(container.querySelector('.vd-window-toast-notice--typing')).toBeInTheDocument();
    const card = screen.getByTestId('toast-typing-hint');
    expect(card).toHaveTextContent('按');
    expect(card).toHaveTextContent('右 Alt');
    expect(card).toHaveTextContent('开始说话');
    expect(card).not.toHaveTextContent('语音输入更快');

    fireEvent.click(screen.getByTestId('toast-dismiss-btn'));
    expect(dismissSpy).toHaveBeenCalledWith({ kind: 'typingHint' });
    expect(screen.queryByTestId('toast-typing-hint')).not.toBeInTheDocument();
  });

  it('renders single-word hotWord toast with dynamic width and circular countdown ring', () => {
    setUrlSearch('?window=toast-notice&demo=hotWord');
    const { container } = render(<ToastNoticeRoot />);

    expect(container.querySelector('.vd-window-toast-notice--hotword')).toBeInTheDocument();
    const card = screen.getByTestId('toast-hotword');
    expect(card).toHaveAttribute('data-variant', 'single');
    expect(card).toHaveStyle({ width: '328px' });
    expect(card).toHaveTextContent('「Tauri」已加入词典');
    expect(screen.getByTestId('toast-countdown-ring')).toBeInTheDocument();
  });

  it('renders multi-word hotWord toast with vertical list, circular countdown ring, hover pause, and per-word undo', () => {
    const undoSpy = vi.spyOn(bridge, 'undoHotWord');
    const dismissSpy = vi.spyOn(bridge, 'dismissToastNotice');
    setUrlSearch('?window=toast-notice&demo=hotWordMulti');

    render(<ToastNoticeRoot />);

    const card = screen.getByTestId('toast-hotword');
    expect(card).toHaveAttribute('data-variant', 'multiple');
    expect(card).toHaveTextContent('已识别 (2个) 词汇，将自动加入到词典');
    expect(card).toHaveAttribute('data-paused', 'false');
    expect(screen.getByTestId('toast-countdown-ring')).toBeInTheDocument();
    expect(screen.queryByTestId('toast-undo-all-btn')).not.toBeInTheDocument();

    fireEvent.mouseEnter(card);
    expect(card).toHaveAttribute('data-paused', 'true');
    fireEvent.mouseLeave(card);
    expect(card).toHaveAttribute('data-paused', 'false');

    // Undo first word transitions to single-word toast
    fireEvent.click(screen.getByTestId('toast-undo-mock-hw-3'));
    expect(undoSpy).toHaveBeenCalledWith({ id: 'mock-hw-3' });
    expect(screen.queryByTestId('toast-undo-mock-hw-3')).not.toBeInTheDocument();
    expect(card).toHaveAttribute('data-variant', 'single');
    expect(card).toHaveTextContent('「TypeScript」已加入词典');
    expect(screen.getByTestId('toast-undo-mock-hw-2')).toBeInTheDocument();

    // Undo remaining word dismisses toast
    fireEvent.click(screen.getByTestId('toast-undo-mock-hw-2'));
    expect(undoSpy).toHaveBeenCalledWith({ id: 'mock-hw-2' });
    expect(dismissSpy).toHaveBeenCalledWith({ kind: 'hotWord' });
    expect(screen.queryByTestId('toast-hotword')).not.toBeInTheDocument();
  });

  it('renders English locale copy cleanly when switched to en', async () => {
    await bridge.updateSettings({ patch: { uiLanguage: 'en' } });
    setUrlSearch('?window=toast-notice&demo=typingHint');

    render(<ToastNoticeRoot />);
    const card = screen.getByTestId('toast-typing-hint');
    await waitFor(() => {
      expect(card).toHaveTextContent('Press');
      expect(card).toHaveTextContent('Right Alt');
      expect(card).toHaveTextContent('to start speaking');
    });
    expect(card.textContent).not.toMatch(/[\u4e00-\u9fa5]/);

    // Restore zh for subsequent tests
    await bridge.updateSettings({ patch: { uiLanguage: 'zh' } });
  });
});
