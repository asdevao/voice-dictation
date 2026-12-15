import {
  Activity,
  AlertCircle,
  Cloud,
  Earth,
  Info,
  Keyboard,
  Loader2,
  Settings as SettingsIcon,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { hideSettings, on } from '../../bridge';
import { WindowControls } from '../../components';
import { useSettings } from '../../hooks/useSettings';
import { useI18n, type I18nKey } from '../../i18n';
import type {
  HotkeyConfig,
} from '../../types/ipc';
import { MicTestDialog } from './MicTestDialog';
import { AboutTab } from './tabs/AboutTab';
import { DiagnosticsTab } from './tabs/DiagnosticsTab';
import { GeneralTab } from './tabs/GeneralTab';
import { PermissionsTab } from './tabs/PermissionsTab';
import { ServicesTab } from './tabs/ServicesTab';
import { ShortcutsTab } from './tabs/ShortcutsTab';
import {
  formatSettingsError,
  isSettingsTabId,
  type SaveFeedbackState,
  type SettingsPatch,
  type SettingsTabId,
} from './types';
import './settings.css';

interface NavItem {
  id: SettingsTabId;
  labelKey: I18nKey;
  icon: typeof SettingsIcon;
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: 'general', labelKey: 'settings.tab.general', icon: SettingsIcon },
  { id: 'shortcuts', labelKey: 'settings.tab.shortcuts', icon: Keyboard },
  { id: 'permissions', labelKey: 'settings.tab.permissions', icon: Earth },
  { id: 'services', labelKey: 'settings.tab.services', icon: Cloud },
  { id: 'diagnostics', labelKey: 'settings.tab.diagnostics', icon: Activity },
  { id: 'about', labelKey: 'settings.tab.about', icon: Info },
];

function getInitialTab(): SettingsTabId {
  if (typeof window === 'undefined') {
    return 'general';
  }
  const params = new URLSearchParams(window.location.search);
  const requested = params.get('tab');
  return isSettingsTabId(requested) ? requested : 'general';
}

export function Root() {
  const { settings, loading, updateSettings, updateHotkeys } = useSettings();
  const { t } = useI18n();

  const [activeTab, setActiveTab] = useState<SettingsTabId>(getInitialTab);
  const [feedback, setFeedback] = useState<SaveFeedbackState>({ kind: 'idle' });
  const feedbackTimerRef = useRef<number | null>(null);
  const contentRef = useRef<HTMLElement | null>(null);

  const title = t('settings.windowTitle');

  useEffect(() => {
    document.title = title;
  }, [title]);

  const clearFeedbackTimer = useCallback(() => {
    if (feedbackTimerRef.current !== null) {
      window.clearTimeout(feedbackTimerRef.current);
      feedbackTimerRef.current = null;
    }
  }, []);

  const clearFeedback = useCallback(() => {
    clearFeedbackTimer();
    setFeedback({ kind: 'idle' });
  }, [clearFeedbackTimer]);

  const showError = useCallback(
    (message: string) => {
      clearFeedbackTimer();
      setFeedback({ kind: 'error', message });
      feedbackTimerRef.current = window.setTimeout(() => {
        setFeedback({ kind: 'idle' });
        feedbackTimerRef.current = null;
      }, 4800);
    },
    [clearFeedbackTimer],
  );

  useEffect(() => clearFeedbackTimer, [clearFeedbackTimer]);

  // Listen to backend/main-window `settings:select-tab` navigation events
  useEffect(() => {
    const unlisten = on('settings:select-tab', (payload) => {
      if (isSettingsTabId(payload.tab)) {
        setActiveTab(payload.tab);
      }
    });
    return () => {
      unlisten();
    };
  }, []);

  const handleSelectTab = (tab: SettingsTabId) => {
    setActiveTab(tab);
    if (contentRef.current) {
      contentRef.current.scrollTop = 0;
    }
  };

  const [micTestOpen, setMicTestOpen] = useState(false);

  const handleOpenMicTest = useCallback(() => {
    setMicTestOpen(true);
  }, []);

  const handleCloseMicTest = useCallback(() => {
    setMicTestOpen(false);
  }, []);

  const handlePatch = useCallback(
    async (patch: SettingsPatch): Promise<boolean> => {
      clearFeedbackTimer();
      setFeedback({ kind: 'saving' });
      try {
        await updateSettings(patch);
        clearFeedback();
        return true;
      } catch (err) {
        showError(formatSettingsError(err, t));
        return false;
      }
    },
    [clearFeedback, clearFeedbackTimer, showError, t, updateSettings],
  );

  const handleSaveHotkeys = useCallback(
    async (next: HotkeyConfig): Promise<boolean> => {
      clearFeedbackTimer();
      setFeedback({ kind: 'saving' });
      try {
        await updateHotkeys(next);
        clearFeedback();
        return true;
      } catch (err) {
        const msg = formatSettingsError(err, t);
        showError(msg);
        throw err;
      }
    },
    [clearFeedback, clearFeedbackTimer, showError, t, updateHotkeys],
  );

  const renderTabContent = () => {
    if (loading || !settings) {
      return (
        <div className="settings-loading" role="status" aria-live="polite">
          <Loader2 size={20} className="settings-spin" aria-hidden="true" />
          <span>{t('settings.loading')}</span>
        </div>
      );
    }

    switch (activeTab) {
      case 'general':
        return (
          <GeneralTab
            settings={settings}
            onPatch={async (patch) => {
              await handlePatch(patch);
            }}
            onOpenMicTest={handleOpenMicTest}
          />
        );
      case 'shortcuts':
        return (
          <ShortcutsTab
            hotkeys={settings.hotkeys}
            onSaveHotkeys={handleSaveHotkeys}
          />
        );
      case 'permissions':
        return <PermissionsTab />;
      case 'services':
        return (
          <ServicesTab
            settings={settings}
            onPatch={handlePatch}
            onReportError={showError}
          />
        );
      case 'diagnostics':
        return <DiagnosticsTab onReportError={showError} />;
      case 'about':
        return <AboutTab />;
      default:
        return null;
    }
  };

  return (
    <main className="settings-shell" data-window="settings">
      <WindowControls variant="settings" onClose={() => void hideSettings()} />

      <div className="settings-body">
        <aside className="settings-sidebar">
          <nav
            className="settings-nav"
            aria-label={t('settings.nav.ariaLabel')}
          >
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const selected = activeTab === item.id;
              const label = t(item.labelKey);
              return (
                <button
                  key={item.id}
                  type="button"
                  aria-current={selected ? 'page' : undefined}
                  aria-label={label}
                  title={label}
                  data-testid={`settings-nav-${item.id}`}
                  className={`settings-nav__item${selected ? ' is-active' : ''}`}
                  onClick={() => handleSelectTab(item.id)}
                >
                  <Icon
                    size={20}
                    strokeWidth={1.5}
                    className="settings-nav__icon"
                    aria-hidden="true"
                  />
                  <span className="settings-nav__label">{label}</span>
                </button>
              );
            })}
          </nav>
        </aside>

        <section
          ref={contentRef}
          className="settings-content"
          aria-label={t(`settings.tab.${activeTab}` as I18nKey)}
        >
          {renderTabContent()}
        </section>
      </div>

      <MicTestDialog
        open={micTestOpen}
        deviceId={settings?.inputDeviceId ?? null}
        onClose={handleCloseMicTest}
      />

      {feedback.kind !== 'idle' ? (
        <div
          className={`settings-feedback settings-feedback--${feedback.kind}`}
          role={feedback.kind === 'error' ? 'alert' : 'status'}
          aria-live="polite"
          data-testid="settings-save-feedback"
        >
          {feedback.kind === 'saving' ? (
            <>
              <Loader2 size={14} className="settings-spin" aria-hidden="true" />
              <span>{feedback.message ?? t('settings.status.saving')}</span>
            </>
          ) : (
            <>
              <AlertCircle size={14} aria-hidden="true" />
              <span>{feedback.message}</span>
            </>
          )}
        </div>
      ) : null}
    </main>
  );
}
