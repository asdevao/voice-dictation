import type {
  HotkeyBinding,
  Settings,
  SetHistoryRetentionRequest,
  UpdateHotkeysRequest,
  UpdateSettingsRequest,
} from '../../types/ipc';
import { createIpcError, type MockStore } from './store';

function serializeBinding(binding: HotkeyBinding): string {
  return [...binding].sort().join('+');
}

function validateHotkeys(hotkeys: UpdateHotkeysRequest['hotkeys']): void {
  const seenGlobal = new Set<string>();
  const groups: HotkeyBinding[][] = [hotkeys.dictate, hotkeys.translate];

  for (const bindings of groups) {
    if (bindings.length < 1 || bindings.length > 3) {
      throw createIpcError('invalidHotkey', 'Each action must define 1 to 3 hotkey bindings.');
    }
    const seenAction = new Set<string>();
    for (const binding of bindings) {
      if (binding.length < 1) {
        throw createIpcError('invalidHotkey', 'Hotkey binding cannot be empty.');
      }
      if (binding.length > 3) {
        throw createIpcError('tooManyKeys', 'Hotkey binding accepts at most 3 keys.');
      }
      const normalized = serializeBinding(binding);
      if (seenAction.has(normalized)) {
        throw createIpcError('duplicateBinding', 'Duplicate hotkey binding within the same action.');
      }
      if (seenGlobal.has(normalized)) {
        throw createIpcError('duplicateHotkey', 'Hotkey binding conflicts with another action.');
      }
      seenAction.add(normalized);
      seenGlobal.add(normalized);
    }
  }
}

export function createMockSettingsDomain(store: MockStore) {
  let capturingHotkeys = false;

  return {
    async getSettings(): Promise<Settings> {
      return store.getSettings();
    },

    async updateSettings(req: UpdateSettingsRequest): Promise<Settings> {
      if ('hotkeys' in req.patch && req.patch.hotkeys !== undefined) {
        throw createIpcError(
          'invalidSettingsPatch',
          'hotkeys must be updated through update_hotkeys.',
        );
      }
      const current = store.getSettings();
      const next: Settings = {
        ...current,
        ...req.patch,
        asr: req.patch.asr ? { ...current.asr, ...req.patch.asr } : current.asr,
        llm: req.patch.llm ? { ...current.llm, ...req.patch.llm } : current.llm,
        finishTipShown: req.patch.finishTipShown
          ? { ...current.finishTipShown, ...req.patch.finishTipShown }
          : current.finishTipShown,
      };
      store.appendLog('info', 'mock::settings', 'Updated settings.');
      return store.setSettings(next);
    },

    async updateHotkeys(req: UpdateHotkeysRequest): Promise<Settings> {
      validateHotkeys(req.hotkeys);
      const current = store.getSettings();
      const next: Settings = {
        ...current,
        hotkeys: {
          dictate: req.hotkeys.dictate.map((binding) => [...binding]),
          translate: req.hotkeys.translate.map((binding) => [...binding]),
        },
      };
      store.appendLog('info', 'mock::settings', 'Updated hotkeys.');
      return store.setSettings(next);
    },

    async beginHotkeyCapture(): Promise<void> {
      capturingHotkeys = true;
      store.appendLog('debug', 'mock::settings', 'Hotkey capture started.');
    },

    async endHotkeyCapture(): Promise<void> {
      if (capturingHotkeys) {
        capturingHotkeys = false;
        store.appendLog('debug', 'mock::settings', 'Hotkey capture ended.');
      }
    },

    async setHistoryRetention(req: SetHistoryRetentionRequest): Promise<void> {
      const current = store.getSettings();
      const next: Settings = {
        ...current,
        historyRetention: req.value,
      };

      if (req.value === '1' || req.value === '7' || req.value === '30') {
        const days = Number(req.value);
        const cutoff = Date.now() - days * 86_400_000;
        const retained = store.getHistoryList().filter((item) => item.createdAt >= cutoff);
        store.setHistoryList(retained);
      }

      store.appendLog('info', 'mock::settings', `History retention set to ${req.value}.`);
      store.setSettings(next);
    },
  };
}
