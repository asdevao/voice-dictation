import { useCallback, useEffect, useRef, useState } from 'react';
import {
  cancelDictation,
  dismissDictationFeedback,
  isMockBridge,
  resizeRecorder,
  setRecorderPassthrough,
  startDictation,
  stopDictation,
} from '../../bridge';
import { useDictationState } from '../../hooks/useDictationState';
import { useSettings } from '../../hooks/useSettings';
import { useI18n } from '../../i18n';
import type { DictationHints, Mode } from '../../types/ipc';
import { FeedbackBanner, type HintKind } from './FeedbackBanner';
import { feedbackHasAction, resolvePasteKey } from './helpers';
import { LiveTranscriptPanel } from './LiveTranscriptPanel';
import { Notice } from './Notice';
import { RecordingCapsule } from './RecordingCapsule';
import { ResultCard } from './ResultCard';
import { TranslateTargetBar } from './TranslateTargetBar';
import './recorder.css';

const NO_HINTS: DictationHints = {
  quietVoice: false,
  networkUnstable: false,
  uploadSlow: false,
  finishTip: false,
  shortcutTip: false,
  durationWarning: false,
  reconnecting: false,
};

/** Minimum footprint of the content area (px): the capsule plus the room stacked above it. */
const MIN_SURFACE_WIDTH = 265;
const MIN_SURFACE_HEIGHT = 134;
/** Transparent margin reported around the content: 56 px on every side. */
const REPORTED_MARGIN = 112;

const NETWORK_HINT_AUTO_HIDE_MS = 5000;
const FINISH_TIP_AUTO_HIDE_MS = 5000;
const SHORTCUT_TIP_AUTO_HIDE_MS = 3200;

interface MockUrlOptions {
  autostart: Mode | null;
  showDemoControls: boolean;
  forceLivePreview: boolean;
}

function readMockUrlOptions(): MockUrlOptions {
  if (!isMockBridge() || typeof window === 'undefined') {
    return { autostart: null, showDemoControls: false, forceLivePreview: false };
  }
  const params = new URLSearchParams(window.location.search);
  const rawAuto = params.get('autostart');
  const autostart: Mode | null =
    rawAuto === 'dictate' || rawAuto === 'translate' ? rawAuto : null;
  const showDemoControls = params.get('demo') === 'controls';
  const forceLivePreview = params.get('live') === '1';
  return { autostart, showDemoControls, forceLivePreview };
}

/** Dismisses a hint by itself once it has been visible for `delayMs`. */
function useHintAutoDismiss(
  kind: HintKind,
  active: boolean,
  dismissed: boolean,
  delayMs: number,
  onDismiss: (kind: HintKind) => void,
): void {
  useEffect(() => {
    if (!active || dismissed) {
      return;
    }
    const timer = setTimeout(() => onDismiss(kind), delayMs);
    return () => {
      clearTimeout(timer);
    };
  }, [kind, active, dismissed, delayMs, onDismiss]);
}

export function Root() {
  const { settings } = useSettings();
  const { state } = useDictationState();
  const { t } = useI18n();
  const title = t('recorder.windowTitle');

  const [mockOptions] = useState<MockUrlOptions>(() => readMockUrlOptions());
  const [dismissedHints, setDismissedHints] = useState<Partial<Record<HintKind, string>>>({});
  const [pasteNoticeDismissed, setPasteNoticeDismissed] = useState<string | null>(null);
  const [pointerHovering, setPointerHovering] = useState(false);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const hoverCountRef = useRef(0);
  const passthroughRef = useRef(true);
  const lastSizeRef = useRef<{ width: number; height: number } | null>(null);
  const resizeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    document.title = title;
  }, [title]);

  // Optional mock auto-start for browser/Playwright preview (?autostart=dictate|translate)
  useEffect(() => {
    if (!mockOptions.autostart) {
      return;
    }
    void startDictation({ mode: mockOptions.autostart, source: 'card' });
  }, [mockOptions.autostart]);

  const syncPassthrough = useCallback((passthrough: boolean) => {
    if (passthroughRef.current === passthrough) {
      return;
    }
    passthroughRef.current = passthrough;
    void setRecorderPassthrough({ passthrough });
  }, []);

  const handleInteractiveEnter = useCallback(() => {
    hoverCountRef.current += 1;
    setPointerHovering(true);
    syncPassthrough(false);
  }, [syncPassthrough]);

  const handleInteractiveLeave = useCallback(() => {
    hoverCountRef.current = Math.max(0, hoverCountRef.current - 1);
    if (hoverCountRef.current === 0) {
      setPointerHovering(false);
      syncPassthrough(true);
    }
  }, [syncPassthrough]);

  const phase = state?.phase ?? 'idle';
  const sessionId = state?.sessionId ?? 'active';
  const result = state?.result ?? null;
  const feedback = state?.feedback ?? null;
  const hints = state?.hints;
  const mode = state?.mode ?? 'dictate';
  const isActiveRecording =
    phase === 'connecting' || phase === 'recording' || phase === 'reconnecting';

  // Reset passthrough whenever recorder becomes idle
  useEffect(() => {
    if (!state || state.phase === 'idle') {
      hoverCountRef.current = 0;
      syncPassthrough(true);
    }
  }, [state, syncPassthrough]);

  // Escape cancels active recording or dismisses completed card/feedback
  useEffect(() => {
    if (!state || state.phase === 'idle') {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') {
        return;
      }
      if (
        state.phase === 'connecting' ||
        state.phase === 'recording' ||
        state.phase === 'reconnecting'
      ) {
        event.preventDefault();
        void cancelDictation();
      } else if (
        state.phase === 'done' ||
        state.phase === 'failed' ||
        state.phase === 'cancelled'
      ) {
        event.preventDefault();
        void dismissDictationFeedback();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [state]);

  const showLiveTranscript = Boolean(
    settings?.showLiveTranscript || mockOptions.forceLivePreview,
  );
  const liveText = state && state.mode === 'translate' ? state.translatePreview : (state?.transcript ?? '');
  const showLivePanel = Boolean(
    state &&
      showLiveTranscript &&
      (isActiveRecording || phase === 'processing') &&
      liveText.trim().length > 0,
  );

  const hasPasteFallback = Boolean(state?.paste && state.paste.status !== 'pasted');
  const matchesResultDisplay = Boolean(
    result &&
      ((settings?.resultDisplay === 'dictation' && result.kind === 'dictation') ||
        (settings?.resultDisplay === 'translation' && result.kind === 'translation')),
  );
  const showResultCard = Boolean(
    phase === 'done' && result !== null && (hasPasteFallback || matchesResultDisplay),
  );

  const pasteNoticeKey =
    showResultCard && state && state.paste && state.paste.status !== 'pasted'
      ? resolvePasteKey(state.paste)
      : null;
  const showPasteNotice = pasteNoticeKey !== null && pasteNoticeDismissed !== sessionId;

  const hasFeedbackNotice = Boolean(
    feedback &&
      !(feedback.code === 'pasteFallback' && showPasteNotice) &&
      (feedbackHasAction(feedback) ||
        !(phase === 'failed' || phase === 'cancelled' || (phase === 'done' && !result))),
  );

  const durationWarning = Boolean(hints?.durationWarning);

  const quietActive = Boolean(hints?.quietVoice && !showLiveTranscript && phase === 'recording');
  const networkActive = Boolean(hints?.networkUnstable || hints?.uploadSlow);
  const finishActive = Boolean(hints?.finishTip && isActiveRecording);
  const shortcutActive = Boolean(hints?.shortcutTip && isActiveRecording);

  const dismissHint = useCallback(
    (kind: HintKind) => {
      setDismissedHints((prev) => ({ ...prev, [kind]: sessionId }));
    },
    [sessionId],
  );

  const hintDismissed = (kind: HintKind) => dismissedHints[kind] === sessionId;

  const hasHintNotice = Boolean(
    (networkActive && !hintDismissed('network')) ||
      (finishActive && !hintDismissed('finish')) ||
      (shortcutActive && !hintDismissed('shortcut')),
  );
  const hasNetworkNotice = Boolean(
    showPasteNotice ||
      (networkActive && !hintDismissed('network')) ||
      (hasFeedbackNotice && feedback && !feedbackHasAction(feedback)),
  );
  const showFeedbackBanner = hasFeedbackNotice || hasHintNotice;
  const anyNoticeActive = Boolean(showFeedbackBanner || showPasteNotice);

  // Translate target language bar: inside the preview once text arrives, otherwise above the capsule.
  const showTargetBar = Boolean(
    state &&
      state.mode === 'translate' &&
      isActiveRecording &&
      !(phase === 'recording' && durationWarning) &&
      !finishActive &&
      !quietActive,
  );

  const showCapsule = Boolean(
    state &&
      phase !== 'idle' &&
      !(phase === 'failed' && feedbackHasAction(feedback)),
  );

  useHintAutoDismiss('network', networkActive, hintDismissed('network'), NETWORK_HINT_AUTO_HIDE_MS, dismissHint);
  useHintAutoDismiss('finish', finishActive, hintDismissed('finish'), FINISH_TIP_AUTO_HIDE_MS, dismissHint);
  useHintAutoDismiss('shortcut', shortcutActive, hintDismissed('shortcut'), SHORTCUT_TIP_AUTO_HIDE_MS, dismissHint);

  // Auto-hide completed compact capsule (1.6s), result card (5s), or feedback banner
  useEffect(() => {
    if (!state || pointerHovering) {
      return;
    }

    let delayMs: number | null = null;
    if (state.feedback && state.feedback.autoHideMs > 0) {
      delayMs = state.feedback.autoHideMs;
    } else if (state.phase === 'done' && showResultCard) {
      delayMs = 5000;
    } else if (state.phase === 'done' && !showResultCard) {
      delayMs = 1600;
    } else if (state.phase === 'cancelled') {
      delayMs = 1500;
    }

    if (delayMs === null) {
      return;
    }

    const timer = setTimeout(() => {
      void dismissDictationFeedback();
    }, delayMs);

    return () => {
      clearTimeout(timer);
    };
  }, [state, showResultCard, pointerHovering]);

  // Measure the content area and report the window size to the native side.
  // The area keeps a 265x134 footprint when only the capsule is visible, so the
  // report is `max(265, contentWidth) + 112` by `max(134, contentHeight) + 112`.
  useEffect(() => {
    const el = stageRef.current;
    if (!el) {
      return;
    }

    const reportSize = () => {
      const rect = el.getBoundingClientRect();
      const width = Math.ceil(Math.max(MIN_SURFACE_WIDTH, rect.width) + REPORTED_MARGIN);
      const measuredHeight = rect.height > 0 ? rect.height : MIN_SURFACE_HEIGHT;
      const height = Math.ceil(measuredHeight + REPORTED_MARGIN);
      const prev = lastSizeRef.current;
      if (prev && prev.width === width && prev.height === height) {
        return;
      }
      lastSizeRef.current = { width, height };
      void resizeRecorder({ width, height });
    };

    reportSize();

    if (typeof ResizeObserver === 'undefined') {
      return;
    }

    const observer = new ResizeObserver(() => {
      if (resizeTimerRef.current !== null) {
        clearTimeout(resizeTimerRef.current);
      }
      resizeTimerRef.current = setTimeout(() => {
        resizeTimerRef.current = null;
        reportSize();
      }, 40);
    });

    observer.observe(el);

    return () => {
      observer.disconnect();
      if (resizeTimerRef.current !== null) {
        clearTimeout(resizeTimerRef.current);
        resizeTimerRef.current = null;
      }
    };
  }, [state?.phase, anyNoticeActive, hasNetworkNotice, showResultCard, showLivePanel, showTargetBar, quietActive]);

  const handleStop = useCallback(() => {
    void stopDictation();
  }, []);

  const handleCancel = useCallback(() => {
    void cancelDictation();
  }, []);

  const handleDismissFeedback = useCallback(() => {
    void dismissDictationFeedback();
  }, []);

  const hintState = {
    network: hintDismissed('network'),
    finish: hintDismissed('finish'),
    shortcut: hintDismissed('shortcut'),
  };

  return (
    <main
      className={['vd-window-recorder', showLivePanel ? 'vd-window-recorder--live' : '']
        .filter(Boolean)
        .join(' ')}
      data-window="recorder"
    >
      <h1 className="vd-sr-only">{title}</h1>

      {mockOptions.showDemoControls ? (
        <aside
          className="vd-recorder-demo-bar"
          aria-label={t('common.runtime.mockNotice')}
          onMouseEnter={handleInteractiveEnter}
          onMouseLeave={handleInteractiveLeave}
        >
          <button
            type="button"
            className="vd-recorder-demo-bar__btn"
            onClick={() => void startDictation({ mode: 'dictate', source: 'card' })}
            data-testid="recorder-demo-dictate"
          >
            {t('recorder.demo.startDictate')}
          </button>
          <button
            type="button"
            className="vd-recorder-demo-bar__btn"
            onClick={() => void startDictation({ mode: 'translate', source: 'card' })}
            data-testid="recorder-demo-translate"
          >
            {t('recorder.demo.startTranslate')}
          </button>
          {isActiveRecording ? (
            <>
              <button
                type="button"
                className="vd-recorder-demo-bar__btn"
                onClick={handleStop}
                data-testid="recorder-demo-stop"
              >
                {t('recorder.demo.stop')}
              </button>
              <button
                type="button"
                className="vd-recorder-demo-bar__btn"
                onClick={handleCancel}
                data-testid="recorder-demo-cancel"
              >
                {t('recorder.demo.cancel')}
              </button>
            </>
          ) : null}
        </aside>
      ) : null}

      <div
        ref={stageRef}
        className={[
          'vd-recorder-surface',
          anyNoticeActive ? 'vd-recorder-surface--with-notice' : '',
          hasNetworkNotice ? 'vd-recorder-surface--with-network-notice' : '',
          showLivePanel ? 'vd-recorder-surface--with-live' : '',
        ]
          .filter(Boolean)
          .join(' ')}
      >
        {phase !== 'idle' && state ? (
          <>
            {showFeedbackBanner ? (
              <FeedbackBanner
                feedback={hasFeedbackNotice ? feedback : null}
                hints={hints ?? NO_HINTS}
                mode={mode}
                hotkeys={settings?.hotkeys}
                dismissedHints={hintState}
                onDismissFeedback={handleDismissFeedback}
                onDismissHint={dismissHint}
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
              />
            ) : null}

            {showPasteNotice && pasteNoticeKey ? (
              <Notice
                tone="warning"
                network
                closeLabel={t('recorder.action.dismiss')}
                onClose={() => setPasteNoticeDismissed(sessionId)}
                testId="recorder-paste-status"
                dismissTestId="recorder-paste-dismiss"
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
              >
                <p className="vd-notice__message">{t(pasteNoticeKey)}</p>
              </Notice>
            ) : null}

            {showResultCard && result ? (
              <ResultCard
                hint={
                  result.kind === 'translation'
                    ? t('recorder.result.translationTitle')
                    : t('recorder.result.dictationTitle')
                }
                hintTone={hasPasteFallback ? 'warning' : 'normal'}
                label={t('recorder.result.label')}
                closeLabel={t('recorder.action.dismissResult')}
                tone={result.kind === 'translation' ? 'translate' : 'dictate'}
                kind={result.kind}
                onDismiss={handleDismissFeedback}
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
                testId="recorder-result-card"
                dismissTestId="recorder-result-dismiss"
              >
                <p className="vd-result-card__text" data-testid="recorder-result-text">
                  {result.text}
                </p>
              </ResultCard>
            ) : null}

            {quietActive && !hintDismissed('quiet') ? (
              <ResultCard
                hint={t('recorder.hint.quietVoiceTitle')}
                hintTone="warning"
                label={t('recorder.hint.quietVoiceTitle')}
                closeLabel={t('recorder.action.dismissTip')}
                onDismiss={() => dismissHint('quiet')}
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
                testId="recorder-quiet-card"
                dismissTestId="recorder-quiet-dismiss"
              >
                <p className="vd-result-card__text">{t('recorder.hint.quietVoiceDesc')}</p>
              </ResultCard>
            ) : null}

            {showLivePanel ? (
              <LiveTranscriptPanel
                mode={mode}
                transcript={state.transcript}
                translatePreview={state.translatePreview}
                durationWarning={durationWarning}
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
              >
                {showTargetBar ? (
                  <TranslateTargetBar
                    variant="embedded"
                    targetLanguage={settings?.targetLanguage ?? 'en'}
                    onPointerEnter={handleInteractiveEnter}
                    onPointerLeave={handleInteractiveLeave}
                  />
                ) : null}
              </LiveTranscriptPanel>
            ) : null}

            {showTargetBar && !showLivePanel ? (
              <TranslateTargetBar
                targetLanguage={settings?.targetLanguage ?? 'en'}
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
              />
            ) : null}

            {showCapsule ? (
              <RecordingCapsule
                state={state}
                variant={showResultCard ? 'copy' : 'status'}
                onPointerEnter={handleInteractiveEnter}
                onPointerLeave={handleInteractiveLeave}
              />
            ) : null}
          </>
        ) : null}
      </div>
    </main>
  );
}
