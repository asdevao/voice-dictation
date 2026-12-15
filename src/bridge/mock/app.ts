import type {
  AppInfo,
  DismissToastNoticeRequest,
  OpenExternalUrlRequest,
  OpenLanguagePickerRequest,
  OpenPathRequest,
  OpenSettingsRequest,
  SelectTargetLanguageRequest,
  SetOnboardingActiveRequest,
  ShowMainWindowRequest,
  UndoHotWordRequest,
} from '../../types/ipc';
import { createIpcError, type MockStore } from './store';

export function createMockAppDomain(store: MockStore) {
  return {
    async getAppInfo(): Promise<AppInfo> {
      return {
        name: 'VoiceDictation',
        version: '0.1.0-mock',
        dataDir: 'C:\\MockData\\VoiceDictation',
        logDir: 'C:\\MockData\\VoiceDictation\\logs',
      };
    },

    async setOnboardingActive(req: SetOnboardingActiveRequest): Promise<void> {
      store.appendLog('info', 'mock::app', `Onboarding active: ${String(req.active)}.`);
    },

    async showMainWindow(req: ShowMainWindowRequest): Promise<void> {
      store.emit('app:navigate', { page: req.page });
    },

    async hideMainWindow(): Promise<void> {
      store.appendLog('debug', 'mock::app', 'Main window hidden to tray.');
    },

    async openSettings(req: OpenSettingsRequest): Promise<void> {
      store.emit('settings:select-tab', { tab: req.tab });
    },

    async hideSettings(): Promise<void> {
      store.appendLog('debug', 'mock::app', 'Settings window hidden.');
    },

    async openExternalUrl(req: OpenExternalUrlRequest): Promise<void> {
      if (!/^https?:\/\//i.test(req.url)) {
        throw createIpcError('invalidUrl', 'Only http and https URLs are permitted.');
      }
      store.appendLog('info', 'mock::app', `Requested to open external URL: ${req.url}`);
    },

    async openPath(req: OpenPathRequest): Promise<void> {
      store.appendLog('info', 'mock::app', `Requested to open path: ${req.path}`);
    },

    async openWindowsMicrophoneSettings(): Promise<void> {
      store.appendLog('info', 'mock::app', 'Requested to open Windows microphone settings.');
    },

    async restartApp(): Promise<void> {
      store.appendLog('info', 'mock::app', 'Requested app restart (no-op in mock bridge).');
    },

    async quitApp(): Promise<void> {
      store.appendLog('info', 'mock::app', 'Requested app quit (no-op in mock bridge).');
    },

    async openLanguagePicker(req: OpenLanguagePickerRequest): Promise<void> {
      store.emit('language-picker:open', { anchor: req.anchor });
    },

    async closeLanguagePicker(): Promise<void> {
      store.appendLog('debug', 'mock::app', 'Language picker closed.');
    },

    async selectTargetLanguage(req: SelectTargetLanguageRequest): Promise<void> {
      const current = store.getSettings();
      store.setSettings({
        ...current,
        targetLanguage: req.code,
      });
      store.appendLog('info', 'mock::app', `Selected target language: ${req.code}`);
    },

    async dismissToastNotice(req: DismissToastNoticeRequest): Promise<void> {
      store.appendLog('debug', 'mock::app', `Dismissed toast notice: ${req.kind}`);
    },

    async undoHotWord(req: UndoHotWordRequest): Promise<void> {
      const remaining = store.getHotWordsList().filter((item) => item.id !== req.id);
      store.setHotWordsList(remaining);
      store.appendLog('info', 'mock::app', `Undid auto-added hot word: ${req.id}`);
    },
  };
}
