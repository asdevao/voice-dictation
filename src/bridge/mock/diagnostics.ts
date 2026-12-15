import type {
  ConnectionDiagnostics,
  ListLogsRequest,
  LogEntry,
  PathResult,
  TestResult,
} from '../../types/ipc';
import type { MockStore } from './store';

export const MOCK_NOTIFICATION_PREVIEW_DELAY_MS = 200;

export function createMockDiagnosticsDomain(store: MockStore) {
  return {
    async listLogs(req: ListLogsRequest): Promise<LogEntry[]> {
      const logs = store.getLogs();
      const limit = Math.max(1, req.limit);
      return logs.slice(-limit);
    },

    async clearLogView(): Promise<void> {
      store.clearLogs();
    },

    async openLogDir(): Promise<void> {
      store.appendLog('debug', 'mock::diagnostics', 'Requested to open log directory.');
    },

    async exportLogs(): Promise<PathResult> {
      store.appendLog('info', 'mock::diagnostics', 'Exported diagnostic logs.');
      return { path: 'C:\\MockExports\\VoiceDictation-logs.txt' };
    },

    async getConnectionDiagnostics(): Promise<ConnectionDiagnostics> {
      return {
        lastConnectMs: 142,
        firstInterimMs: 280,
        reconnectCount: 0,
        pendingAudioBytes: 0,
        lastError: null,
      };
    },

    async testAsrConnection(): Promise<TestResult> {
      store.appendLog('info', 'mock::diagnostics', 'Executed mock ASR connection test.');
      return {
        ok: true,
        code: 'ok',
        message: 'Mock ASR connection succeeded.',
        elapsedMs: 120,
      };
    },

    async testLlmConnection(): Promise<TestResult> {
      const settings = store.getSettings();
      if (!settings.llm.baseUrl.trim()) {
        return {
          ok: false,
          code: 'llmNotConfigured',
          message: 'LLM base URL is not configured.',
          elapsedMs: 5,
        };
      }
      store.appendLog('info', 'mock::diagnostics', 'Executed mock LLM connection test.');
      return {
        ok: true,
        code: 'ok',
        message: 'Mock LLM connection succeeded.',
        elapsedMs: 185,
      };
    },

    async previewMicrophoneSwitchNotification(): Promise<void> {
      await new Promise<void>((resolve) => {
        setTimeout(resolve, MOCK_NOTIFICATION_PREVIEW_DELAY_MS);
      });
      store.appendLog(
        'info',
        'mock::diagnostics',
        'Sent mock microphone switch test notification.',
      );
    },
  };
}
