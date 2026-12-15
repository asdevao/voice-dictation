import { useCallback, useEffect, useRef, useState } from 'react';
import { getUsageOverview, hideMainWindow, on, openSettings } from '../../bridge';
import { WindowControls } from '../../components';
import { useDictationState } from '../../hooks/useDictationState';
import { useSettings } from '../../hooks/useSettings';
import { useI18n } from '../../i18n';
import type { MainPage, UsageOverview } from '../../types/ipc';
import { InlineFeedback } from './components/InlineFeedback';
import { OnboardingOverlay } from './components/OnboardingOverlay';
import { Sidebar } from './components/Sidebar';
import { DictionaryPage } from './pages/DictionaryPage';
import { HistoryPage } from './pages/HistoryPage';
import { HomePage } from './pages/HomePage';
import { UsagePage } from './pages/UsagePage';
import { parseInitialMainRoute, type FeedbackBannerMessage } from './types';
import './styles/base.css';
import './styles/shell.css';
import './styles/record-row.css';
import './styles/home.css';
import './styles/pages.css';
import './styles/dictionary.css';
import './styles/history.css';
import './styles/usage.css';
import './styles/onboarding.css';
import './main.css';

export function Root() {
  const { settings, loading: settingsLoading, updateSettings, setHistoryRetention } = useSettings();
  const { state: dictationState } = useDictationState();
  const { t } = useI18n();

  const [initialRoute] = useState(() => parseInitialMainRoute());
  const [activePage, setActivePage] = useState<MainPage>(initialRoute.page);
  const [pendingHistoryId, setPendingHistoryId] = useState<string | null>(null);
  const [manualOnboardingOpen, setManualOnboardingOpen] = useState(initialRoute.forceOnboarding);
  // Bumped for every replay so the overlay remounts and starts a clean session.
  const [onboardingSession, setOnboardingSession] = useState(0);
  const [dismissedAutoOnboarding, setDismissedAutoOnboarding] = useState(false);

  const [weeklyOverview, setWeeklyOverview] = useState<UsageOverview | null>(null);
  const [refreshVersion, setRefreshVersion] = useState(0);
  const [feedback, setFeedback] = useState<FeedbackBannerMessage | null>(null);
  const feedbackTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const windowTitle = t('main.windowTitle');

  useEffect(() => {
    document.title = windowTitle;
  }, [windowTitle]);

  // Listen for app:navigate IPC events (e.g. from system tray or toast notice)
  useEffect(() => {
    return on('app:navigate', (payload) => {
      setActivePage(payload.page);
    });
  }, []);

  const dictationPhase = dictationState?.phase ?? 'idle';

  // Load weekly overview for Sidebar widget
  useEffect(() => {
    let active = true;
    void getUsageOverview({ mode: 'all' })
      .then((overview) => {
        if (active) {
          setWeeklyOverview(overview);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [refreshVersion, dictationPhase]);

  useEffect(() => {
    return () => {
      if (feedbackTimerRef.current !== null) {
        clearTimeout(feedbackTimerRef.current);
      }
    };
  }, []);

  const notify = useCallback((tone: 'success' | 'info' | 'error', text: string) => {
    setFeedback({ id: Date.now(), tone, text });
    if (feedbackTimerRef.current !== null) {
      clearTimeout(feedbackTimerRef.current);
    }
    feedbackTimerRef.current = setTimeout(() => {
      setFeedback(null);
      feedbackTimerRef.current = null;
    }, 3400);
  }, []);

  const handleDataMutated = useCallback(() => {
    setRefreshVersion((prev) => prev + 1);
  }, []);

  const handleOpenSettings = useCallback(() => {
    void openSettings({ tab: 'general' }).catch(() => {});
  }, []);

  const handleOpenHistory = useCallback((recordId?: string) => {
    if (recordId) {
      setPendingHistoryId(recordId);
    }
    setActivePage('history');
  }, []);

  const handleConsumeInitialHistoryId = useCallback(() => {
    setPendingHistoryId(null);
  }, []);

  const handleCloseToTray = useCallback(() => {
    void hideMainWindow().catch(() => {});
  }, []);

  const onboardingVisible =
    Boolean(settings && dictationState) &&
    (manualOnboardingOpen ||
      (!settingsLoading && Boolean(settings && !settings.onboardingCompleted) && !dismissedAutoOnboarding));

  const handleReplayOnboarding = useCallback(() => {
    setOnboardingSession((prev) => prev + 1);
    setManualOnboardingOpen(true);
  }, []);

  const handleCloseOnboarding = useCallback(() => {
    setManualOnboardingOpen(false);
    setDismissedAutoOnboarding(true);
    setRefreshVersion((prev) => prev + 1);
  }, []);

  return (
    <main className="vd-window-main" data-window="main" data-testid="main-window">
      <h1 className="vd-sr-only">{windowTitle}</h1>

      <WindowControls variant="main" onClose={handleCloseToTray} />

      {!settings || !dictationState ? (
        <div className="vd-main-loading" role="status">
          {t('common.loading')}
        </div>
      ) : (
        <div className="vd-main-shell">
          <Sidebar
            activePage={activePage}
            onSelectPage={setActivePage}
            weeklyOverview={weeklyOverview}
            dictationState={dictationState}
            onOpenSettings={handleOpenSettings}
          />

          <div className="vd-main-stage">
            {activePage === 'home' ? (
              <HomePage
                settings={settings}
                dictationState={dictationState}
                onReplayOnboarding={handleReplayOnboarding}
                onOpenHistory={handleOpenHistory}
                onDataMutated={handleDataMutated}
                onNotify={notify}
              />
            ) : null}

            {activePage === 'history' ? (
              <HistoryPage
                settings={settings}
                initialSelectedId={pendingHistoryId}
                onConsumeInitialSelectedId={handleConsumeInitialHistoryId}
                onSetHistoryRetention={setHistoryRetention}
                refreshVersion={refreshVersion}
                onDataMutated={handleDataMutated}
                onNotify={notify}
              />
            ) : null}

            {activePage === 'usage' ? (
              <UsagePage refreshVersion={refreshVersion} onNotify={notify} />
            ) : null}

            {activePage === 'dictionary' ? <DictionaryPage onNotify={notify} /> : null}
          </div>
        </div>
      )}

      <InlineFeedback message={feedback} onDismiss={() => setFeedback(null)} />

      {settings && dictationState ? (
        <OnboardingOverlay
          key={onboardingSession}
          open={onboardingVisible}
          settings={settings}
          dictationState={dictationState}
          onUpdateSettings={updateSettings}
          onComplete={handleCloseOnboarding}
        />
      ) : null}
    </main>
  );
}
