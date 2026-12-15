import type {
  AddHotWordsRequest,
  AppInfo,
  ClearHistoryRequest,
  ConnectionDiagnostics,
  DeleteHistoryRequest,
  DeleteHotWordsRequest,
  DictationState,
  DismissToastNoticeRequest,
  ExportHistoryDocxRequest,
  GetHistoryRequest,
  GetUsageHeatmapRequest,
  GetUsageOverviewRequest,
  HeatmapDay,
  HistoryDetail,
  HistoryItem,
  HotWord,
  HotWordImportResult,
  ImportHotWordsFileRequest,
  InputDevice,
  IpcEventMap,
  IpcEventName,
  ListHistoryRequest,
  ListHotWordsRequest,
  ListLogsRequest,
  LogEntry,
  MicTestAudio,
  OpenExternalUrlRequest,
  OpenLanguagePickerRequest,
  OpenPathRequest,
  OpenSettingsRequest,
  Page,
  PathResult,
  ReadMicTestAudioRequest,
  ResizeRecorderRequest,
  RetryDictationRequest,
  SaveHistoryAudioRequest,
  SelectTargetLanguageRequest,
  SetHistoryRetentionRequest,
  SetOnboardingActiveRequest,
  SetRecorderPassthroughRequest,
  Settings,
  ShowMainWindowRequest,
  StartDictationRequest,
  StartMicTestRequest,
  TestResult,
  UndoHotWordRequest,
  UpdateHotWordRequest,
  UpdateHotkeysRequest,
  UpdateSettingsRequest,
  UsageOverview,
} from '../types/ipc';

export type EventUnsubscribe = () => void;

export interface Bridge {
  // App
  getAppInfo(): Promise<AppInfo>;
  showMainWindow(req: ShowMainWindowRequest): Promise<void>;
  hideMainWindow(): Promise<void>;
  setOnboardingActive(req: SetOnboardingActiveRequest): Promise<void>;
  openSettings(req: OpenSettingsRequest): Promise<void>;
  hideSettings(): Promise<void>;
  openExternalUrl(req: OpenExternalUrlRequest): Promise<void>;
  openPath(req: OpenPathRequest): Promise<void>;
  openWindowsMicrophoneSettings(): Promise<void>;
  restartApp(): Promise<void>;
  quitApp(): Promise<void>;

  // Recorder & Dictation
  getDictationState(): Promise<DictationState>;
  startDictation(req: StartDictationRequest): Promise<void>;
  stopDictation(): Promise<void>;
  cancelDictation(): Promise<void>;
  retryDictation(req: RetryDictationRequest): Promise<void>;
  dismissDictationFeedback(): Promise<void>;
  setRecorderPassthrough(req: SetRecorderPassthroughRequest): Promise<void>;
  resizeRecorder(req: ResizeRecorderRequest): Promise<void>;

  // Language picker
  openLanguagePicker(req: OpenLanguagePickerRequest): Promise<void>;
  closeLanguagePicker(): Promise<void>;
  selectTargetLanguage(req: SelectTargetLanguageRequest): Promise<void>;

  // Toast notice
  dismissToastNotice(req: DismissToastNoticeRequest): Promise<void>;
  undoHotWord(req: UndoHotWordRequest): Promise<void>;

  // Settings
  getSettings(): Promise<Settings>;
  updateSettings(req: UpdateSettingsRequest): Promise<Settings>;
  updateHotkeys(req: UpdateHotkeysRequest): Promise<Settings>;
  beginHotkeyCapture(): Promise<void>;
  endHotkeyCapture(): Promise<void>;
  setHistoryRetention(req: SetHistoryRetentionRequest): Promise<void>;

  // Devices
  listInputDevices(): Promise<InputDevice[]>;
  startMicTest(req: StartMicTestRequest): Promise<void>;
  stopMicTest(): Promise<void>;
  readMicTestAudio(req: ReadMicTestAudioRequest): Promise<MicTestAudio>;
  checkMicrophone(): Promise<TestResult>;

  // History
  listHistory(req: ListHistoryRequest): Promise<Page<HistoryItem>>;
  getHistory(req: GetHistoryRequest): Promise<HistoryDetail>;
  deleteHistory(req: DeleteHistoryRequest): Promise<void>;
  clearHistory(req: ClearHistoryRequest): Promise<void>;
  exportHistoryDocx(req: ExportHistoryDocxRequest): Promise<PathResult>;
  saveHistoryAudio(req: SaveHistoryAudioRequest): Promise<PathResult>;

  // Hot words / Dictionary
  listHotWords(req: ListHotWordsRequest): Promise<Page<HotWord>>;
  addHotWords(req: AddHotWordsRequest): Promise<HotWordImportResult>;
  updateHotWord(req: UpdateHotWordRequest): Promise<HotWord>;
  deleteHotWords(req: DeleteHotWordsRequest): Promise<void>;
  importHotWordsFile(req: ImportHotWordsFileRequest): Promise<HotWordImportResult>;

  // Usage
  getUsageOverview(req: GetUsageOverviewRequest): Promise<UsageOverview>;
  getUsageHeatmap(req: GetUsageHeatmapRequest): Promise<HeatmapDay[]>;

  // Diagnostics
  listLogs(req: ListLogsRequest): Promise<LogEntry[]>;
  clearLogView(): Promise<void>;
  openLogDir(): Promise<void>;
  exportLogs(): Promise<PathResult>;
  getConnectionDiagnostics(): Promise<ConnectionDiagnostics>;
  testAsrConnection(): Promise<TestResult>;
  testLlmConnection(): Promise<TestResult>;
  previewMicrophoneSwitchNotification(): Promise<void>;

  // Events (Rust -> Frontend)
  on<K extends IpcEventName>(
    event: K,
    handler: (payload: IpcEventMap[K]) => void,
  ): EventUnsubscribe;
}
