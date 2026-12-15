import { useCallback, useEffect, useState } from 'react';
import {
  getSettings,
  on,
  setHistoryRetention as bridgeSetHistoryRetention,
  updateHotkeys as bridgeUpdateHotkeys,
  updateSettings as bridgeUpdateSettings,
} from '../bridge';
import { setLanguage } from '../i18n';
import { applyTheme } from '../theme';
import type { HistoryRetention, HotkeyConfig, Settings } from '../types/ipc';

export interface UseSettingsResult {
  settings: Settings | null;
  loading: boolean;
  error: unknown;
  updateSettings: (patch: Partial<Settings>) => Promise<Settings>;
  updateHotkeys: (hotkeys: HotkeyConfig) => Promise<Settings>;
  setHistoryRetention: (value: HistoryRetention) => Promise<void>;
}

function applyAppearance(settings: Settings): void {
  applyTheme(settings.theme);
  setLanguage(settings.uiLanguage);
}

export function useSettings(): UseSettingsResult {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    let active = true;

    const unlisten = on('settings:changed', (next) => {
      if (!active) return;
      applyAppearance(next);
      setSettings(next);
      setLoading(false);
    });

    void getSettings()
      .then((loaded) => {
        if (!active) return;
        applyAppearance(loaded);
        setSettings(loaded);
        setError(null);
      })
      .catch((err: unknown) => {
        if (!active) return;
        setError(err);
      })
      .finally(() => {
        if (active) {
          setLoading(false);
        }
      });

    return () => {
      active = false;
      unlisten();
    };
  }, []);

  const updateSettings = useCallback(async (patch: Partial<Settings>): Promise<Settings> => {
    const updated = await bridgeUpdateSettings({ patch });
    applyAppearance(updated);
    setSettings(updated);
    return updated;
  }, []);

  const updateHotkeys = useCallback(async (hotkeys: HotkeyConfig): Promise<Settings> => {
    const updated = await bridgeUpdateHotkeys({ hotkeys });
    applyAppearance(updated);
    setSettings(updated);
    return updated;
  }, []);

  const setHistoryRetention = useCallback(async (value: HistoryRetention): Promise<void> => {
    await bridgeSetHistoryRetention({ value });
  }, []);

  return {
    settings,
    loading,
    error,
    updateSettings,
    updateHotkeys,
    setHistoryRetention,
  };
}
