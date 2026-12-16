import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '../../src/bridge';
import {
  Dialog,
  KeyCap,
  MicTestPanel,
  Select,
  Switch,
  WindowControls,
  type SelectOption,
} from '../../src/components';
import { setLanguage } from '../../src/i18n';
import { enCommon } from '../../src/i18n/en/common';
import { zhCommon } from '../../src/i18n/zh/common';
import { computePlaybackGain } from '../../src/components/micTestPlayback';
import type { MicTestUpdatePayload } from '../../src/types/ipc';

const PROHIBITED_BRAND_PATTERN = /网易|叭哥|有道|Bage|Youdao|NetEase/i;

type MicListener = (payload: MicTestUpdatePayload) => void;

interface MockSourceNode {
  buffer: AudioBuffer | null;
  onended: (() => void) | null;
  connect: ReturnType<typeof vi.fn>;
  disconnect: ReturnType<typeof vi.fn>;
  start: ReturnType<typeof vi.fn>;
  stop: ReturnType<typeof vi.fn>;
}

interface MockGainNode {
  gain: { value: number };
  connect: ReturnType<typeof vi.fn>;
  disconnect: ReturnType<typeof vi.fn>;
}

interface MockAudioContextHandle {
  instances: Array<{
    state: AudioContextState;
    currentTime: number;
    destination: object;
    decodeAudioData: ReturnType<typeof vi.fn>;
    createBufferSource: ReturnType<typeof vi.fn>;
    createGain: ReturnType<typeof vi.fn>;
    resume: ReturnType<typeof vi.fn>;
    close: ReturnType<typeof vi.fn>;
  }>;
  sources: MockSourceNode[];
  gainNodes: MockGainNode[];
  restore: () => void;
}

function installMockAudioContext(duration = 3.2, peak = 0.5): MockAudioContextHandle {
  const original = window.AudioContext;
  const instances: MockAudioContextHandle['instances'] = [];
  const sources: MockSourceNode[] = [];
  const gainNodes: MockGainNode[] = [];

  class FakeAudioContext {
    state: AudioContextState = 'running';
    currentTime = 0;
    destination = {};

    decodeAudioData = vi.fn(
      async () =>
        ({
          duration,
          numberOfChannels: 1,
          getChannelData: () => new Float32Array([peak, -peak]),
        }) as unknown as AudioBuffer,
    );
    resume = vi.fn(async () => {
      this.state = 'running';
    });
    close = vi.fn(async () => {
      this.state = 'closed';
    });
    createBufferSource = vi.fn(() => {
      const node: MockSourceNode = {
        buffer: null,
        onended: null,
        connect: vi.fn(),
        disconnect: vi.fn(),
        start: vi.fn(),
        stop: vi.fn(),
      };
      sources.push(node);
      return node;
    });
    createGain = vi.fn(() => {
      const node: MockGainNode = {
        gain: { value: 1 },
        connect: vi.fn(),
        disconnect: vi.fn(),
      };
      gainNodes.push(node);
      return node;
    });

    constructor() {
      instances.push(this);
    }
  }

  Object.defineProperty(window, 'AudioContext', {
    configurable: true,
    writable: true,
    value: FakeAudioContext,
  });

  return {
    instances,
    sources,
    gainNodes,
    restore: () => {
      if (original === undefined) {
        Reflect.deleteProperty(window, 'AudioContext');
      } else {
        Object.defineProperty(window, 'AudioContext', {
          configurable: true,
          writable: true,
          value: original,
        });
      }
    },
  };
}

describe('Shared foundation components (lane F4)', () => {
  beforeEach(() => {
    setLanguage('zh');
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  describe('i18n common dictionaries', () => {
    it('keeps zh and en common key sets identical and clean of prohibited brand terms', () => {
      const zhKeys = Object.keys(zhCommon).sort();
      const enKeys = Object.keys(enCommon).sort();
      expect(enKeys).toEqual(zhKeys);

      for (const value of [...Object.values(zhCommon), ...Object.values(enCommon)]) {
        expect(value).not.toMatch(PROHIBITED_BRAND_PATTERN);
      }
    });
  });

  describe('WindowControls', () => {
    it('renders minimize, maximize, and close buttons for main variant with drag region', () => {
      const onMinimize = vi.fn();
      const onMaximize = vi.fn();
      const onClose = vi.fn();

      render(
        <WindowControls
          variant="main"
          onMinimize={onMinimize}
          onMaximize={onMaximize}
          onClose={onClose}
        />,
      );

      const container = screen.getByTestId('window-controls');
      expect(container).toHaveAttribute('data-tauri-drag-region');
      expect(container).toHaveAttribute('data-variant', 'main');

      const minBtn = screen.getByRole('button', { name: '最小化' });
      const maxBtn = screen.getByRole('button', { name: '最大化' });
      const closeBtn = screen.getByRole('button', { name: '关闭窗口' });

      expect(minBtn).toHaveAttribute('tabindex', '-1');
      expect(maxBtn).toHaveAttribute('tabindex', '-1');
      expect(closeBtn).toHaveAttribute('tabindex', '-1');

      fireEvent.click(minBtn);
      expect(onMinimize).toHaveBeenCalledTimes(1);

      fireEvent.click(maxBtn);
      expect(onMaximize).toHaveBeenCalledTimes(1);
      expect(screen.getByRole('button', { name: '还原窗口' })).toHaveAttribute(
        'data-maximized',
        'true',
      );
      expect(document.documentElement.classList.contains('windowsMainWindowMaximized')).toBe(true);

      // Double-click on drag strip toggles maximize in browser mode
      fireEvent.doubleClick(screen.getByTestId('window-controls-drag'));
      expect(onMaximize).toHaveBeenCalledTimes(2);
      expect(document.documentElement.classList.contains('windowsMainWindowMaximized')).toBe(false);

      fireEvent.click(closeBtn);
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it('renders only minimize and close buttons for settings variant and localizes labels to en', () => {
      setLanguage('en');
      const onClose = vi.fn();

      render(<WindowControls variant="settings" onClose={onClose} />);

      expect(screen.getByRole('button', { name: 'Minimize' })).toBeInTheDocument();
      expect(screen.queryByTestId('window-control-maximize')).not.toBeInTheDocument();
      const closeBtn = screen.getByRole('button', { name: 'Close window' });
      fireEvent.click(closeBtn);
      expect(onClose).toHaveBeenCalledTimes(1);
    });
  });

  describe('Select', () => {
    const options: SelectOption<string>[] = [
      { value: 'auto', label: '跟随系统' },
      { value: 'light', label: '浅色' },
      { value: 'dark', label: '深色' },
    ];

    it('renders a native select with customizable selectedcontent button and emits onChange', () => {
      const handleChange = vi.fn();
      const { container } = render(
        <Select
          options={options}
          value="auto"
          onChange={handleChange}
          ariaLabel="界面主题"
          variant="settings"
          data-testid="theme-select"
        />,
      );

      const select = screen.getByTestId('theme-select');
      expect(select.tagName).toBe('SELECT');
      expect(select).toHaveValue('auto');
      expect(container.querySelector('selectedcontent')).not.toBeNull();

      fireEvent.change(select, { target: { value: 'dark' } });
      expect(handleChange).toHaveBeenCalledWith('dark');
    });

    it('supports disabled and placeholder props', () => {
      render(
        <Select
          options={options}
          value=""
          onChange={vi.fn()}
          placeholder="请选择"
          disabled
          data-testid="disabled-select"
        />,
      );

      const select = screen.getByTestId('disabled-select');
      expect(select).toBeDisabled();
      expect(screen.getByRole('option', { name: '请选择' })).toBeDisabled();
    });

    it('re-mounts the selectedcontent holder when the selected label changes', () => {
      // Chromium keeps the old text inside <selectedcontent> when only the
      // option labels change (for example after a UI language switch), so the
      // element that holds it has to be mounted again.
      const { rerender } = render(
        <Select options={options} value="auto" onChange={vi.fn()} data-testid="relabel-select" />,
      );
      const holder = screen
        .getByTestId('relabel-select')
        .querySelector('.vd-select__trigger-btn');

      rerender(
        <Select options={options} value="auto" onChange={vi.fn()} data-testid="relabel-select" />,
      );
      expect(
        screen.getByTestId('relabel-select').querySelector('.vd-select__trigger-btn'),
      ).toBe(holder);

      rerender(
        <Select
          options={[
            { value: 'auto', label: 'System' },
            { value: 'light', label: 'Light' },
            { value: 'dark', label: 'Dark' },
          ]}
          value="auto"
          onChange={vi.fn()}
          data-testid="relabel-select"
        />,
      );
      expect(
        screen.getByTestId('relabel-select').querySelector('.vd-select__trigger-btn'),
      ).not.toBe(holder);
    });
  });

  describe('Dialog', () => {
    it('keeps the focus in an inner input while the parent re-renders with a new onClose function', () => {
      function Host() {
        const [text, setText] = useState('');
        return (
          <Dialog open onClose={() => undefined} title="Add word">
            <input
              aria-label="word"
              value={text}
              onChange={(event) => setText(event.target.value)}
            />
          </Dialog>
        );
      }

      render(<Host />);
      const input = screen.getByLabelText('word');
      act(() => {
        input.focus();
      });
      expect(document.activeElement).toBe(input);

      fireEvent.change(input, { target: { value: 'a' } });
      fireEvent.change(input, { target: { value: 'ab' } });
      expect(input).toHaveValue('ab');
      expect(document.activeElement).toBe(input);
    });
  });

  describe('Switch', () => {
    it('renders accessible switch with data-checked and toggles unless disabled', () => {
      const onChange = vi.fn();
      const { rerender } = render(
        <Switch checked={false} onChange={onChange} label="自动复制" data-testid="copy-switch" />,
      );

      const sw = screen.getByTestId('copy-switch');
      expect(sw).toHaveAttribute('role', 'switch');
      expect(sw).toHaveAttribute('aria-checked', 'false');
      expect(sw).toHaveAttribute('data-checked', 'false');

      fireEvent.click(sw);
      expect(onChange).toHaveBeenCalledWith(true);

      rerender(
        <Switch
          checked={true}
          disabled
          onChange={onChange}
          label="自动复制"
          data-testid="copy-switch"
        />,
      );
      expect(sw).toHaveAttribute('aria-checked', 'true');
      expect(sw).toHaveAttribute('data-checked', 'true');
      expect(sw).toBeDisabled();

      fireEvent.click(sw);
      expect(onChange).toHaveBeenCalledTimes(1);
    });
  });

  describe('KeyCap', () => {
    it('renders inline sizes, hero physical 3D pressed state, and mouse button glyphs', () => {
      const { rerender } = render(
        <KeyCap keys={['RightAlt', 'Space']} size="md" data-testid="inline-cap" />,
      );

      const inlineGroup = screen.getByTestId('inline-cap');
      expect(inlineGroup).toHaveAttribute('data-size', 'md');
      expect(inlineGroup).toHaveAttribute('data-pressed', 'false');
      expect(inlineGroup.querySelectorAll('kbd')).toHaveLength(2);

      rerender(
        <KeyCap
          keys={['RightShift']}
          size="hero"
          variant="physical"
          tone="green"
          pressed
          data-testid="hero-cap"
        />,
      );
      const heroGroup = screen.getByTestId('hero-cap');
      expect(heroGroup).toHaveAttribute('data-size', 'hero');
      expect(heroGroup).toHaveAttribute('data-pressed', 'true');
      expect(heroGroup).toHaveAttribute('data-tone', 'green');
      expect(heroGroup.classList.contains('vd-keycap-group--pressed')).toBe(true);
      expect(heroGroup.querySelector('.vd-keycap__corner-icon--right')).not.toBeNull();

      rerender(
        <KeyCap keys={['MouseSide1']} size="hero" pressed tone="orange" data-testid="mouse-hero" />,
      );
      const mouseHero = screen.getByTestId('mouse-hero');
      const mouseKbd = mouseHero.querySelector('[data-mouse-button="side1"]');
      expect(mouseKbd).not.toBeNull();
      expect(mouseHero.querySelector('.vd-keycap__mouse-svg')).not.toBeNull();

      rerender(<KeyCap keys={['MouseMiddle']} size="sm" data-testid="mouse-inline" />);
      const mouseInline = screen.getByTestId('mouse-inline');
      expect(mouseInline.querySelector('.vd-keycap__inline-mouse')).not.toBeNull();
      expect(mouseInline.querySelector('[data-mouse-button="middle"]')).not.toBeNull();
    });
  });

  describe('MicTestPanel', () => {
    function setupBridgeMocks() {
      let listener: MicListener | null = null;
      const unlisten = vi.fn(() => {
        listener = null;
      });
      const onSpy = vi.spyOn(bridge, 'on').mockImplementation((eventName, handler) => {
        if (eventName === 'mic-test:update') {
          listener = handler as MicListener;
        }
        return unlisten;
      });
      const startSpy = vi.spyOn(bridge, 'startMicTest').mockResolvedValue(undefined);
      const stopSpy = vi.spyOn(bridge, 'stopMicTest').mockResolvedValue(undefined);
      const readAudioSpy = vi.spyOn(bridge, 'readMicTestAudio').mockResolvedValue({
        bytes: [82, 73, 70, 70, 36, 0, 0, 0],
      });

      const emit = (payload: MicTestUpdatePayload) => {
        act(() => {
          listener?.(payload);
        });
      };

      return { onSpy, startSpy, stopSpy, readAudioSpy, unlisten, emit };
    }

    it('records live levels, reports onResult(true) once on first voice, decodes WAV, plays/pauses/seeks, and cleans up', async () => {
      const audioMock = installMockAudioContext(4.5);
      const { startSpy, stopSpy, readAudioSpy, unlisten, emit } = setupBridgeMocks();
      const onResult = vi.fn();

      try {
        const { unmount } = render(<MicTestPanel deviceId="mic-usb-1" onResult={onResult} />);

        fireEvent.click(screen.getByTestId('mic-test-start-btn'));
        await waitFor(() => {
          expect(startSpy).toHaveBeenCalledWith({ deviceId: 'mic-usb-1' });
        });

        emit({
          state: 'recording',
          level: 0.65,
          elapsedMs: 1200,
          hasVoice: true,
          audioPath: null,
        });
        emit({
          state: 'recording',
          level: 0.42,
          elapsedMs: 2400,
          hasVoice: true,
          audioPath: null,
        });

        expect(onResult).toHaveBeenCalledTimes(1);
        expect(onResult).toHaveBeenCalledWith(true);
        expect(screen.getByTestId('mic-test-volume-bar')).toHaveAttribute('aria-valuenow', '42');
        expect(screen.getByTestId('mic-test-elapsed')).toHaveTextContent('0:02');

        // User stops recording manually
        fireEvent.click(screen.getByTestId('mic-test-stop-btn'));
        expect(stopSpy).toHaveBeenCalledTimes(1);

        emit({
          state: 'done',
          level: 0,
          elapsedMs: 2500,
          hasVoice: true,
          audioPath: 'C:\\Temp\\mic-test.wav',
        });

        await waitFor(() => {
          expect(readAudioSpy).toHaveBeenCalledWith({ path: 'C:\\Temp\\mic-test.wav' });
        });

        const playBtn = await screen.findByTestId('mic-test-play-btn');
        await waitFor(() => {
          expect(playBtn).toBeEnabled();
        });

        expect(screen.getByTestId('mic-test-playback-time')).toHaveTextContent('0:04');

        // Start playback
        fireEvent.click(playBtn);
        await waitFor(() => {
          expect(audioMock.sources).toHaveLength(1);
        });
        expect(audioMock.sources[0]?.start).toHaveBeenCalledWith(0, 0);
        expect(playBtn).toHaveAttribute('aria-label', '暂停播放');

        // Seek while playing restarts at sought offset
        const slider = screen.getByTestId('mic-test-seek-slider');
        fireEvent.change(slider, { target: { value: '2' } });
        await waitFor(() => {
          expect(audioMock.sources).toHaveLength(2);
        });
        expect(audioMock.sources[1]?.start).toHaveBeenCalledWith(0, 2);

        // Pause playback
        fireEvent.click(playBtn);
        expect(audioMock.sources[1]?.stop).toHaveBeenCalledTimes(1);
        expect(playBtn).toHaveAttribute('aria-label', '播放录音');

        unmount();
        expect(unlisten).toHaveBeenCalledTimes(1);
        expect(audioMock.instances[0]?.close).toHaveBeenCalledTimes(1);
      } finally {
        audioMock.restore();
      }
    });

    it('normalises the playback gain and limits the boost', () => {
      const buffer = (
        ...channels: number[][]
      ): Pick<AudioBuffer, 'numberOfChannels' | 'getChannelData'> => ({
        numberOfChannels: channels.length,
        getChannelData: (index: number) => new Float32Array(channels[index] ?? []),
      });

      // A loud recording (peak 0.5 = −6 dBFS) is only raised to −3 dBFS.
      expect(computePlaybackGain(buffer([0.5, -0.2]))).toBeCloseTo(1.4);
      // The loudest channel decides, so a silent channel cannot cause a huge boost.
      expect(computePlaybackGain(buffer([0.01], [0.5]))).toBeCloseTo(1.4);
      // A quiet notebook recording (peak 0.03 = −30 dBFS) gets the largest boost, 16.
      expect(computePlaybackGain(buffer([0.03, 0.01]))).toBeCloseTo(16);
      // Nearly silence is never turned into loud noise, and pure silence is not boosted.
      expect(computePlaybackGain(buffer([0.001]))).toBeCloseTo(16);
      expect(computePlaybackGain(buffer([0, 0]))).toBe(1);
    });

    it('plays a quiet recording through a gain node that is removed again', async () => {
      const audioMock = installMockAudioContext(3.2, 0.03);
      const { emit } = setupBridgeMocks();

      try {
        const { unmount } = render(<MicTestPanel deviceId="mic-usb-1" />);

        fireEvent.click(screen.getByTestId('mic-test-start-btn'));
        emit({
          state: 'recording',
          level: 0.4,
          elapsedMs: 1000,
          hasVoice: true,
          audioPath: null,
        });
        emit({
          state: 'done',
          level: 0,
          elapsedMs: 2000,
          hasVoice: true,
          audioPath: 'C:\\Temp\\mic-test.wav',
        });

        const playBtn = await screen.findByTestId('mic-test-play-btn');
        await waitFor(() => {
          expect(playBtn).toBeEnabled();
        });
        fireEvent.click(playBtn);
        await waitFor(() => {
          expect(audioMock.sources).toHaveLength(1);
        });

        const gain = audioMock.gainNodes[0];
        expect(gain?.gain.value).toBeCloseTo(16);
        expect(audioMock.sources[0]?.connect).toHaveBeenCalledWith(gain);
        expect(gain?.connect).toHaveBeenCalledWith(audioMock.instances[0]?.destination);

        // Pause takes the gain node out of the graph together with the source.
        fireEvent.click(playBtn);
        expect(gain?.disconnect).toHaveBeenCalledTimes(1);
        unmount();
        expect(audioMock.instances[0]?.close).toHaveBeenCalledTimes(1);
      } finally {
        audioMock.restore();
      }
    });

    it('shows the no-voice warning after 5 s of silence and stops active capture on unmount', async () => {
      vi.useFakeTimers();
      const { startSpy, stopSpy, unlisten, emit } = setupBridgeMocks();
      const onResult = vi.fn();

      const { unmount } = render(<MicTestPanel deviceId={null} onResult={onResult} />);

      fireEvent.click(screen.getByTestId('mic-test-start-btn'));
      expect(startSpy).toHaveBeenCalledWith({ deviceId: null });

      emit({
        state: 'recording',
        level: 0.01,
        elapsedMs: 1000,
        hasVoice: false,
        audioPath: null,
      });
      expect(screen.queryByTestId('mic-test-no-voice')).not.toBeInTheDocument();

      act(() => {
        vi.advanceTimersByTime(5000);
      });

      expect(screen.getByTestId('mic-test-no-voice')).toHaveTextContent(
        '没有收到麦克风声音，请检查或切换麦克风。',
      );
      expect(onResult).not.toHaveBeenCalled();

      // Unmounting while recording must stop mic test and unsubscribe
      unmount();
      expect(stopSpy).toHaveBeenCalledTimes(1);
      expect(unlisten).toHaveBeenCalledTimes(1);
    });

    it('degrades playback gracefully with a descriptive title when AudioContext is unavailable', async () => {
      const originalAudioContext = window.AudioContext;
      Reflect.deleteProperty(window, 'AudioContext');

      try {
        const { emit } = setupBridgeMocks();
        render(<MicTestPanel deviceId="default" />);

        fireEvent.click(screen.getByTestId('mic-test-start-btn'));
        emit({
          state: 'done',
          level: 0,
          elapsedMs: 3000,
          hasVoice: true,
          audioPath: 'C:\\Temp\\mic-test.wav',
        });

        const playBtn = await screen.findByTestId('mic-test-play-btn');
        expect(playBtn).toBeDisabled();
        expect(playBtn).toHaveAttribute('title', '当前环境不支持音频回放');
        expect(screen.getByTestId('mic-test-seek-slider')).toBeDisabled();
      } finally {
        if (originalAudioContext !== undefined) {
          Object.defineProperty(window, 'AudioContext', {
            configurable: true,
            writable: true,
            value: originalAudioContext,
          });
        }
      }
    });
  });
});
