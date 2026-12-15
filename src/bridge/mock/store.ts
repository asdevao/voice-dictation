import type {
  DictationState,
  HistoryDetail,
  HotWord,
  IpcError,
  IpcEventMap,
  IpcEventName,
  LogEntry,
  Mode,
  Settings,
} from '../../types/ipc';

export const MOCK_STORAGE_PREFIX = 'vd.mock.';

const STORAGE_KEYS = {
  settings: `${MOCK_STORAGE_PREFIX}settings`,
  history: `${MOCK_STORAGE_PREFIX}history`,
  hotwords: `${MOCK_STORAGE_PREFIX}hotwords`,
  logs: `${MOCK_STORAGE_PREFIX}logs`,
} as const;

export function createIpcError(code: string, message: string): IpcError {
  return { code, message };
}

export function createDefaultSettings(): Settings {
  return {
    theme: 'system',
    uiLanguage: 'zh',
    polishEnabled: true,
    targetLanguage: 'en',
    autoPaste: true,
    punctuationMode: 'smart',
    showLiveTranscript: false,
    resultDisplay: 'translation',
    launchAtLogin: true,
    hiddenOnLaunch: true,
    onboardingCompleted: true,
    inputDeviceId: null,
    interactionSounds: true,
    muteOtherAudio: true,
    terminalPasteWorkaround: true,
    autoLearnHotWords: true,
    typingHintEnabled: true,
    typingBaselineCpm: 40,
    historyRetention: 'forever',
    hotkeys: {
      dictate: [['RightAlt']],
      translate: [['RightAlt', 'RightShift']],
    },
    asr: { url: '', userId: '', token: '' },
    llm: { baseUrl: '', apiKey: '', polishModel: '', translateModel: '' },
    finishTipShown: { dictate: false, translate: false },
  };
}

export function createIdleDictationState(mode: Mode = 'dictate'): DictationState {
  return {
    sessionId: null,
    mode,
    phase: 'idle',
    level: 0,
    voiceActive: false,
    startedAt: null,
    transcript: '',
    translatePreview: '',
    result: null,
    paste: null,
    feedback: null,
    hints: {
      quietVoice: false,
      networkUnstable: false,
      uploadSlow: false,
      finishTip: false,
      shortcutTip: false,
      durationWarning: false,
      reconnecting: false,
    },
  };
}

function createSeedHistory(now: number): HistoryDetail[] {
  const hour = 3_600_000;
  const day = 86_400_000;
  return [
    {
      id: 'mock-hist-1',
      createdAt: now - hour,
      mode: 'dictate',
      sourceText: '嗯今天下午三点我们同步一下前端框架和接口契约的进展',
      resultText: '今天下午三点，我们同步一下前端框架和接口契约的进展。',
      targetLanguage: null,
      contextText: null,
      appName: 'Code.exe',
      durationMs: 4800,
      charCount: 25,
      polishApplied: true,
      status: 'success',
      failureCode: null,
      failureRetryable: false,
      hasAudio: true,
      audioSaveFailed: false,
      audioPath: 'C:\\MockData\\VoiceDictation\\audio\\mock-hist-1.wav',
    },
    {
      id: 'mock-hist-2',
      createdAt: now - 3 * hour,
      mode: 'translate',
      sourceText: '请确认录音条在浅色和深色主题下都保持清晰可读。',
      resultText:
        'Please confirm that the recorder bar remains clear and readable in both light and dark themes.',
      targetLanguage: 'en',
      contextText: null,
      appName: 'msedge.exe',
      durationMs: 5200,
      charCount: 23,
      polishApplied: false,
      status: 'success',
      failureCode: null,
      failureRetryable: false,
      hasAudio: true,
      audioSaveFailed: false,
      audioPath: 'C:\\MockData\\VoiceDictation\\audio\\mock-hist-2.wav',
    },
    {
      id: 'mock-hist-3',
      createdAt: now - day,
      mode: 'dictate',
      sourceText: '测试一次网络波动后的失败记录，方便在历史页点击重试。',
      resultText: '测试一次网络波动后的失败记录，方便在历史页点击重试。',
      targetLanguage: null,
      contextText: null,
      appName: 'notepad.exe',
      durationMs: 3900,
      charCount: 25,
      polishApplied: false,
      status: 'failed',
      failureCode: 'llmFailed',
      failureRetryable: true,
      hasAudio: true,
      audioSaveFailed: false,
      audioPath: 'C:\\MockData\\VoiceDictation\\audio\\mock-hist-3.wav',
    },
  ];
}

function createSeedHotWords(now: number): HotWord[] {
  const day = 86_400_000;
  return [
    {
      id: 'mock-hw-1',
      word: 'VoiceDictation',
      source: 'manual',
      createdAt: now - 2 * day,
      editable: true,
    },
    {
      id: 'mock-hw-2',
      word: 'TypeScript',
      source: 'manual',
      createdAt: now - day,
      editable: true,
    },
    {
      id: 'mock-hw-3',
      word: 'Tauri',
      source: 'auto',
      createdAt: now - 3_600_000,
      editable: true,
    },
  ];
}

function createSeedLogs(now: number): LogEntry[] {
  return [
    {
      time: now - 60_000,
      level: 'info',
      target: 'mock::runtime',
      message: 'Browser mock bridge initialized (no Tauri runtime detected).',
    },
    {
      time: now - 30_000,
      level: 'debug',
      target: 'mock::settings',
      message: 'Loaded settings from localStorage namespace vd.mock.',
    },
  ];
}

function readStorage<T>(key: string): T | null {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return null;
    }
    const raw = window.localStorage.getItem(key);
    if (!raw) {
      return null;
    }
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

function writeStorage<T>(key: string, value: T): void {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return;
    }
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Ignore storage quota or private-mode errors in mock storage.
  }
}

type AnyEventHandler = (payload: unknown) => void;

export interface MockStoreOptions {
  getScenario?: () => string | null;
}

export class MockStore {
  private settings: Settings;
  private history: HistoryDetail[];
  private hotWords: HotWord[];
  private logs: LogEntry[];
  private dictation: DictationState;
  private listeners = new Map<IpcEventName, Set<AnyEventHandler>>();
  private nextIdCounter = 1;
  private readonly getScenarioOverride?: () => string | null;

  constructor(options: MockStoreOptions = {}) {
    this.getScenarioOverride = options.getScenario;
    const now = Date.now();
    const storedSettings = readStorage<Partial<Settings>>(STORAGE_KEYS.settings);
    const defaults = createDefaultSettings();
    this.settings = storedSettings
      ? {
          ...defaults,
          ...storedSettings,
          hotkeys: {
            ...defaults.hotkeys,
            ...(storedSettings.hotkeys ?? {}),
          },
          asr: {
            ...defaults.asr,
            ...(storedSettings.asr ?? {}),
          },
          llm: {
            ...defaults.llm,
            ...(storedSettings.llm ?? {}),
          },
          finishTipShown: {
            ...defaults.finishTipShown,
            ...(storedSettings.finishTipShown ?? {}),
          },
        }
      : defaults;

    this.history = readStorage<HistoryDetail[]>(STORAGE_KEYS.history) ?? createSeedHistory(now);
    this.hotWords = readStorage<HotWord[]>(STORAGE_KEYS.hotwords) ?? createSeedHotWords(now);
    this.logs = readStorage<LogEntry[]>(STORAGE_KEYS.logs) ?? createSeedLogs(now);
    this.dictation = createIdleDictationState('dictate');
  }

  nextId(prefix: string): string {
    const id = `${prefix}-${Date.now()}-${this.nextIdCounter}`;
    this.nextIdCounter += 1;
    return id;
  }

  getScenario(): string | null {
    if (this.getScenarioOverride) {
      return this.getScenarioOverride();
    }
    if (typeof window === 'undefined') {
      return null;
    }
    const params = new URLSearchParams(window.location.search);
    return params.get('scenario');
  }

  getSettings(): Settings {
    return structuredClone(this.settings);
  }

  setSettings(next: Settings): Settings {
    this.settings = structuredClone(next);
    writeStorage(STORAGE_KEYS.settings, this.settings);
    this.emit('settings:changed', this.getSettings());
    return this.getSettings();
  }

  getHistoryList(): HistoryDetail[] {
    return structuredClone(this.history);
  }

  setHistoryList(next: HistoryDetail[]): void {
    this.history = structuredClone(next);
    writeStorage(STORAGE_KEYS.history, this.history);
  }

  addHistoryItem(item: HistoryDetail): void {
    this.history = [structuredClone(item), ...this.history];
    writeStorage(STORAGE_KEYS.history, this.history);
  }

  getHotWordsList(): HotWord[] {
    return structuredClone(this.hotWords);
  }

  setHotWordsList(next: HotWord[]): void {
    this.hotWords = structuredClone(next);
    writeStorage(STORAGE_KEYS.hotwords, this.hotWords);
  }

  getLogs(): LogEntry[] {
    return structuredClone(this.logs);
  }

  appendLog(level: LogEntry['level'], target: string, message: string): void {
    this.logs = [...this.logs, { time: Date.now(), level, target, message }].slice(-500);
    writeStorage(STORAGE_KEYS.logs, this.logs);
  }

  clearLogs(): void {
    this.logs = [];
    writeStorage(STORAGE_KEYS.logs, this.logs);
  }

  getDictationState(): DictationState {
    return structuredClone(this.dictation);
  }

  setDictationState(next: DictationState): DictationState {
    this.dictation = structuredClone(next);
    const snapshot = this.getDictationState();
    this.emit('dictation:state', snapshot);
    return snapshot;
  }

  emit<K extends IpcEventName>(event: K, payload: IpcEventMap[K]): void {
    const handlers = this.listeners.get(event);
    if (!handlers) {
      return;
    }
    for (const handler of handlers) {
      handler(structuredClone(payload));
    }
  }

  on<K extends IpcEventName>(
    event: K,
    handler: (payload: IpcEventMap[K]) => void,
  ): () => void {
    let handlers = this.listeners.get(event);
    if (!handlers) {
      handlers = new Set<AnyEventHandler>();
      this.listeners.set(event, handlers);
    }
    const wrapped: AnyEventHandler = (payload) => {
      handler(payload as IpcEventMap[K]);
    };
    handlers.add(wrapped);
    return () => {
      handlers.delete(wrapped);
    };
  }
}
