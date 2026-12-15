import { X } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type WheelEvent,
} from 'react';
import { dismissToastNotice, isMockBridge, on, undoHotWord } from '../../bridge';
import { useSettings } from '../../hooks/useSettings';
import { useI18n } from '../../i18n';
import type { HotWordToastPayload, ToastNoticeShowPayload } from '../../types/ipc';
import './toast-notice.css';

const DEFAULT_HOT_WORD_DURATION_MS = 3000;
const SINGLE_WORD_MIN_WIDTH = 328;
const SINGLE_WORD_MAX_WIDTH = 352;
const SINGLE_WORD_BASE_CHARS = 6;
const SINGLE_WORD_CHAR_STEP = 14;
const DEFAULT_TOAST_WINDOW_WIDTH = 360;
const DEFAULT_TOAST_WINDOW_HEIGHT = 96;
const LIST_ROW_HEIGHT_PX = 32;

interface ActiveToast {
  key: number;
  payload: ToastNoticeShowPayload;
  autoHide: boolean;
  demoPreview: boolean;
  totalMs: number;
  remainingMs: number;
}

function computeSingleWordToastWidth(word: string): number {
  const charCount = Array.from(word).length;
  return Math.min(
    SINGLE_WORD_MAX_WIDTH,
    SINGLE_WORD_MIN_WIDTH + Math.max(0, charCount - SINGLE_WORD_BASE_CHARS) * SINGLE_WORD_CHAR_STEP,
  );
}

function buildDemoToast(): ActiveToast | null {
  if (!isMockBridge() || typeof window === 'undefined') {
    return null;
  }

  const params = new URLSearchParams(window.location.search);
  const demo = params.get('demo');
  if (!demo) {
    return null;
  }

  const autoHide = params.get('autohide') === '1';

  if (demo === 'typingHint') {
    return {
      key: 1,
      payload: {
        kind: 'typingHint',
        hotkey: '',
        dismissible: true,
      },
      autoHide: false,
      demoPreview: true,
      totalMs: 0,
      remainingMs: 0,
    };
  }

  if (demo === 'hotWord' || demo === 'hotWordLong' || demo === 'hotWordMulti' || demo === 'hotWordScroll') {
    let words: HotWordToastPayload['words'];
    if (demo === 'hotWordMulti') {
      words = [
        { id: 'mock-hw-3', word: 'Tauri' },
        { id: 'mock-hw-2', word: 'TypeScript' },
      ];
    } else if (demo === 'hotWordScroll') {
      words = [
        { id: 'mock-hw-1', word: 'Tauri' },
        { id: 'mock-hw-2', word: 'TypeScript' },
        { id: 'mock-hw-3', word: 'WebSocket' },
        { id: 'mock-hw-4', word: 'Playwright' },
        { id: 'mock-hw-5', word: 'Rustacean' },
      ];
    } else if (demo === 'hotWordLong') {
      words = [{ id: 'mock-hw-long', word: 'VoiceDictation' }];
    } else {
      words = [{ id: 'mock-hw-3', word: 'Tauri' }];
    }

    const payload: HotWordToastPayload = {
      kind: 'hotWord',
      words,
      durationMs: DEFAULT_HOT_WORD_DURATION_MS,
    };

    return {
      key: 1,
      payload,
      autoHide,
      demoPreview: true,
      totalMs: DEFAULT_HOT_WORD_DURATION_MS,
      remainingMs: DEFAULT_HOT_WORD_DURATION_MS,
    };
  }

  return null;
}

interface CountdownCloseButtonProps {
  label: string;
  showProgress: boolean;
  animated: boolean;
  durationMs: number;
  countdownKey: number;
  onDismiss: () => void;
}

function CountdownCloseButton({
  label,
  showProgress,
  animated,
  durationMs,
  countdownKey,
  onDismiss,
}: CountdownCloseButtonProps) {
  const ringStyle = {
    '--vd-toast-duration': `${durationMs}ms`,
  } as CSSProperties;

  return (
    <button
      type="button"
      className="vd-toast-hotword-close"
      onClick={onDismiss}
      aria-label={label}
      title={label}
      data-testid="toast-dismiss-btn"
    >
      <svg
        key={countdownKey}
        className="vd-toast-countdown"
        width="20"
        height="20"
        viewBox="0 0 20 20"
        aria-hidden="true"
        data-testid="toast-countdown-ring"
        style={ringStyle}
      >
        <circle className="vd-toast-countdown__track" cx="10" cy="10" r="9.25" pathLength={1} />
        {showProgress ? (
          <circle
            className={`vd-toast-countdown__progress ${
              animated
                ? 'vd-toast-countdown__progress--animated'
                : 'vd-toast-countdown__progress--preview'
            }`}
            cx="10"
            cy="10"
            r="9.25"
            pathLength={1}
          />
        ) : null}
      </svg>
      <X className="vd-toast-hotword-close__icon" size={10} strokeWidth={1.6} aria-hidden="true" />
    </button>
  );
}

export function Root() {
  const { t, formatHotkey } = useI18n();
  const { settings } = useSettings();
  const title = t('toastNotice.windowTitle');

  const keyCounterRef = useRef(1);
  const cardRef = useRef<HTMLElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);
  const lastReportedSizeRef = useRef<{ width: number; height: number } | null>(null);

  const [toast, setToast] = useState<ActiveToast | null>(() => buildDemoToast());
  const [hoverPaused, setHoverPaused] = useState(false);
  const [focusPaused, setFocusPaused] = useState(false);
  const [hasMoreBelow, setHasMoreBelow] = useState(false);

  const paused = hoverPaused || focusPaused;

  useEffect(() => {
    document.title = title;
  }, [title]);

  useEffect(() => {
    const unlisten = on('toast-notice:show', (payload) => {
      keyCounterRef.current += 1;
      const nextKey = keyCounterRef.current;

      if (payload.kind === 'hotWord') {
        const rawDuration = Number(payload.durationMs);
        const durationMs =
          Number.isFinite(rawDuration) && rawDuration >= 0
            ? rawDuration
            : DEFAULT_HOT_WORD_DURATION_MS;
        const autoHide = durationMs > 0;
        setToast({
          key: nextKey,
          payload,
          autoHide,
          demoPreview: false,
          totalMs: durationMs,
          remainingMs: durationMs,
        });
      } else {
        setToast({
          key: nextKey,
          payload,
          autoHide: false,
          demoPreview: false,
          totalMs: 0,
          remainingMs: 0,
        });
      }
      setHoverPaused(false);
      setFocusPaused(false);
    });

    return () => {
      unlisten();
    };
  }, []);

  const toastKind = toast?.payload.kind ?? null;
  const isAutoHide = Boolean(toast?.autoHide);

  useEffect(() => {
    if (!toastKind || !isAutoHide || paused) {
      return undefined;
    }

    const intervalMs = 50;
    const timer = window.setInterval(() => {
      setToast((prev) => {
        if (!prev || !prev.autoHide) {
          return prev;
        }
        const nextRemaining = prev.remainingMs - intervalMs;
        if (nextRemaining <= 0) {
          void dismissToastNotice({ kind: prev.payload.kind });
          return null;
        }
        return { ...prev, remainingMs: nextRemaining };
      });
    }, intervalMs);

    return () => {
      window.clearInterval(timer);
    };
  }, [toastKind, isAutoHide, paused]);

  const hotWordCount = toast?.payload.kind === 'hotWord' ? toast.payload.words.length : 0;

  // Report native window size to follow content height (especially multi-word hot-word toasts).
  useEffect(() => {
    if (isMockBridge()) {
      return undefined;
    }

    let cancelled = false;
    let rafId = 0;

    const reportWindowSize = (width: number, height: number) => {
      const prev = lastReportedSizeRef.current;
      if (prev && prev.width === width && prev.height === height) {
        return;
      }
      lastReportedSizeRef.current = { width, height };
      void import('@tauri-apps/api/window')
        .then(({ getCurrentWindow, LogicalSize }) => {
          if (cancelled) {
            return undefined;
          }
          return getCurrentWindow().setSize(new LogicalSize(width, height));
        })
        .catch(() => {
          // Ignore resize errors when running outside a full Tauri window host.
        });
    };

    const syncFromCard = () => {
      if (cancelled) {
        return;
      }
      if (!toast) {
        reportWindowSize(DEFAULT_TOAST_WINDOW_WIDTH, DEFAULT_TOAST_WINDOW_HEIGHT);
        return;
      }
      const el = cardRef.current;
      if (!el) {
        return;
      }
      const rect = el.getBoundingClientRect();
      const verticalPadding = toast.payload.kind === 'typingHint' ? 20 : 24;
      const nextWidth = Math.max(DEFAULT_TOAST_WINDOW_WIDTH, Math.ceil(rect.width) + 24);
      const nextHeight = Math.max(
        DEFAULT_TOAST_WINDOW_HEIGHT,
        Math.ceil(rect.height) + verticalPadding,
      );
      reportWindowSize(nextWidth, nextHeight);
    };

    rafId = window.requestAnimationFrame(syncFromCard);

    const cardEl = cardRef.current;
    let observer: ResizeObserver | null = null;
    if (cardEl && typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(() => {
        syncFromCard();
      });
      observer.observe(cardEl);
    }

    return () => {
      cancelled = true;
      window.cancelAnimationFrame(rafId);
      observer?.disconnect();
    };
  }, [toast, hotWordCount]);

  const updateHasMoreBelow = useCallback(() => {
    const el = listRef.current;
    if (!el) {
      setHasMoreBelow(false);
      return;
    }
    setHasMoreBelow(el.scrollHeight - el.clientHeight - el.scrollTop > 1);
  }, []);

  useLayoutEffect(() => {
    if (hotWordCount <= 1) {
      return undefined;
    }

    const frameId = window.requestAnimationFrame(() => {
      updateHasMoreBelow();
    });
    const el = listRef.current;
    if (!el || typeof ResizeObserver === 'undefined') {
      return () => {
        window.cancelAnimationFrame(frameId);
      };
    }

    const observer = new ResizeObserver(() => {
      updateHasMoreBelow();
    });
    observer.observe(el);

    return () => {
      window.cancelAnimationFrame(frameId);
      observer.disconnect();
    };
  }, [toast?.key, hotWordCount, updateHasMoreBelow]);

  const handleListWheel = useCallback((event: WheelEvent<HTMLDivElement>) => {
    const el = event.currentTarget;
    if (el.scrollHeight <= el.clientHeight) {
      return;
    }
    event.preventDefault();
    let deltaY = event.deltaY;
    if (event.deltaMode === 1) {
      deltaY *= LIST_ROW_HEIGHT_PX;
    } else if (event.deltaMode === 2) {
      deltaY *= el.clientHeight;
    }
    el.scrollTop += deltaY;
    setHasMoreBelow(el.scrollHeight - el.clientHeight - el.scrollTop > 1);
  }, []);

  const handleDismiss = useCallback(() => {
    if (!toast) {
      return;
    }
    void dismissToastNotice({ kind: toast.payload.kind });
    setToast(null);
  }, [toast]);

  const handleUndoSingle = useCallback((id: string) => {
    void undoHotWord({ id });
    setToast((prev) => {
      if (!prev || prev.payload.kind !== 'hotWord') {
        return prev;
      }
      const remaining = prev.payload.words.filter((item) => item.id !== id);
      if (remaining.length === 0) {
        void dismissToastNotice({ kind: 'hotWord' });
        return null;
      }
      return {
        ...prev,
        payload: {
          ...prev.payload,
          words: remaining,
        },
      };
    });
  }, []);

  const handleHotWordBlur = useCallback((event: FocusEvent<HTMLElement>) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
      setFocusPaused(false);
    }
  }, []);

  const typingHotkey = useMemo(() => {
    if (!toast || toast.payload.kind !== 'typingHint') {
      return '';
    }
    if (toast.payload.hotkey.trim().length > 0) {
      return toast.payload.hotkey;
    }
    return formatHotkey(settings?.hotkeys.dictate[0] ?? ['RightAlt']);
  }, [toast, settings, formatHotkey]);

  const hotkeyParts = useMemo(
    () =>
      typingHotkey
        .split('+')
        .map((part) => part.trim())
        .filter((part) => part.length > 0),
    [typingHotkey],
  );

  const hotWordPayload =
    toast?.payload.kind === 'hotWord' && toast.payload.words.length > 0 ? toast.payload : null;
  const singleHotWord =
    hotWordPayload && hotWordPayload.words.length === 1 ? hotWordPayload.words[0] : null;
  const showMoreFade = hotWordCount > 1 && hasMoreBelow;

  const mainClassName =
    toast?.payload.kind === 'typingHint'
      ? 'vd-window-toast-notice vd-window-toast-notice--typing'
      : hotWordPayload
        ? 'vd-window-toast-notice vd-window-toast-notice--hotword'
        : 'vd-window-toast-notice';

  return (
    <main className={mainClassName} data-window="toast-notice">
      <h1 className="vd-sr-only">{title}</h1>

      {toast?.payload.kind === 'typingHint' ? (
        <section
          ref={cardRef}
          className="vd-toast-typing-card"
          role="status"
          aria-live="polite"
          data-notice-hit=""
          data-testid="toast-typing-hint"
        >
          <span className="vd-toast-typing-copy">
            <span className="vd-toast-typing-segment">{t('toastNotice.typingHintPrefix')}</span>
            <span className="vd-toast-typing-hotkey">
              {hotkeyParts.map((part, idx) => (
                <span key={`${part}-${idx}`} className="vd-toast-typing-key-group">
                  {idx > 0 ? (
                    <span className="vd-toast-typing-plus" aria-hidden="true">
                      +
                    </span>
                  ) : null}
                  <kbd className="vd-toast-typing-key">{part}</kbd>
                </span>
              ))}
            </span>
            <span className="vd-toast-typing-segment">{t('toastNotice.typingHintSuffix')}</span>
          </span>

          <button
            type="button"
            className="vd-toast-typing-close"
            onClick={handleDismiss}
            aria-label={t('toastNotice.dismissTip')}
            title={t('toastNotice.dismissTip')}
            data-testid="toast-dismiss-btn"
          >
            <svg width="7" height="7" viewBox="0 0 8 8" aria-hidden="true">
              <path
                d="M1.25 1.25L6.75 6.75M6.75 1.25L1.25 6.75"
                stroke="currentColor"
                strokeWidth="0.9"
                strokeLinecap="round"
              />
            </svg>
          </button>
        </section>
      ) : null}

      {hotWordPayload && toast ? (
        <section
          ref={cardRef}
          className={`vd-toast-hotword-card ${
            singleHotWord ? 'vd-toast-hotword-card--single' : 'vd-toast-hotword-card--multiple'
          }${paused ? ' is-paused' : ''}`}
          style={
            singleHotWord
              ? { width: `${computeSingleWordToastWidth(singleHotWord.word)}px` }
              : undefined
          }
          role="status"
          aria-live="polite"
          data-notice-hit=""
          data-testid="toast-hotword"
          data-variant={singleHotWord ? 'single' : 'multiple'}
          data-paused={paused ? 'true' : 'false'}
          onMouseEnter={() => setHoverPaused(true)}
          onMouseLeave={() => setHoverPaused(false)}
          onFocus={() => setFocusPaused(true)}
          onBlur={handleHotWordBlur}
        >
          {singleHotWord ? (
            <div className="vd-toast-hotword-row vd-toast-hotword-row--single">
              <div className="vd-toast-hotword-single-content">
                <span
                  className="vd-toast-hotword-message"
                  title={t('toastNotice.hotWordSingle', { word: singleHotWord.word })}
                >
                  {t('toastNotice.hotWordSingle', { word: singleHotWord.word })}
                </span>
                <button
                  type="button"
                  className="vd-toast-hotword-undo"
                  onClick={() => handleUndoSingle(singleHotWord.id)}
                  aria-label={t('toastNotice.undoWord', { word: singleHotWord.word })}
                  data-testid={`toast-undo-${singleHotWord.id}`}
                >
                  {t('toastNotice.undo')}
                </button>
              </div>
              <CountdownCloseButton
                label={t('toastNotice.dismiss')}
                showProgress={toast.autoHide || (toast.demoPreview && toast.totalMs > 0)}
                animated={toast.autoHide}
                durationMs={toast.totalMs}
                countdownKey={toast.key}
                onDismiss={handleDismiss}
              />
            </div>
          ) : (
            <>
              <div className="vd-toast-hotword-header">
                <span
                  className="vd-toast-hotword-title"
                  title={t('toastNotice.hotWordMultiple', { count: hotWordPayload.words.length })}
                >
                  {t('toastNotice.hotWordMultiple', { count: hotWordPayload.words.length })}
                </span>
                <CountdownCloseButton
                  label={t('toastNotice.dismiss')}
                  showProgress={toast.autoHide || (toast.demoPreview && toast.totalMs > 0)}
                  animated={toast.autoHide}
                  durationMs={toast.totalMs}
                  countdownKey={toast.key}
                  onDismiss={handleDismiss}
                />
              </div>

              <div
                className={`vd-toast-hotword-list-frame${
                  showMoreFade ? ' vd-toast-hotword-list-frame--has-more' : ''
                }`}
                data-has-more={showMoreFade ? 'true' : 'false'}
              >
                <div
                  ref={listRef}
                  className="vd-toast-hotword-list"
                  onScroll={updateHasMoreBelow}
                  onWheel={handleListWheel}
                  data-testid="toast-hotword-list"
                >
                  {hotWordPayload.words.map((entry) => (
                    <div key={entry.id} className="vd-toast-hotword-row">
                      <span
                        className="vd-toast-hotword-word"
                        title={t('toastNotice.hotWordItem', { word: entry.word })}
                      >
                        {t('toastNotice.hotWordItem', { word: entry.word })}
                      </span>
                      <button
                        type="button"
                        className="vd-toast-hotword-undo"
                        onClick={() => handleUndoSingle(entry.id)}
                        aria-label={t('toastNotice.undoWord', { word: entry.word })}
                        data-testid={`toast-undo-${entry.id}`}
                      >
                        {t('toastNotice.undo')}
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}
        </section>
      ) : null}
    </main>
  );
}
