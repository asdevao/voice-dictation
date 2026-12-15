import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  AppInfo,
  ConnectionDiagnostics,
  DictationState,
  HeatmapDay,
  HistoryDetail,
  HistoryItem,
  HotWord,
  HotWordImportResult,
  InputDevice,
  IpcEventMap,
  IpcEventName,
  LogEntry,
  MicTestAudio,
  Page,
  PathResult,
  Settings,
  TestResult,
  UsageOverview,
} from '../types/ipc';
import type { Bridge, EventUnsubscribe } from './types';

export function createTauriBridge(): Bridge {
  return {
    // App
    getAppInfo: () => invoke<AppInfo>('get_app_info'),
    showMainWindow: (req) => invoke<void>('show_main_window', { req }),
    hideMainWindow: () => invoke<void>('hide_main_window'),
    setOnboardingActive: (req) => invoke<void>('set_onboarding_active', { req }),
    openSettings: (req) => invoke<void>('open_settings', { req }),
    hideSettings: () => invoke<void>('hide_settings'),
    openExternalUrl: (req) => invoke<void>('open_external_url', { req }),
    openPath: (req) => invoke<void>('open_path', { req }),
    openWindowsMicrophoneSettings: () => invoke<void>('open_windows_microphone_settings'),
    restartApp: () => invoke<void>('restart_app'),
    quitApp: () => invoke<void>('quit_app'),

    // Recorder & Dictation
    getDictationState: () => invoke<DictationState>('get_dictation_state'),
    startDictation: (req) => invoke<void>('start_dictation', { req }),
    stopDictation: () => invoke<void>('stop_dictation'),
    cancelDictation: () => invoke<void>('cancel_dictation'),
    retryDictation: (req) => invoke<void>('retry_dictation', { req }),
    dismissDictationFeedback: () => invoke<void>('dismiss_dictation_feedback'),
    setRecorderPassthrough: (req) => invoke<void>('set_recorder_passthrough', { req }),
    resizeRecorder: (req) => invoke<void>('resize_recorder', { req }),

    // Language picker
    openLanguagePicker: (req) => invoke<void>('open_language_picker', { req }),
    closeLanguagePicker: () => invoke<void>('close_language_picker'),
    selectTargetLanguage: (req) => invoke<void>('select_target_language', { req }),

    // Toast notice
    dismissToastNotice: (req) => invoke<void>('dismiss_toast_notice', { req }),
    undoHotWord: (req) => invoke<void>('undo_hot_word', { req }),

    // Settings
    getSettings: () => invoke<Settings>('get_settings'),
    updateSettings: (req) => invoke<Settings>('update_settings', { req }),
    updateHotkeys: (req) => invoke<Settings>('update_hotkeys', { req }),
    beginHotkeyCapture: () => invoke<void>('begin_hotkey_capture'),
    endHotkeyCapture: () => invoke<void>('end_hotkey_capture'),
    setHistoryRetention: (req) => invoke<void>('set_history_retention', { req }),

    // Devices
    listInputDevices: () => invoke<InputDevice[]>('list_input_devices'),
    startMicTest: (req) => invoke<void>('start_mic_test', { req }),
    stopMicTest: () => invoke<void>('stop_mic_test'),
    readMicTestAudio: (req) => invoke<MicTestAudio>('read_mic_test_audio', { req }),
    checkMicrophone: () => invoke<TestResult>('check_microphone'),

    // History
    listHistory: (req) => invoke<Page<HistoryItem>>('list_history', { req }),
    getHistory: (req) => invoke<HistoryDetail>('get_history', { req }),
    deleteHistory: (req) => invoke<void>('delete_history', { req }),
    clearHistory: (req) => invoke<void>('clear_history', { req }),
    exportHistoryDocx: (req) => invoke<PathResult>('export_history_docx', { req }),
    saveHistoryAudio: (req) => invoke<PathResult>('save_history_audio', { req }),

    // Hot words / Dictionary
    listHotWords: (req) => invoke<Page<HotWord>>('list_hot_words', { req }),
    addHotWords: (req) => invoke<HotWordImportResult>('add_hot_words', { req }),
    updateHotWord: (req) => invoke<HotWord>('update_hot_word', { req }),
    deleteHotWords: (req) => invoke<void>('delete_hot_words', { req }),
    importHotWordsFile: (req) => invoke<HotWordImportResult>('import_hot_words_file', { req }),

    // Usage
    getUsageOverview: (req) => invoke<UsageOverview>('get_usage_overview', { req }),
    getUsageHeatmap: (req) => invoke<HeatmapDay[]>('get_usage_heatmap', { req }),

    // Diagnostics
    listLogs: (req) => invoke<LogEntry[]>('list_logs', { req }),
    clearLogView: () => invoke<void>('clear_log_view'),
    openLogDir: () => invoke<void>('open_log_dir'),
    exportLogs: () => invoke<PathResult>('export_logs'),
    getConnectionDiagnostics: () => invoke<ConnectionDiagnostics>('get_connection_diagnostics'),
    testAsrConnection: () => invoke<TestResult>('test_asr_connection'),
    testLlmConnection: () => invoke<TestResult>('test_llm_connection'),
    previewMicrophoneSwitchNotification: () =>
      invoke<void>('preview_microphone_switch_notification'),

    // Events
    on<K extends IpcEventName>(
      event: K,
      handler: (payload: IpcEventMap[K]) => void,
    ): EventUnsubscribe {
      let active = true;
      let unlistenFn: (() => void) | null = null;

      void listen<IpcEventMap[K]>(event, (evt) => {
        if (active) {
          handler(evt.payload);
        }
      })
        .then((unlisten) => {
          if (!active) {
            unlisten();
          } else {
            unlistenFn = unlisten;
          }
        })
        .catch((err: unknown) => {
          console.error(`[tauriBridge] Failed to listen to event "${event}":`, err);
        });

      return () => {
        active = false;
        if (unlistenFn) {
          unlistenFn();
          unlistenFn = null;
        }
      };
    },
  };
}
