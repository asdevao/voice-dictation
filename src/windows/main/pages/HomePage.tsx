import {
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Copy,
  Funnel,
  Languages,
  Loader2,
  Mic,
  RotateCcw,
  Search,
  TriangleAlert,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import {
  cancelDictation,
  listHistory,
  openLanguagePicker,
  retryDictation,
  startDictation,
  stopDictation,
} from '../../../bridge';
import { KeyCap } from '../../../components';
import { useI18n } from '../../../i18n';
import type { DictationState, HistoryItem, Mode, Settings } from '../../../types/ipc';
import { RecordIncompleteHint, RecordRow, type RecordRowAction } from '../components/RecordRow';
import { recordMatchesQuery } from '../recordSearch';
import {
  copyTextToClipboard,
  formatShortTime,
  getFailureLabel,
  getLanguageDisplayName,
  isSameLocalDay,
} from '../types';
import { waitForRetryToSettle } from '../retrySettle';

export interface HomePageProps {
  settings: Settings;
  dictationState: DictationState;
  onReplayOnboarding: () => void;
  onOpenHistory: (recordId?: string) => void;
  onDataMutated: () => void;
  onNotify: (tone: 'success' | 'info' | 'error', text: string) => void;
}

type TodayFilter = 'all' | Mode;

/** Number of the latest「今天」read; a slower earlier read must not overwrite the rows of a newer one. */
let todayRowsRequestId = 0;

/**
 * Reads the newest rows belonging to the local calendar day; never touches React state.
 * Returns `null` when a newer read has started in the meantime.
 */
async function readTodayRows(): Promise<HistoryItem[] | null> {
  const requestId = ++todayRowsRequestId;
  try {
    const page = await listHistory({
      mode: 'all',
      query: '',
      cursor: null,
      limit: 20,
    });
    const now = new Date();
    const todayRows = page.items.filter((item) => isSameLocalDay(item.createdAt, now));
    return todayRowsRequestId === requestId ? todayRows : null;
  } catch {
    // Non-fatal: the list keeps its previous rows.
    return null;
  }
}

function isBusyPhase(phase: DictationState['phase']): boolean {
  return (
    phase === 'connecting' || phase === 'recording' || phase === 'reconnecting' || phase === 'processing'
  );
}

function modeTitleKey(mode: Mode) {
  return mode === 'translate' ? 'main.home.translateTitle' : 'main.home.dictateTitle';
}

function modeDescKey(mode: Mode) {
  return mode === 'translate' ? 'main.home.translateDesc' : 'main.home.dictateDesc';
}

/** Closes a popover on a press outside of `root` or on Escape. */
function useDismissOnOutsidePress(
  open: boolean,
  rootRef: RefObject<HTMLElement | null>,
  onDismiss: () => void,
) {
  const dismissRef = useRef(onDismiss);
  useEffect(() => {
    dismissRef.current = onDismiss;
  }, [onDismiss]);
  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const handlePointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        dismissRef.current();
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        dismissRef.current();
      }
    };
    document.addEventListener('pointerdown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [open, rootRef]);
}

export function HomePage({
  settings,
  dictationState,
  onReplayOnboarding,
  onOpenHistory,
  onDataMutated,
  onNotify,
}: HomePageProps) {
  const { lang, t } = useI18n();
  const [contextText, setContextText] = useState('');
  const [todayItems, setTodayItems] = useState<HistoryItem[]>([]);
  const [loadingRecords, setLoadingRecords] = useState(true);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [retryingId, setRetryingId] = useState<string | null>(null);

  // Collapsible workbench (spec §3.2.4).
  const [manualOpen, setManualOpen] = useState(false);
  const [manualMode, setManualMode] = useState<Mode | null>(null);
  const [collapsedFor, setCollapsedFor] = useState<string | null>(null);
  const suppressOpenRef = useRef(false);

  //「今天」search and filter.
  const [todaySearchOpen, setTodaySearchOpen] = useState(false);
  const [todayQuery, setTodayQuery] = useState('');
  const [filterOpen, setFilterOpen] = useState(false);
  const [todayFilter, setTodayFilter] = useState<TodayFilter>('all');

  const langBtnRef = useRef<HTMLButtonElement | null>(null);
  const toolsRef = useRef<HTMLDivElement | null>(null);
  const filterAnchorRef = useRef<HTMLDivElement | null>(null);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const suppressTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useDismissOnOutsidePress(filterOpen, toolsRef, () => setFilterOpen(false));

  /** Reads the newest rows belonging to the local calendar day; never touches React state. */
  const fetchTodayRows = useCallback(async (): Promise<HistoryItem[] | null> => readTodayRows(), []);

  // Today's records follow every dictation phase change (a finished session adds a row).
  useEffect(() => {
    void fetchTodayRows().then((rows) => {
      setLoadingRecords(false);
      if (rows !== null) {
        setTodayItems(rows);
      }
    });
  }, [fetchTodayRows, dictationState.phase]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
      if (suppressTimerRef.current !== null) {
        clearTimeout(suppressTimerRef.current);
      }
    };
  }, []);

  const isBusy = isBusyPhase(dictationState.phase);

  // A session opened through the global hotkey expands the workbench by itself; a session
  // started from a mode card keeps it collapsed (spec §3.2.3 "开始并收起工作区").
  const sessionKey = dictationState.sessionId ?? `idle-${dictationState.phase}`;
  const lastSessionKeyRef = useRef(sessionKey);
  useEffect(() => {
    if (lastSessionKeyRef.current === sessionKey) {
      return;
    }
    lastSessionKeyRef.current = sessionKey;
    if (suppressTimerRef.current !== null) {
      clearTimeout(suppressTimerRef.current);
      suppressTimerRef.current = null;
    }
    if (suppressOpenRef.current) {
      suppressOpenRef.current = false;
      setCollapsedFor(sessionKey);
    } else {
      setCollapsedFor(null);
    }
  }, [sessionKey]);

  const hasStoredResult = dictationState.phase === 'done' || dictationState.phase === 'failed';
  const workbenchOpen = manualOpen || (collapsedFor !== sessionKey && (isBusy || hasStoredResult));
  // While a session runs or its result is shown, the workbench follows that session's mode: a
  // translate session started by the hotkey must show the context field even if the last card
  // click was for dictation. The manually chosen mode only applies to an idle workbench.
  const sessionMode = isBusy || hasStoredResult ? dictationState.mode : null;
  const workbenchMode: Mode = sessionMode ?? manualMode ?? 'dictate';
  const isWorkbenchBusy = isBusy && dictationState.mode === workbenchMode;

  const handleToggleMode = async (mode: Mode, origin: 'card' | 'workbench' = 'card') => {
    try {
      if (isBusy) {
        await stopDictation();
        return;
      }
      if (origin === 'card') {
        // Starting from a card collapses the workbench for the coming session.
        suppressOpenRef.current = true;
        // The flag only concerns the very next session; drop it if no session starts.
        if (suppressTimerRef.current !== null) {
          clearTimeout(suppressTimerRef.current);
        }
        suppressTimerRef.current = setTimeout(() => {
          suppressOpenRef.current = false;
          suppressTimerRef.current = null;
        }, 4000);
        setManualOpen(false);
      } else {
        setManualOpen(true);
      }
      setManualMode(mode);
      const trimmedContext = contextText.trim();
      await startDictation({
        mode,
        context: mode === 'translate' && trimmedContext ? trimmedContext : undefined,
        source: 'card',
      });
    } catch {
      suppressOpenRef.current = false;
      onNotify('error', t('main.feedback.actionFailed'));
    }
  };

  const handleCancelDictation = async () => {
    try {
      await cancelDictation();
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    }
  };

  const handleOpenLanguagePicker = () => {
    const rect = langBtnRef.current?.getBoundingClientRect();
    const anchor = rect ? { x: Math.round(rect.left), y: Math.round(rect.bottom + 6) } : null;
    void openLanguagePicker({ anchor }).catch(() => {});
  };

  const handleCopy = async (id: string, text: string) => {
    const ok = await copyTextToClipboard(text);
    if (!ok) {
      onNotify('error', t('main.feedback.copyFailed'));
      return;
    }
    setCopiedId(id);
    onNotify('success', t('main.feedback.copied'));
    if (copyTimerRef.current !== null) {
      clearTimeout(copyTimerRef.current);
    }
    copyTimerRef.current = setTimeout(() => {
      setCopiedId(null);
      copyTimerRef.current = null;
    }, 1800);
  };

  const handleRetry = async (historyId: string) => {
    setRetryingId(historyId);
    try {
      await retryDictation({ historyId });
      await waitForRetryToSettle();
      const todayRows = await fetchTodayRows();
      onDataMutated();
      // The message follows the record's real status after the retry.
      if (todayRows?.some((item) => item.id === historyId && item.status === 'failed')) {
        onNotify('error', t('main.history.retryFailed'));
      } else {
        onNotify('success', t('main.history.retrySuccess'));
      }
    } catch {
      onNotify('error', t('main.history.retryFailed'));
    } finally {
      setRetryingId(null);
    }
  };

  const dictateHotkey = settings.hotkeys.dictate[0] ?? ['RightAlt'];
  const translateHotkey = settings.hotkeys.translate[0] ?? ['RightAlt', 'RightShift'];
  const targetLangName = getLanguageDisplayName(settings.targetLanguage, lang);

  // The newest finished record fills the workbench only while no session owns it: as soon as a
  // session is running or has failed, the two columns show that session alone (spec §3.2.4).
  const sessionOwnsColumns = isBusy || dictationState.phase === 'failed';
  const latestCompleted = sessionOwnsColumns
    ? undefined
    : todayItems.find((item) => item.status === 'success' && item.resultText);
  const liveResultText =
    dictationState.phase === 'recording' || dictationState.phase === 'reconnecting'
      ? dictationState.mode === 'translate'
        ? dictationState.translatePreview
        : ''
      : '';
  const resultText =
    dictationState.result?.text || (liveResultText ? '' : latestCompleted?.resultText ?? '') || liveResultText;
  const resultMode: Mode = dictationState.result
    ? dictationState.result.kind === 'translation'
      ? 'translate'
      : 'dictate'
    : (dictationState.mode ?? 'dictate');
  const sourceText =
    dictationState.transcript ||
    (latestCompleted?.mode === resultMode && !liveResultText ? latestCompleted.sourceText : '');

  const phaseStatusText = (() => {
    switch (dictationState.phase) {
      case 'connecting':
        return t('main.home.statusConnecting');
      case 'recording':
        return t('main.home.statusRecording');
      case 'reconnecting':
        return t('main.home.statusReconnecting');
      case 'processing':
        return t('main.home.statusProcessing');
      case 'done':
        return t('main.home.statusDone');
      case 'failed':
        return dictationState.feedback?.code
          ? getFailureLabel(dictationState.feedback.code, t)
          : t('main.home.statusFailed');
      case 'cancelled':
        return t('main.home.statusCancelled');
      default:
        return t('main.home.statusIdle');
    }
  })();

  const showProcessing =
    dictationState.phase === 'processing' || dictationState.phase === 'reconnecting';

  const visibleTodayItems = todayItems.filter(
    (item) => (todayFilter === 'all' || item.mode === todayFilter) && recordMatchesQuery(item, todayQuery),
  );
  const todayIsFiltered = todayFilter !== 'all' || Boolean(todayQuery.trim());

  const renderModeCard = (mode: Mode) => {
    const isDictate = mode === 'dictate';
    const active = isBusy && dictationState.mode === mode;
    const otherActive = isBusy && dictationState.mode !== mode;
    const hotkey = isDictate ? dictateHotkey : translateHotkey;
    const Icon = isDictate ? Mic : Languages;
    const title = t(modeTitleKey(mode));
    const endKey = isDictate ? 'main.home.stopDictate' : 'main.home.stopTranslate';
    return (
      <button
        type="button"
        className={`vd-mode-card vd-mode-card--${mode} ${active ? 'is-active' : ''}`}
        aria-label={active ? t(endKey) : title}
        disabled={otherActive}
        onClick={() => void handleToggleMode(mode, 'card')}
        data-testid={isDictate ? 'home-start-dictate-btn' : 'home-start-translate-btn'}
      >
        <span className="vd-mode-card__identity">
          <span className="vd-mode-card__icon" aria-hidden="true">
            <Icon size={20} strokeWidth={1.9} />
          </span>
          <span className="vd-mode-card__copy">
            <strong>{title}</strong>
            {active ? (
              <span className="vd-mode-card__status" data-testid="home-dictation-status">
                {phaseStatusText}
              </span>
            ) : (
              <span>{t(modeDescKey(mode))}</span>
            )}
          </span>
        </span>
        <KeyCap
          keys={hotkey}
          tone={isDictate ? 'blue' : 'green'}
          pressed={active}
          className="vd-mode-card__keys"
        />
      </button>
    );
  };

  return (
    <div className="vd-home" data-testid="page-home">
      <div className={`vd-home__dashboard ${workbenchOpen ? 'is-workbench-open' : ''}`}>
        <header className="vd-home-intro">
          <p className="vd-home-intro__title">
            <span>{t('main.home.pressLabel')}</span>
            <KeyCap keys={dictateHotkey} size="xs" className="vd-home-intro__keys" />
            <span className="vd-home-intro__start">{t('main.home.pressTail')}</span>
          </p>
          <div className="vd-home-intro__actions">
            <button
              type="button"
              className="vd-home-intro__demo"
              onClick={onReplayOnboarding}
              data-testid="home-watch-demo-btn"
            >
              <span>{t('main.home.watchDemo')}</span>
              <span className="vd-home-intro__help" aria-hidden="true">
                ?
              </span>
            </button>
          </div>
        </header>

        <section className="vd-home-modes" aria-label={t('main.home.modesLabel')}>
          {renderModeCard('dictate')}
          {renderModeCard('translate')}
        </section>

        {workbenchOpen ? (
          <section
            className="vd-home-wb"
            aria-label={t('main.home.workbenchLabel', { mode: t(modeTitleKey(workbenchMode)) })}
            data-testid="home-workbench"
          >
            <header className="vd-home-wb__header">
              <div className="vd-home-wb__heading">
                <span
                  className={`vd-home-wb__dot vd-home-wb__dot--${workbenchMode} ${
                    isWorkbenchBusy ? 'is-live' : ''
                  } ${dictationState.phase === 'failed' ? 'is-error' : ''}`}
                  aria-hidden="true"
                />
                <strong>{t(modeTitleKey(workbenchMode))}</strong>
                <span className="vd-home-wb__desc">
                  {isWorkbenchBusy || dictationState.phase === 'failed'
                    ? phaseStatusText
                    : t(modeDescKey(workbenchMode))}
                </span>
              </div>
              <button
                type="button"
                className="vd-home-icon-btn"
                aria-label={t('main.home.collapseWorkbench')}
                data-testid="home-workbench-collapse"
                onClick={() => {
                  setManualOpen(false);
                  setCollapsedFor(sessionKey);
                }}
              >
                <ChevronUp size={18} aria-hidden="true" />
              </button>
            </header>

            <div className="vd-home-wb__grid">
              <div className="vd-home-wb__col vd-home-wb__input">
                <div className="vd-home-wb__field-head">
                  <label htmlFor="home-transcript-textarea">{t('main.home.transcriptLabel')}</label>
                  <span className="vd-home-wb__count" data-testid="home-transcript-count">
                    {t('main.home.charCount', { count: sourceText.length })}
                  </span>
                </div>
                <textarea
                  id="home-transcript-textarea"
                  className="vd-home-wb__textarea"
                  readOnly
                  value={sourceText}
                  placeholder={t('main.home.transcriptPlaceholder')}
                  aria-label={t('main.home.transcriptLabel')}
                  data-testid="home-transcript-output"
                />

                {workbenchMode !== 'dictate' ? (
                  <div className="vd-home-wb__context">
                    <div className="vd-home-wb__field-head is-secondary">
                      <label htmlFor="home-context-textarea">{t('main.home.contextLabel')}</label>
                      {workbenchMode === 'translate' ? (
                        <button
                          ref={langBtnRef}
                          type="button"
                          className="vd-home-lang-select"
                          aria-label={t('main.home.changeLanguage')}
                          aria-haspopup="listbox"
                          onClick={handleOpenLanguagePicker}
                          data-testid="home-change-language-btn"
                        >
                          <span className="vd-home-lang-select__value">{targetLangName}</span>
                          <ChevronDown size={14} aria-hidden="true" />
                        </button>
                      ) : null}
                    </div>
                    <div className="vd-home-wb__textarea-wrap">
                      <textarea
                        id="home-context-textarea"
                        className="vd-home-wb__textarea vd-home-wb__context-input"
                        value={contextText}
                        disabled={isBusy}
                        onChange={(event) => setContextText(event.target.value)}
                        placeholder={t('main.home.contextPlaceholder')}
                        aria-label={t('main.home.contextLabel')}
                        data-testid="home-context-input"
                      />
                      {contextText ? (
                        <button
                          type="button"
                          className="vd-home-wb__clear"
                          aria-label={t('main.home.clearInput')}
                          data-testid="home-context-clear"
                          onClick={() => setContextText('')}
                        >
                          <X size={15} aria-hidden="true" />
                        </button>
                      ) : null}
                    </div>
                  </div>
                ) : null}

                <div className="vd-home-wb__actions">
                  {isWorkbenchBusy ? (
                    <button
                      type="button"
                      className="vd-home-wb__btn"
                      onClick={() => void handleCancelDictation()}
                      data-testid="home-live-cancel-btn"
                    >
                      <X size={14} aria-hidden="true" />
                      <span>{t('main.home.cancelAction')}</span>
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className={`vd-home-wb__btn vd-home-wb__record ${isWorkbenchBusy ? 'is-recording' : ''}`}
                    onClick={() => void handleToggleMode(workbenchMode, 'workbench')}
                    data-testid="home-workbench-record"
                  >
                    <Mic size={16} aria-hidden="true" />
                    <span>
                      {t(isWorkbenchBusy ? 'main.home.stopRecordAction' : 'main.home.recordAction')}
                    </span>
                  </button>
                </div>
              </div>

              <div
                className={`vd-home-wb__col vd-home-wb__result ${
                  dictationState.phase === 'done' && resultText ? 'is-success' : ''
                } ${dictationState.phase === 'failed' ? 'is-error' : ''}`}
                aria-live="polite"
                data-testid="home-latest-output"
              >
                <div className="vd-home-wb__field-head">
                  <strong>{t('main.home.resultLabel')}</strong>
                  {resultText ? (
                    <button
                      type="button"
                      className="vd-home-wb__btn vd-home-wb__btn--compact"
                      onClick={() => void handleCopy('latest', resultText)}
                      data-testid="home-copy-latest-btn"
                    >
                      {copiedId === 'latest' ? (
                        <span>{t('common.copied')}</span>
                      ) : (
                        <>
                          <Copy size={14} aria-hidden="true" />
                          <span>{t('common.copy')}</span>
                        </>
                      )}
                    </button>
                  ) : null}
                </div>
                <div className="vd-home-wb__body">
                  {showProcessing ? (
                    <div className="vd-home-wb__state" data-testid="home-result-state">
                      <Loader2 size={22} className="vd-spin" aria-hidden="true" />
                      <span>{t('main.home.resultProcessing')}</span>
                    </div>
                  ) : dictationState.phase === 'failed' ? (
                    <div className="vd-home-wb__state is-error" data-testid="home-result-state">
                      <TriangleAlert size={21} aria-hidden="true" />
                      <span>{t('main.home.resultFailed')}</span>
                    </div>
                  ) : resultText ? (
                    <p className={`vd-home-wb__result-text ${liveResultText ? 'is-preview' : ''}`}>{resultText}</p>
                  ) : (
                    <div className="vd-home-wb__state" data-testid="home-result-state">
                      <Copy size={22} aria-hidden="true" />
                      <span>{t('main.home.resultEmpty')}</span>
                    </div>
                  )}
                </div>
              </div>
            </div>
          </section>
        ) : null}

        <section className="vd-home-recent" aria-label={t('main.home.todayTitle')}>
          <header className="vd-home-recent__header">
            <div className="vd-home-recent__title-row">
              <h2>{t('main.home.todayTitle')}</h2>
              <button
                type="button"
                className="vd-home-recent__expand"
                aria-label={t('main.home.viewAllHistory')}
                data-testid="home-view-all-history"
                onClick={() => onOpenHistory()}
              >
                <ChevronRight size={16} aria-hidden="true" />
              </button>
              {todayFilter !== 'all' ? (
                <span className="vd-home-recent__filter-name">{t(modeTitleKey(todayFilter as Mode))}</span>
              ) : null}
            </div>
            <div className="vd-home-recent__tools" ref={toolsRef}>
              {todaySearchOpen ? (
                <label className="vd-home-search">
                  <Search size={16} aria-hidden="true" />
                  <input
                    type="text"
                    value={todayQuery}
                    onChange={(event) => setTodayQuery(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Escape') {
                        setTodaySearchOpen(false);
                        setTodayQuery('');
                      }
                    }}
                    placeholder={t('main.home.todaySearch')}
                    aria-label={t('main.home.todaySearch')}
                    data-testid="home-today-search"
                    autoFocus
                  />
                  <button
                    type="button"
                    aria-label={t('main.home.todaySearchClose')}
                    data-testid="home-today-search-close"
                    onClick={() => {
                      setTodaySearchOpen(false);
                      setTodayQuery('');
                    }}
                  >
                    <X size={13} aria-hidden="true" />
                  </button>
                </label>
              ) : (
                <button
                  type="button"
                  className="vd-home-icon-btn"
                  aria-label={t('main.home.todaySearch')}
                  data-testid="home-today-search-btn"
                  onClick={() => setTodaySearchOpen(true)}
                >
                  <Search size={16} aria-hidden="true" />
                </button>
              )}
              <div className="vd-home-menu-anchor" ref={filterAnchorRef}>
                <button
                  type="button"
                  className={`vd-home-icon-btn ${filterOpen ? 'is-active' : ''}`}
                  aria-label={t('main.home.todayFilter')}
                  aria-haspopup="menu"
                  aria-expanded={filterOpen}
                  data-testid="home-today-filter-btn"
                  onClick={() => setFilterOpen((open) => !open)}
                >
                  <Funnel size={16} aria-hidden="true" />
                </button>
                {filterOpen ? (
                  <div className="vd-home-menu" role="menu" data-testid="home-today-filter-menu">
                    {(['all', 'dictate', 'translate'] as const).map((option) => (
                      <button
                        key={option}
                        type="button"
                        role="menuitemradio"
                        aria-checked={todayFilter === option}
                        className={`vd-home-menu__item ${todayFilter === option ? 'is-selected' : ''}`}
                        data-testid={`home-today-filter-${option}`}
                        onClick={() => {
                          setTodayFilter(option);
                          setFilterOpen(false);
                        }}
                      >
                        {t(option === 'all' ? 'main.home.filterAll' : modeTitleKey(option))}
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>
            </div>
          </header>

          <div className="vd-home-recent__viewport" data-testid="home-today-list">
            {loadingRecords ? (
              <div className="vd-home-recent__footer">{t('main.home.loadingRecords')}</div>
            ) : visibleTodayItems.length === 0 ? (
              <div className="vd-home-recent__empty" data-testid="home-today-empty">
                <span>{t(todayIsFiltered ? 'main.home.todayEmptyFiltered' : 'main.home.todayEmptyTitle')}</span>
                {todayIsFiltered ? null : (
                  <span className="vd-home-recent__empty-hint">
                    <span>{t('main.home.todayEmptyHintPrefix')}</span>
                    {/* One keycap per key, without the "+" that a chord shows elsewhere. */}
                    <span className="vd-home-recent__empty-keys">
                      {dictateHotkey.map((key) => (
                        <KeyCap key={key} keys={[key]} size="sm" />
                      ))}
                    </span>
                    <span>{t('main.home.todayEmptyHintSuffix')}</span>
                  </span>
                )}
              </div>
            ) : (
              <div className="vd-home-recent__list">
                {visibleTodayItems.map((item) => {
                  const displayText = item.resultText || item.sourceText;
                  const isFailed = item.status === 'failed';
                  const actions: RecordRowAction[] = [];
                  if (isFailed && item.failureRetryable) {
                    actions.push({
                      id: 'retry',
                      label: t('common.retry'),
                      icon: RotateCcw,
                      disabled: retryingId === item.id,
                      testId: `today-retry-${item.id}`,
                      onSelect: () => void handleRetry(item.id),
                    });
                  }
                  return (
                    <RecordRow
                      key={item.id}
                      item={item}
                      testId={`today-record-${item.id}`}
                      idPrefix="today"
                      modeTag="inline"
                      copied={copiedId === item.id}
                      copyLabel={t('main.history.copyResult')}
                      moreLabel={t('main.history.moreActions')}
                      onCopy={displayText ? () => void handleCopy(item.id, displayText) : undefined}
                      actions={actions}
                      onOpen={() => onOpenHistory(item.id)}
                      openLabel={t('main.history.viewRecordAt', { time: formatShortTime(item.createdAt, lang) })}
                      hint={
                        isFailed && displayText ? (
                          <RecordIncompleteHint label={t('main.history.incompleteHint')} />
                        ) : item.audioSaveFailed ? (
                          <RecordIncompleteHint label={t('main.history.audioSaveFailedHint')} />
                        ) : undefined
                      }
                    />
                  );
                })}
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
