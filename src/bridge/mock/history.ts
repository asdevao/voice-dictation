import type {
  ClearHistoryRequest,
  DeleteHistoryRequest,
  ExportHistoryDocxRequest,
  GetHistoryRequest,
  HistoryDetail,
  HistoryItem,
  ListHistoryRequest,
  Page,
  PathResult,
  SaveHistoryAudioRequest,
} from '../../types/ipc';
import { createIpcError, type MockStore } from './store';

function toHistoryItem(detail: HistoryDetail): HistoryItem {
  const { audioPath: _audioPath, ...item } = detail;
  return item;
}

export function createMockHistoryDomain(store: MockStore) {
  return {
    async listHistory(req: ListHistoryRequest): Promise<Page<HistoryItem>> {
      const normalizedQuery = req.query.trim().toLowerCase();
      const filtered = store
        .getHistoryList()
        .filter((item) => {
          if (req.mode !== 'all' && item.mode !== req.mode) {
            return false;
          }
          if (!normalizedQuery) {
            return true;
          }
          return (
            item.sourceText.toLowerCase().includes(normalizedQuery) ||
            item.resultText.toLowerCase().includes(normalizedQuery)
          );
        })
        .sort((a, b) => b.createdAt - a.createdAt);

      const offset = req.cursor ? Number.parseInt(req.cursor, 10) : 0;
      const safeOffset = Number.isFinite(offset) && offset >= 0 ? offset : 0;
      const limit = Math.max(1, req.limit);
      const slice = filtered.slice(safeOffset, safeOffset + limit);
      const nextOffset = safeOffset + slice.length;

      return {
        items: slice.map(toHistoryItem),
        nextCursor: nextOffset < filtered.length ? String(nextOffset) : null,
      };
    },

    async getHistory(req: GetHistoryRequest): Promise<HistoryDetail> {
      const found = store.getHistoryList().find((item) => item.id === req.id);
      if (!found) {
        throw createIpcError('notFound', `History item not found: ${req.id}`);
      }
      return found;
    },

    async deleteHistory(req: DeleteHistoryRequest): Promise<void> {
      const idSet = new Set(req.ids);
      const remaining = store.getHistoryList().filter((item) => !idSet.has(item.id));
      store.setHistoryList(remaining);
      store.appendLog('info', 'mock::history', `Deleted ${req.ids.length} history item(s).`);
    },

    async clearHistory(req: ClearHistoryRequest): Promise<void> {
      if (req.mode === 'all') {
        store.setHistoryList([]);
      } else {
        const remaining = store.getHistoryList().filter((item) => item.mode !== req.mode);
        store.setHistoryList(remaining);
      }
      store.appendLog('info', 'mock::history', `Cleared history (mode=${req.mode}).`);
    },

    async exportHistoryDocx(req: ExportHistoryDocxRequest): Promise<PathResult> {
      if (req.ids.length === 0) {
        return { path: null };
      }
      store.appendLog('info', 'mock::history', `Exported ${req.ids.length} history item(s) to DOCX.`);
      return { path: 'C:\\MockExports\\VoiceDictation-history.docx' };
    },

    async saveHistoryAudio(req: SaveHistoryAudioRequest): Promise<PathResult> {
      const found = store.getHistoryList().find((item) => item.id === req.id);
      if (!found || !found.hasAudio) {
        throw createIpcError('audioNotFound', `Audio file unavailable for history item: ${req.id}`);
      }
      store.appendLog('info', 'mock::history', `Saved audio for ${req.id}.`);
      return { path: `C:\\MockExports\\${req.id}.wav` };
    },
  };
}
