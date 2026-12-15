import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  MOCK_CONNECTING_MS,
  MOCK_PROCESSING_MS,
  MOCK_RECORDING_TICK_MS,
  VOICE_ACTIVE_THRESHOLD,
  createMockBridge,
} from '../../src/bridge/mock';
import type { DictationState } from '../../src/types/ipc';

describe('mock dictation flow', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    window.localStorage.clear();
  });

  afterEach(() => {
    vi.useRealTimers();
    window.localStorage.clear();
  });

  it('runs the default connecting -> recording (20Hz level & growing transcript) -> processing -> done flow', async () => {
    const bridge = createMockBridge({ getScenario: () => null });
    const snapshots: DictationState[] = [];
    const unsub = bridge.on('dictation:state', (s) => snapshots.push(s));

    await bridge.startDictation({ mode: 'dictate', source: 'hotkey' });
    expect((await bridge.getDictationState()).phase).toBe('connecting');

    // Before 300ms it stays connecting
    vi.advanceTimersByTime(MOCK_CONNECTING_MS - 1);
    expect((await bridge.getDictationState()).phase).toBe('connecting');

    // At 300ms it enters recording and starts emitting ticks every 50ms (20/sec)
    vi.advanceTimersByTime(1);
    expect((await bridge.getDictationState()).phase).toBe('recording');

    // Advance 1000ms (20 ticks)
    const recordingStartIndex = snapshots.length;
    vi.advanceTimersByTime(1000);
    const recordingTicks = snapshots
      .slice(recordingStartIndex)
      .filter((s) => s.phase === 'recording');

    expect(recordingTicks).toHaveLength(1000 / MOCK_RECORDING_TICK_MS);
    expect(recordingTicks.some((s) => s.level > VOICE_ACTIVE_THRESHOLD && s.voiceActive)).toBe(true);
    expect(recordingTicks.some((s) => s.level <= VOICE_ACTIVE_THRESHOLD && !s.voiceActive)).toBe(true);

    // Transcript grows over time from built-in Chinese script
    const firstTranscript = recordingTicks[0].transcript;
    const lastTranscript = recordingTicks[recordingTicks.length - 1].transcript;
    expect(lastTranscript.length).toBeGreaterThan(firstTranscript.length);
    expect(lastTranscript).toMatch(/[\u4e00-\u9fa5]/);

    // Stop -> processing (800ms) -> done with result and pasted status
    await bridge.stopDictation();
    expect((await bridge.getDictationState()).phase).toBe('processing');

    vi.advanceTimersByTime(MOCK_PROCESSING_MS - 1);
    expect((await bridge.getDictationState()).phase).toBe('processing');

    vi.advanceTimersByTime(1);
    const finalState = await bridge.getDictationState();
    expect(finalState.phase).toBe('done');
    expect(finalState.result).toEqual({
      kind: 'dictation',
      text: lastTranscript,
    });
    expect(finalState.paste).toEqual({ status: 'pasted', code: 'ok' });
    expect(finalState.feedback).toBeNull();

    unsub();
  });

  it('transitions to cancelled immediately on cancelDictation', async () => {
    const bridge = createMockBridge({ getScenario: () => null });
    await bridge.startDictation({ mode: 'dictate', source: 'card' });
    vi.advanceTimersByTime(MOCK_CONNECTING_MS + 250);
    expect((await bridge.getDictationState()).phase).toBe('recording');

    await bridge.cancelDictation();
    const cancelled = await bridge.getDictationState();
    expect(cancelled.phase).toBe('cancelled');
    expect(cancelled.level).toBe(0);
    expect(cancelled.voiceActive).toBe(false);
    expect(cancelled.feedback?.code).toBe('cancelled');

    // Advancing timers should not overwrite cancelled state
    vi.advanceTimersByTime(2000);
    expect((await bridge.getDictationState()).phase).toBe('cancelled');
  });

  it('supports scenario=no-speech ending with noSpeech feedback', async () => {
    const bridge = createMockBridge({ getScenario: () => 'no-speech' });
    await bridge.startDictation({ mode: 'dictate', source: 'hotkey' });
    vi.advanceTimersByTime(MOCK_CONNECTING_MS + 2500);

    const mid = await bridge.getDictationState();
    expect(mid.phase).toBe('recording');
    expect(mid.voiceActive).toBe(false);
    expect(mid.transcript).toBe('');
    expect(mid.hints.quietVoice).toBe(true);

    await bridge.stopDictation();
    vi.advanceTimersByTime(MOCK_PROCESSING_MS);

    const done = await bridge.getDictationState();
    expect(done.result).toBeNull();
    expect(done.feedback?.code).toBe('noSpeech');
  });

  it('supports scenario=failed ending with asrFailed feedback', async () => {
    const bridge = createMockBridge({ getScenario: () => 'failed' });
    await bridge.startDictation({ mode: 'dictate', source: 'hotkey' });
    vi.advanceTimersByTime(MOCK_CONNECTING_MS + 500);
    await bridge.stopDictation();
    vi.advanceTimersByTime(MOCK_PROCESSING_MS);

    const failed = await bridge.getDictationState();
    expect(failed.phase).toBe('failed');
    expect(failed.result).toBeNull();
    expect(failed.feedback?.code).toBe('asrFailed');
  });

  it('supports scenario=paste-fallback ending with notInserted and a result card', async () => {
    const bridge = createMockBridge({ getScenario: () => 'paste-fallback' });
    await bridge.startDictation({ mode: 'translate', source: 'hotkey' });
    vi.advanceTimersByTime(MOCK_CONNECTING_MS + 600);
    await bridge.stopDictation();
    vi.advanceTimersByTime(MOCK_PROCESSING_MS);

    const done = await bridge.getDictationState();
    expect(done.phase).toBe('done');
    expect(done.result?.kind).toBe('translation');
    expect(done.result?.text.length).toBeGreaterThan(0);
    expect(done.paste?.status).toBe('notInserted');
  });

  it('supports scenario=long with 60 seconds of growing script and durationWarning', async () => {
    const bridge = createMockBridge({ getScenario: () => 'long' });
    await bridge.startDictation({ mode: 'dictate', source: 'hotkey' });
    vi.advanceTimersByTime(MOCK_CONNECTING_MS + 10_000);
    const at10s = await bridge.getDictationState();

    vi.advanceTimersByTime(45_000); // 55s into recording
    const at55s = await bridge.getDictationState();
    expect(at55s.transcript.length).toBeGreaterThan(at10s.transcript.length);
    expect(at55s.hints.durationWarning).toBe(true);

    vi.advanceTimersByTime(5_000); // 60s into recording
    const at60s = await bridge.getDictationState();
    expect(at60s.transcript.length).toBeGreaterThan(at55s.transcript.length);

    await bridge.stopDictation();
    vi.advanceTimersByTime(MOCK_PROCESSING_MS);
    expect((await bridge.getDictationState()).phase).toBe('done');
  });
});
