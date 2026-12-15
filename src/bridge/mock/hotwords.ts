import type {
  AddHotWordsRequest,
  DeleteHotWordsRequest,
  HotWord,
  HotWordImportFailure,
  HotWordImportResult,
  ImportHotWordsFileRequest,
  ListHotWordsRequest,
  Page,
  UpdateHotWordRequest,
} from '../../types/ipc';
import { createIpcError, type MockStore } from './store';

export function createMockHotWordsDomain(store: MockStore) {
  function insertWords(words: string[], source: 'manual' | 'import'): HotWordImportResult {
    const existing = store.getHotWordsList();
    const existingLower = new Set(existing.map((item) => item.word.toLowerCase()));
    const addedItems: HotWord[] = [];
    const failed: HotWordImportFailure[] = [];
    let duplicated = 0;

    words.forEach((raw, idx) => {
      const trimmed = raw.trim();
      if (!trimmed) {
        failed.push({ line: idx + 1, word: raw, reason: 'emptyWord' });
        return;
      }
      if (trimmed.length > 64) {
        failed.push({ line: idx + 1, word: trimmed, reason: 'wordTooLong' });
        return;
      }
      const key = trimmed.toLowerCase();
      if (existingLower.has(key)) {
        duplicated += 1;
        return;
      }
      existingLower.add(key);
      addedItems.push({
        id: store.nextId('mock-hw'),
        word: trimmed,
        source,
        createdAt: Date.now() + idx,
        editable: true,
      });
    });

    if (addedItems.length > 0) {
      store.setHotWordsList([...addedItems, ...existing]);
    }

    return {
      total: words.length,
      added: addedItems.length,
      duplicated,
      failed,
    };
  }

  return {
    async listHotWords(req: ListHotWordsRequest): Promise<Page<HotWord>> {
      const normalizedQuery = req.query.trim().toLowerCase();
      const filtered = store
        .getHotWordsList()
        .filter((item) => {
          if (req.source === 'manual' && item.source !== 'manual' && item.source !== 'import') {
            return false;
          }
          if (req.source === 'auto' && item.source !== 'auto') {
            return false;
          }
          if (!normalizedQuery) {
            return true;
          }
          return item.word.toLowerCase().includes(normalizedQuery);
        })
        .sort((a, b) => b.createdAt - a.createdAt);

      const offset = req.cursor ? Number.parseInt(req.cursor, 10) : 0;
      const safeOffset = Number.isFinite(offset) && offset >= 0 ? offset : 0;
      const limit = Math.max(1, req.limit);
      const slice = filtered.slice(safeOffset, safeOffset + limit);
      const nextOffset = safeOffset + slice.length;

      return {
        items: slice,
        nextCursor: nextOffset < filtered.length ? String(nextOffset) : null,
      };
    },

    async addHotWords(req: AddHotWordsRequest): Promise<HotWordImportResult> {
      const result = insertWords(req.words, 'manual');
      store.appendLog('info', 'mock::hotwords', `Added ${result.added} hot word(s).`);
      return result;
    },

    async updateHotWord(req: UpdateHotWordRequest): Promise<HotWord> {
      const trimmed = req.word.trim();
      if (!trimmed) {
        throw createIpcError('emptyWord', 'Hot word cannot be empty.');
      }
      const list = store.getHotWordsList();
      const index = list.findIndex((item) => item.id === req.id);
      if (index === -1) {
        throw createIpcError('notFound', `Hot word not found: ${req.id}`);
      }
      const duplicate = list.some(
        (item) => item.id !== req.id && item.word.toLowerCase() === trimmed.toLowerCase(),
      );
      if (duplicate) {
        throw createIpcError('duplicateHotWord', `Hot word already exists: ${trimmed}`);
      }
      const updated: HotWord = { ...list[index], word: trimmed };
      list[index] = updated;
      store.setHotWordsList(list);
      return updated;
    },

    async deleteHotWords(req: DeleteHotWordsRequest): Promise<void> {
      const idSet = new Set(req.ids);
      const remaining = store.getHotWordsList().filter((item) => !idSet.has(item.id));
      store.setHotWordsList(remaining);
      store.appendLog('info', 'mock::hotwords', `Deleted ${req.ids.length} hot word(s).`);
    },

    async importHotWordsFile(req: ImportHotWordsFileRequest): Promise<HotWordImportResult> {
      if (!req.path.trim()) {
        throw createIpcError('invalidPath', 'Import path is required.');
      }
      const result = insertWords(['WebView2', 'WASAPI', 'Vitest'], 'import');
      store.appendLog('info', 'mock::hotwords', `Imported hot words from ${req.path}.`);
      return result;
    },
  };
}
