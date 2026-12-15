import type {
  DictationState,
  Mode,
  ResizeRecorderRequest,
  RetryDictationRequest,
  SetRecorderPassthroughRequest,
  StartDictationRequest,
} from '../../types/ipc';
import { createIdleDictationState, createIpcError, type MockStore } from './store';

export const MOCK_CONNECTING_MS = 300;
export const MOCK_RECORDING_TICK_MS = 50; // 20 updates/sec
export const MOCK_PROCESSING_MS = 800;
export const VOICE_ACTIVE_THRESHOLD = 0.08;

const ACTIVE_LEVEL_CYCLE = [0.03, 0.05, 0.14, 0.28, 0.42, 0.34, 0.21, 0.11, 0.06, 0.03] as const;
const QUIET_LEVEL_CYCLE = [0.01, 0.02, 0.03, 0.02] as const;

const DEFAULT_ZH_CHUNKS = [
  '你好，',
  '这是一段',
  '用于验证',
  '语音输入',
  '模拟流程的',
  '中文示例，',
  '音量波形会',
  '随时间起伏，',
  '识别文本也会',
  '逐步增长，',
  '直到结束',
  '并生成最终结果。',
] as const;

const DEFAULT_EN_CHUNKS = [
  'Hello, ',
  'this is a ',
  'Chinese sample ',
  'for verifying ',
  'the mock dictation ',
  'workflow. ',
  'The waveform ',
  'oscillates over time, ',
  'and the transcript ',
  'grows step by step ',
  'until completion ',
  'with a final result.',
] as const;

const LONG_SENTENCE_POOL_ZH = [
  '这是长语音测试段落，正在持续流式识别并拼接历史结果。',
  '在六十秒的模拟录音过程中，音量波形会稳定起伏并实时更新状态。',
  '界面需要平滑滚动展示不断增长的中间文本，不出现卡顿或错位。',
  '接近录音时长上限前，系统会提示剩余时间，方便用户自然收尾。',
] as const;

const LONG_SENTENCE_POOL_EN = [
  'This is a long dictation segment verifying continuous streaming transcription. ',
  'During the 60-second simulated recording, the audio level oscillates smoothly. ',
  'The interface scrolls steadily as interim text grows without layout glitches. ',
  'Near the end of the session, a duration warning helps the speaker wrap up naturally. ',
] as const;

function buildLongChunks(pool: readonly string[], count: number): string[] {
  const result: string[] = [];
  for (let i = 0; i < count; i += 1) {
    const base = pool[i % pool.length];
    result.push(`第${i + 1}段：${base}`);
  }
  return result;
}

const LONG_ZH_CHUNKS = buildLongChunks(LONG_SENTENCE_POOL_ZH, 120); // 120 * 500ms = 60s
const LONG_EN_CHUNKS = LONG_SENTENCE_POOL_EN.length
  ? Array.from({ length: 120 }, (_, i) => `[${i + 1}] ${LONG_SENTENCE_POOL_EN[i % LONG_SENTENCE_POOL_EN.length]}`)
  : [];

export function createMockDictationDomain(store: MockStore) {
  let connectTimer: ReturnType<typeof setTimeout> | null = null;
  let tickTimer: ReturnType<typeof setInterval> | null = null;
  let processTimer: ReturnType<typeof setTimeout> | null = null;
  let currentScenario: string | null = null;
  let activeContext: string | null = null;

  function clearTimers(): void {
    if (connectTimer !== null) {
      clearTimeout(connectTimer);
      connectTimer = null;
    }
    if (tickTimer !== null) {
      clearInterval(tickTimer);
      tickTimer = null;
    }
    if (processTimer !== null) {
      clearTimeout(processTimer);
      processTimer = null;
    }
  }

  function resolveChunks(scenario: string | null): {
    zhChunks: readonly string[];
    enChunks: readonly string[];
    ticksPerChunk: number;
  } {
    if (scenario === 'long') {
      return {
        zhChunks: LONG_ZH_CHUNKS,
        enChunks: LONG_EN_CHUNKS,
        ticksPerChunk: 10, // 500 ms per chunk => 120 chunks = 60 s
      };
    }
    return {
      zhChunks: DEFAULT_ZH_CHUNKS,
      enChunks: DEFAULT_EN_CHUNKS,
      ticksPerChunk: 5, // 250 ms per chunk
    };
  }

  function recordHistory(state: DictationState, status: 'success' | 'failed', failureCode: string | null): void {
    const settings = store.getSettings();
    if (settings.historyRetention === 'never') {
      return;
    }
    const now = Date.now();
    const durationMs = state.startedAt ? Math.max(0, now - state.startedAt) : 0;
    const sourceText = state.transcript || DEFAULT_ZH_CHUNKS.slice(0, 4).join('');
    const resultText =
      status === 'success'
        ? (state.result?.text ?? sourceText)
        : sourceText;
    const id = store.nextId('mock-hist');
    store.addHistoryItem({
      id,
      createdAt: now,
      mode: state.mode,
      sourceText,
      resultText,
      targetLanguage: state.mode === 'translate' ? settings.targetLanguage : null,
      contextText: activeContext,
      appName: 'MockBrowser',
      durationMs,
      charCount: sourceText.length,
      polishApplied: status === 'success' && state.mode === 'dictate' && settings.polishEnabled,
      status,
      failureCode,
      failureRetryable: status === 'failed',
      hasAudio: true,
      audioSaveFailed: false,
      audioPath: `C:\\MockData\\VoiceDictation\\audio\\${id}.wav`,
    });
  }

  function startRecordingLoop(mode: Mode, scenario: string | null): void {
    const { zhChunks, enChunks, ticksPerChunk } = resolveChunks(scenario);
    let tick = 0;

    const emitTick = () => {
      const current = store.getDictationState();
      if (current.phase !== 'recording') {
        clearTimers();
        return;
      }

      const elapsedMs = tick * MOCK_RECORDING_TICK_MS;
      const isNoSpeech = scenario === 'no-speech';
      const level = isNoSpeech
        ? QUIET_LEVEL_CYCLE[tick % QUIET_LEVEL_CYCLE.length]
        : ACTIVE_LEVEL_CYCLE[tick % ACTIVE_LEVEL_CYCLE.length];
      const voiceActive = level > VOICE_ACTIVE_THRESHOLD;

      let transcript = '';
      let translatePreview = '';
      if (!isNoSpeech) {
        const chunkCount = Math.min(
          zhChunks.length,
          Math.floor((tick + ticksPerChunk - 1) / ticksPerChunk),
        );
        transcript = zhChunks.slice(0, chunkCount).join('');
        if (mode === 'translate') {
          translatePreview = enChunks.slice(0, chunkCount).join('');
        }
      }

      store.setDictationState({
        ...current,
        level,
        voiceActive,
        transcript,
        translatePreview,
        hints: {
          ...current.hints,
          quietVoice: isNoSpeech && elapsedMs >= 2_000,
          durationWarning: scenario === 'long' && elapsedMs >= 50_000,
        },
      });

      tick += 1;
    };

    emitTick();
    tickTimer = setInterval(emitTick, MOCK_RECORDING_TICK_MS);
  }

  return {
    async getDictationState(): Promise<DictationState> {
      return store.getDictationState();
    },

    async startDictation(req: StartDictationRequest): Promise<void> {
      clearTimers();
      currentScenario = store.getScenario();
      activeContext = req.context ?? null;

      const sessionId = store.nextId('mock-session');
      const connectingState: DictationState = {
        ...createIdleDictationState(req.mode),
        sessionId,
        mode: req.mode,
        phase: 'connecting',
        startedAt: Date.now(),
      };
      store.setDictationState(connectingState);
      store.appendLog(
        'info',
        'mock::dictation',
        `Started dictation (mode=${req.mode}, source=${req.source}, scenario=${currentScenario ?? 'default'}).`,
      );

      connectTimer = setTimeout(() => {
        connectTimer = null;
        const latest = store.getDictationState();
        if (latest.sessionId !== sessionId || latest.phase !== 'connecting') {
          return;
        }
        store.setDictationState({
          ...latest,
          phase: 'recording',
        });
        startRecordingLoop(req.mode, currentScenario);
      }, MOCK_CONNECTING_MS);
    },

    async stopDictation(): Promise<void> {
      const current = store.getDictationState();
      if (current.phase !== 'connecting' && current.phase !== 'recording' && current.phase !== 'reconnecting') {
        return;
      }

      clearTimers();
      const scenario = currentScenario;
      const sessionId = current.sessionId;

      store.setDictationState({
        ...current,
        phase: 'processing',
        level: 0,
        voiceActive: false,
      });

      processTimer = setTimeout(() => {
        processTimer = null;
        const latest = store.getDictationState();
        if (latest.sessionId !== sessionId || latest.phase !== 'processing') {
          return;
        }

        if (scenario === 'no-speech') {
          store.setDictationState({
            ...latest,
            phase: 'done',
            transcript: '',
            translatePreview: '',
            result: null,
            paste: null,
            feedback: {
              code: 'noSpeech',
              level: 'warning',
              autoHideMs: 2500,
            },
          });
          return;
        }

        if (scenario === 'failed') {
          const failedState = store.setDictationState({
            ...latest,
            phase: 'failed',
            result: null,
            paste: null,
            feedback: {
              code: 'asrFailed',
              level: 'error',
              autoHideMs: 4000,
            },
          });
          recordHistory(failedState, 'failed', 'asrFailed');
          return;
        }

        const isTranslate = latest.mode === 'translate';
        const fallbackZh = DEFAULT_ZH_CHUNKS.slice(0, 6).join('');
        const fallbackEn = DEFAULT_EN_CHUNKS.slice(0, 6).join('');
        const finalTranscript = latest.transcript || fallbackZh;
        const finalText = isTranslate
          ? latest.translatePreview || fallbackEn
          : finalTranscript;

        const paste =
          scenario === 'paste-fallback'
            ? { status: 'notInserted' as const, code: 'notInserted' }
            : { status: 'pasted' as const, code: 'ok' };

        const doneState = store.setDictationState({
          ...latest,
          phase: 'done',
          transcript: finalTranscript,
          translatePreview: isTranslate ? finalText : '',
          result: {
            kind: isTranslate ? 'translation' : 'dictation',
            text: finalText,
          },
          paste,
          feedback: null,
        });
        recordHistory(doneState, 'success', null);
      }, MOCK_PROCESSING_MS);
    },

    async cancelDictation(): Promise<void> {
      clearTimers();
      const current = store.getDictationState();
      store.setDictationState({
        ...current,
        phase: 'cancelled',
        level: 0,
        voiceActive: false,
        result: null,
        paste: null,
        feedback: {
          code: 'cancelled',
          level: 'info',
          autoHideMs: 1500,
        },
      });
      store.appendLog('info', 'mock::dictation', 'Cancelled dictation.');
    },

    async retryDictation(req: RetryDictationRequest): Promise<void> {
      const historyList = store.getHistoryList();
      const index = historyList.findIndex((item) => item.id === req.historyId);
      if (index === -1) {
        throw createIpcError('notFound', `History item not found: ${req.historyId}`);
      }
      const target = historyList[index];
      clearTimers();
      const sessionId = store.nextId('mock-retry');
      store.setDictationState({
        ...createIdleDictationState(target.mode),
        sessionId,
        mode: target.mode,
        phase: 'processing',
        startedAt: Date.now(),
        transcript: target.sourceText,
      });

      processTimer = setTimeout(() => {
        processTimer = null;
        const updatedText = target.sourceText;
        const nextList = store.getHistoryList();
        const idx = nextList.findIndex((item) => item.id === req.historyId);
        if (idx !== -1) {
          nextList[idx] = {
            ...nextList[idx],
            resultText: updatedText,
            status: 'success',
            failureCode: null,
            failureRetryable: false,
          };
          store.setHistoryList(nextList);
        }

        store.setDictationState({
          ...createIdleDictationState(target.mode),
          sessionId,
          mode: target.mode,
          phase: 'done',
          transcript: target.sourceText,
          result: {
            kind: target.mode === 'translate' ? 'translation' : 'dictation',
            text: updatedText,
          },
          paste: { status: 'pasted', code: 'ok' },
          feedback: null,
        });
      }, MOCK_PROCESSING_MS);
    },

    async dismissDictationFeedback(): Promise<void> {
      const current = store.getDictationState();
      const shouldResetToIdle =
        current.phase === 'done' || current.phase === 'failed' || current.phase === 'cancelled';
      store.setDictationState({
        ...current,
        phase: shouldResetToIdle ? 'idle' : current.phase,
        result: null,
        paste: null,
        feedback: null,
      });
    },

    async setRecorderPassthrough(req: SetRecorderPassthroughRequest): Promise<void> {
      store.appendLog('debug', 'mock::dictation', `Recorder passthrough=${String(req.passthrough)}.`);
    },

    async resizeRecorder(req: ResizeRecorderRequest): Promise<void> {
      store.appendLog('debug', 'mock::dictation', `Recorder resized to ${req.width}x${req.height}.`);
    },
  };
}
