/**
 * Frontend-Rust IPC contract types.
 * Source of truth: docs/design/ipc-contract.md (v1.0).
 */

/* -------------------------------------------------------------------------- */
/* Section 1: Common error shape                                              */
/* -------------------------------------------------------------------------- */

export interface IpcError {
  code: string;
  message: string;
}

/* -------------------------------------------------------------------------- */
/* Section 2: Base domain types                                               */
/* -------------------------------------------------------------------------- */

export type Mode = 'dictate' | 'translate';
export type MainPage = 'home' | 'history' | 'usage' | 'dictionary';
export type SettingsTab =
  | 'general'
  | 'shortcuts'
  | 'permissions'
  | 'services'
  | 'diagnostics'
  | 'about';
export type LogLevel = 'trace' | 'debug' | 'info' | 'warn' | 'error';

/**
 * Virtual key identifiers:
 * LeftCtrl, RightCtrl, Ctrl, LeftAlt, RightAlt, Alt, LeftShift, RightShift, Shift,
 * Win, LeftWin, RightWin, KeyA..KeyZ, Digit0..Digit9, F1..F24, Space, Tab, CapsLock,
 * other virtual key names, MouseMiddle, MouseSide1, MouseSide2.
 */
export type HotkeyKey = string;
export type HotkeyBinding = HotkeyKey[]; // 1-3 keys

export interface HotkeyConfig {
  dictate: HotkeyBinding[]; // 1-3 bindings
  translate: HotkeyBinding[]; // 1-3 bindings
}

export interface Page<T> {
  items: T[];
  nextCursor: string | null;
}

export interface HistoryItem {
  id: string;
  createdAt: number;
  mode: Mode;
  sourceText: string;
  resultText: string;
  targetLanguage: string | null;
  contextText: string | null;
  appName: string | null;
  durationMs: number;
  charCount: number;
  polishApplied: boolean;
  status: 'success' | 'failed';
  failureCode: string | null;
  failureRetryable: boolean;
  hasAudio: boolean;
  audioSaveFailed: boolean;
}

export interface HistoryDetail extends HistoryItem {
  audioPath: string | null;
}

export type HotWordSource = 'manual' | 'import' | 'auto';

export interface HotWord {
  id: string;
  word: string;
  source: HotWordSource;
  createdAt: number;
  editable: boolean;
}

export interface HotWordImportFailure {
  line: number;
  word: string;
  reason: string;
}

export interface HotWordImportResult {
  total: number;
  added: number;
  duplicated: number;
  failed: HotWordImportFailure[];
}

export interface InputDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface UsageOverview {
  week: {
    asrChars: number;
    byMode: { dictate: number; translate: number };
    days: { date: string; chars: number }[];
  };
  totals: {
    speechDurationMs: number;
    speedImprovementPercent: number;
    completedCount: number;
    timeSavedMs: number;
    asrChars: number;
    averageSpeedCpm: number;
  };
  streaks: {
    currentDays: number;
    longestDays: number;
    activeDays: number;
  };
}

export interface HeatmapDay {
  date: string;
  level: 0 | 1 | 2 | 3;
  chars: number;
}

export interface LogEntry {
  time: number;
  level: LogLevel;
  target: string;
  message: string;
}

export interface ConnectionDiagnostics {
  lastConnectMs: number | null;
  firstInterimMs: number | null;
  reconnectCount: number;
  pendingAudioBytes: number;
  lastError: string | null;
}

export interface TestResult {
  ok: boolean;
  code: string;
  message: string;
  elapsedMs: number;
}

export interface AppInfo {
  name: string;
  version: string;
  dataDir: string;
  logDir: string;
}

export type ThemeSetting = 'system' | 'light' | 'dark';
export type UiLanguageSetting = 'zh' | 'en';
export type PunctuationMode = 'smart' | 'noTrailingPeriod';
export type ResultDisplayMode = 'none' | 'dictation' | 'translation';
export type HistoryRetention = 'forever' | '1' | '7' | '30' | 'never';

export interface Settings {
  theme: ThemeSetting;
  uiLanguage: UiLanguageSetting;
  polishEnabled: boolean;
  targetLanguage: string;
  autoPaste: boolean;
  punctuationMode: PunctuationMode;
  showLiveTranscript: boolean;
  resultDisplay: ResultDisplayMode;
  launchAtLogin: boolean;
  hiddenOnLaunch: boolean;
  onboardingCompleted: boolean;
  inputDeviceId: string | null;
  interactionSounds: boolean;
  muteOtherAudio: boolean;
  terminalPasteWorkaround: boolean;
  autoLearnHotWords: boolean;
  typingHintEnabled: boolean;
  typingBaselineCpm: number;
  historyRetention: HistoryRetention;
  hotkeys: HotkeyConfig;
  asr: { url: string; userId: string; token: string };
  llm: { baseUrl: string; apiKey: string; polishModel: string; translateModel: string };
  finishTipShown: { dictate: boolean; translate: boolean };
}

/* -------------------------------------------------------------------------- */
/* Section 3: Dictation snapshot                                              */
/* -------------------------------------------------------------------------- */

export type DictationPhase =
  | 'idle'
  | 'connecting'
  | 'recording'
  | 'reconnecting'
  | 'processing'
  | 'done'
  | 'failed'
  | 'cancelled';

export type PasteStatus =
  | 'pasted'
  | 'copiedOnly'
  | 'notInserted'
  | 'clipboardChanged'
  | 'blockedElevated'
  | 'skipped'
  | 'failed';

export type FeedbackLevel = 'info' | 'warning' | 'error' | 'actionRequired';

export type FeedbackCode =
  | 'noSpeech'
  | 'asrFailed'
  | 'networkFailed'
  | 'llmNotConfigured'
  | 'llmFailed'
  | 'audioEmpty'
  | 'micUnavailable'
  | 'cancelled'
  | 'muteRestoreFailed'
  | 'internal';

export interface DictationHints {
  quietVoice: boolean;
  networkUnstable: boolean;
  uploadSlow: boolean;
  finishTip: boolean;
  shortcutTip: boolean;
  durationWarning: boolean;
  reconnecting: boolean;
}

export interface DictationResult {
  kind: 'dictation' | 'translation';
  text: string;
}

export interface DictationPaste {
  status: PasteStatus;
  code: string;
}

export interface DictationFeedback {
  code: string;
  level: FeedbackLevel;
  autoHideMs: number;
}

export interface DictationState {
  sessionId: string | null;
  mode: Mode;
  phase: DictationPhase;
  level: number;
  voiceActive: boolean;
  startedAt: number | null;
  transcript: string;
  translatePreview: string;
  result: DictationResult | null;
  paste: DictationPaste | null;
  feedback: DictationFeedback | null;
  hints: DictationHints;
}

/* -------------------------------------------------------------------------- */
/* Section 4: Command request & response types                                */
/* -------------------------------------------------------------------------- */

export interface AnchorPoint {
  x: number;
  y: number;
}

export interface PathResult {
  path: string | null;
}

// App
export interface ShowMainWindowRequest {
  page: MainPage;
}

export interface OpenSettingsRequest {
  tab: SettingsTab;
}

export interface OpenExternalUrlRequest {
  url: string;
}

export interface OpenPathRequest {
  path: string;
}

// Recorder / Dictation
export type DictationSource = 'hotkey' | 'card' | 'onboarding';

export interface StartDictationRequest {
  mode: Mode;
  context?: string;
  source: DictationSource;
}

export interface RetryDictationRequest {
  historyId: string;
}

export interface SetRecorderPassthroughRequest {
  passthrough: boolean;
}

export interface ResizeRecorderRequest {
  width: number;
  height: number;
}

// Language picker
export interface OpenLanguagePickerRequest {
  anchor: AnchorPoint | null;
}

export interface SelectTargetLanguageRequest {
  code: string;
}

// Toast notice
export type ToastNoticeKind = 'typingHint' | 'hotWord';

export interface DismissToastNoticeRequest {
  kind: ToastNoticeKind;
}

export interface UndoHotWordRequest {
  id: string;
}

// Settings
export interface UpdateSettingsRequest {
  patch: Partial<Settings>;
}

export interface UpdateHotkeysRequest {
  hotkeys: HotkeyConfig;
}

export interface SetHistoryRetentionRequest {
  value: HistoryRetention;
}

// Devices
export interface StartMicTestRequest {
  deviceId: string | null;
}

export interface ReadMicTestAudioRequest {
  path: string;
}

/** A complete WAV file (RIFF/WAVE, 16-bit PCM mono) as raw bytes. */
export interface MicTestAudio {
  bytes: number[];
}

export interface SetOnboardingActiveRequest {
  active: boolean;
}

// History
export interface ListHistoryRequest {
  mode: 'all' | Mode;
  query: string;
  cursor: string | null;
  limit: number;
}

export interface GetHistoryRequest {
  id: string;
}

export interface DeleteHistoryRequest {
  ids: string[];
}

export interface ClearHistoryRequest {
  mode: 'all' | Mode;
}

export interface ExportHistoryDocxRequest {
  ids: string[];
}

export interface SaveHistoryAudioRequest {
  id: string;
}

// Hot words / Dictionary
export interface ListHotWordsRequest {
  source: 'all' | 'manual' | 'auto';
  query: string;
  cursor: string | null;
  limit: number;
}

export interface AddHotWordsRequest {
  words: string[];
}

export interface UpdateHotWordRequest {
  id: string;
  word: string;
}

export interface DeleteHotWordsRequest {
  ids: string[];
}

export interface ImportHotWordsFileRequest {
  path: string;
}

// Usage
export interface GetUsageOverviewRequest {
  mode: 'all' | Mode;
}

export interface GetUsageHeatmapRequest {
  month: string; // YYYY-MM
}

// Diagnostics
export interface ListLogsRequest {
  limit: number;
}

/* -------------------------------------------------------------------------- */
/* Section 5: Event payload types                                             */
/* -------------------------------------------------------------------------- */

export interface HotkeyCapturedPayload {
  keys: HotkeyKey[];
}

export type MicTestState = 'recording' | 'done' | 'noSignal' | 'error';

export interface MicTestUpdatePayload {
  state: MicTestState;
  level: number;
  elapsedMs: number;
  hasVoice: boolean;
  audioPath: string | null;
}

export interface TypingHintToastPayload {
  kind: 'typingHint';
  hotkey: string;
  dismissible: true;
}

export interface HotWordToastPayload {
  kind: 'hotWord';
  words: { id: string; word: string }[];
  durationMs: 3000;
}

export type ToastNoticeShowPayload = TypingHintToastPayload | HotWordToastPayload;

export interface LanguagePickerOpenPayload {
  anchor: AnchorPoint | null;
}

export interface AppNavigatePayload {
  page: MainPage;
}

export interface SettingsSelectTabPayload {
  tab: SettingsTab;
}

export interface IpcEventMap {
  'settings:changed': Settings;
  'dictation:state': DictationState;
  'hotkey:captured': HotkeyCapturedPayload;
  'mic-test:update': MicTestUpdatePayload;
  'toast-notice:show': ToastNoticeShowPayload;
  'language-picker:open': LanguagePickerOpenPayload;
  'app:navigate': AppNavigatePayload;
  'settings:select-tab': SettingsSelectTabPayload;
}

export type IpcEventName = keyof IpcEventMap;
