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
import { createMockBridge } from './mock';
import type { Bridge, EventUnsubscribe } from './types';

export type { Bridge, EventUnsubscribe };

export function hasTauriRuntime(
  targetWindow: object | undefined = typeof window !== 'undefined' ? window : undefined,
): boolean {
  return Boolean(targetWindow && '__TAURI_INTERNALS__' in targetWindow);
}

export interface BridgeControllerOptions {
  isTauri: boolean;
  loadTauriBridge: () => Promise<Bridge>;
  createMock: () => Bridge;
}

export interface BridgeController {
  isMockBridge: () => boolean;
  getBridge: () => Promise<Bridge>;
  on: <K extends IpcEventName>(
    event: K,
    handler: (payload: IpcEventMap[K]) => void,
  ) => EventUnsubscribe;
}

/**
 * Selects the bridge implementation once based on runtime detection.
 * When Tauri runtime exists, dynamically loads tauriBridge and never falls back to mock.
 */
export function createBridgeController(options: BridgeControllerOptions): BridgeController {
  const usingMock = !options.isTauri;
  let mockInstance: Bridge | null = null;
  let tauriPromise: Promise<Bridge> | null = null;

  const getBridge = (): Promise<Bridge> => {
    if (usingMock) {
      if (!mockInstance) {
        mockInstance = options.createMock();
      }
      return Promise.resolve(mockInstance);
    }
    if (!tauriPromise) {
      tauriPromise = options.loadTauriBridge();
    }
    return tauriPromise;
  };

  const on = <K extends IpcEventName>(
    event: K,
    handler: (payload: IpcEventMap[K]) => void,
  ): EventUnsubscribe => {
    if (usingMock) {
      if (!mockInstance) {
        mockInstance = options.createMock();
      }
      return mockInstance.on(event, handler);
    }

    let disposed = false;
    let realUnsub: EventUnsubscribe | null = null;

    void getBridge()
      .then((bridge) => {
        if (disposed) {
          return;
        }
        realUnsub = bridge.on(event, handler);
      })
      .catch((err: unknown) => {
        console.error(`[bridge] Failed to attach listener for "${event}":`, err);
      });

    return () => {
      disposed = true;
      if (realUnsub) {
        realUnsub();
        realUnsub = null;
      }
    };
  };

  return {
    isMockBridge: () => usingMock,
    getBridge,
    on,
  };
}

const defaultController = createBridgeController({
  isTauri: hasTauriRuntime(),
  loadTauriBridge: () => import('./tauriBridge').then((mod) => mod.createTauriBridge()),
  createMock: () => createMockBridge(),
});

export function isMockBridge(): boolean {
  return defaultController.isMockBridge();
}

export function on<K extends IpcEventName>(
  event: K,
  handler: (payload: IpcEventMap[K]) => void,
): EventUnsubscribe {
  return defaultController.on(event, handler);
}

// App
export const getAppInfo = (): Promise<AppInfo> =>
  defaultController.getBridge().then((b) => b.getAppInfo());
export const showMainWindow = (req: ShowMainWindowRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.showMainWindow(req));
export const hideMainWindow = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.hideMainWindow());
export const setOnboardingActive = (req: SetOnboardingActiveRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.setOnboardingActive(req));
export const openSettings = (req: OpenSettingsRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.openSettings(req));
export const hideSettings = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.hideSettings());
export const openExternalUrl = (req: OpenExternalUrlRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.openExternalUrl(req));
export const openPath = (req: OpenPathRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.openPath(req));
export const openWindowsMicrophoneSettings = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.openWindowsMicrophoneSettings());
export const restartApp = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.restartApp());
export const quitApp = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.quitApp());

// Recorder & Dictation
export const getDictationState = (): Promise<DictationState> =>
  defaultController.getBridge().then((b) => b.getDictationState());
export const startDictation = (req: StartDictationRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.startDictation(req));
export const stopDictation = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.stopDictation());
export const cancelDictation = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.cancelDictation());
export const retryDictation = (req: RetryDictationRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.retryDictation(req));
export const dismissDictationFeedback = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.dismissDictationFeedback());
export const setRecorderPassthrough = (req: SetRecorderPassthroughRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.setRecorderPassthrough(req));
export const resizeRecorder = (req: ResizeRecorderRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.resizeRecorder(req));

// Language picker
export const openLanguagePicker = (req: OpenLanguagePickerRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.openLanguagePicker(req));
export const closeLanguagePicker = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.closeLanguagePicker());
export const selectTargetLanguage = (req: SelectTargetLanguageRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.selectTargetLanguage(req));

// Toast notice
export const dismissToastNotice = (req: DismissToastNoticeRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.dismissToastNotice(req));
export const undoHotWord = (req: UndoHotWordRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.undoHotWord(req));

// Settings
export const getSettings = (): Promise<Settings> =>
  defaultController.getBridge().then((b) => b.getSettings());
export const updateSettings = (req: UpdateSettingsRequest): Promise<Settings> =>
  defaultController.getBridge().then((b) => b.updateSettings(req));
export const updateHotkeys = (req: UpdateHotkeysRequest): Promise<Settings> =>
  defaultController.getBridge().then((b) => b.updateHotkeys(req));
export const beginHotkeyCapture = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.beginHotkeyCapture());
export const endHotkeyCapture = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.endHotkeyCapture());
export const setHistoryRetention = (req: SetHistoryRetentionRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.setHistoryRetention(req));

// Devices
export const listInputDevices = (): Promise<InputDevice[]> =>
  defaultController.getBridge().then((b) => b.listInputDevices());
export const startMicTest = (req: StartMicTestRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.startMicTest(req));
export const stopMicTest = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.stopMicTest());
export const readMicTestAudio = (req: ReadMicTestAudioRequest): Promise<MicTestAudio> =>
  defaultController.getBridge().then((b) => b.readMicTestAudio(req));
export const checkMicrophone = (): Promise<TestResult> =>
  defaultController.getBridge().then((b) => b.checkMicrophone());

// History
export const listHistory = (req: ListHistoryRequest): Promise<Page<HistoryItem>> =>
  defaultController.getBridge().then((b) => b.listHistory(req));
export const getHistory = (req: GetHistoryRequest): Promise<HistoryDetail> =>
  defaultController.getBridge().then((b) => b.getHistory(req));
export const deleteHistory = (req: DeleteHistoryRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.deleteHistory(req));
export const clearHistory = (req: ClearHistoryRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.clearHistory(req));
export const exportHistoryDocx = (req: ExportHistoryDocxRequest): Promise<PathResult> =>
  defaultController.getBridge().then((b) => b.exportHistoryDocx(req));
export const saveHistoryAudio = (req: SaveHistoryAudioRequest): Promise<PathResult> =>
  defaultController.getBridge().then((b) => b.saveHistoryAudio(req));

// Hot words / Dictionary
export const listHotWords = (req: ListHotWordsRequest): Promise<Page<HotWord>> =>
  defaultController.getBridge().then((b) => b.listHotWords(req));
export const addHotWords = (req: AddHotWordsRequest): Promise<HotWordImportResult> =>
  defaultController.getBridge().then((b) => b.addHotWords(req));
export const updateHotWord = (req: UpdateHotWordRequest): Promise<HotWord> =>
  defaultController.getBridge().then((b) => b.updateHotWord(req));
export const deleteHotWords = (req: DeleteHotWordsRequest): Promise<void> =>
  defaultController.getBridge().then((b) => b.deleteHotWords(req));
export const importHotWordsFile = (req: ImportHotWordsFileRequest): Promise<HotWordImportResult> =>
  defaultController.getBridge().then((b) => b.importHotWordsFile(req));

// Usage
export const getUsageOverview = (req: GetUsageOverviewRequest): Promise<UsageOverview> =>
  defaultController.getBridge().then((b) => b.getUsageOverview(req));
export const getUsageHeatmap = (req: GetUsageHeatmapRequest): Promise<HeatmapDay[]> =>
  defaultController.getBridge().then((b) => b.getUsageHeatmap(req));

// Diagnostics
export const listLogs = (req: ListLogsRequest): Promise<LogEntry[]> =>
  defaultController.getBridge().then((b) => b.listLogs(req));
export const clearLogView = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.clearLogView());
export const openLogDir = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.openLogDir());
export const exportLogs = (): Promise<PathResult> =>
  defaultController.getBridge().then((b) => b.exportLogs());
export const getConnectionDiagnostics = (): Promise<ConnectionDiagnostics> =>
  defaultController.getBridge().then((b) => b.getConnectionDiagnostics());
export const testAsrConnection = (): Promise<TestResult> =>
  defaultController.getBridge().then((b) => b.testAsrConnection());
export const testLlmConnection = (): Promise<TestResult> =>
  defaultController.getBridge().then((b) => b.testLlmConnection());
export const previewMicrophoneSwitchNotification = (): Promise<void> =>
  defaultController.getBridge().then((b) => b.previewMicrophoneSwitchNotification());
