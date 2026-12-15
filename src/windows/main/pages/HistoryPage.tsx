import {
  AlertTriangle,
  ArrowLeft,
  Check,
  Clock,
  Copy,
  Download,
  FileAudio,
  ListChecks,
  RotateCw,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  clearHistory,
  deleteHistory,
  exportHistoryDocx,
  getHistory,
  listHistory,
  retryDictation,
  saveHistoryAudio,
} from '../../../bridge';
import { Button, Dialog, Select } from '../../../components';
import { useI18n } from '../../../i18n';
import type {
  HistoryDetail,
  HistoryItem,
  HistoryRetention,
  Mode,
  Settings,
} from '../../../types/ipc';
import { PageMenu, SelectionCheck, type PageMenuItem } from '../components/PageMenu';
import { RecordIncompleteHint, RecordRow, type RecordRowAction } from '../components/RecordRow';
import { waitForRetryToSettle } from '../retrySettle';
import {
  copyTextToClipboard,
  formatDetailDate,
  formatLocalDateKey,
  formatShortTime,
  getDateGroupLabel,
  getFailureLabel,
  getRetentionLabelKey,
  isShorteningRetention,
} from '../types';

export interface HistoryPageProps {
  settings: Settings;
  initialSelectedId: string | null;
  onConsumeInitialSelectedId: () => void;
  onSetHistoryRetention: (value: HistoryRetention) => Promise<void>;
  refreshVersion: number;
  onDataMutated: () => void;
  onNotify: (tone: 'success' | 'info' | 'error', text: string) => void;
}

const PAGE_SIZE = 20;

/** Upper bound on pages read during one refresh; protects against a bad cursor. */
const MAX_RELOAD_PAGES = 50;

type ModeFilter = 'all' | Mode;

const MODE_FILTERS: readonly ModeFilter[] = ['all', 'dictate', 'translate'];

/**
 * Menu actions of one record row. This is a plain function on purpose: it takes the event
 * handlers as arguments and reads no refs itself, so it is safe to call while rendering.
 */
function buildRowActions(
  item: HistoryItem,
  options: {
    retryLabel: string;
    retryingLabel: string;
    saveAudioLabel: string;
    deleteLabel: string;
    retrying: boolean;
    saving: boolean;
    onRetry: (id: string) => void;
    onSaveAudio: (id: string) => void;
    onDelete: (id: string) => void;
  },
): RecordRowAction[] {
  const actions: RecordRowAction[] = [];
  if (item.status === 'failed' && item.failureRetryable) {
    actions.push({
      id: 'retry',
      label: options.retrying ? options.retryingLabel : options.retryLabel,
      icon: RotateCw,
      disabled: options.retrying,
      testId: `history-retry-${item.id}`,
      onSelect: () => options.onRetry(item.id),
    });
  }
  if (item.hasAudio) {
    actions.push({
      id: 'save-audio',
      label: options.saveAudioLabel,
      icon: FileAudio,
      disabled: options.saving,
      testId: `history-save-audio-${item.id}`,
      onSelect: () => options.onSaveAudio(item.id),
    });
  }
  actions.push({
    id: 'delete',
    label: options.deleteLabel,
    icon: Trash2,
    danger: true,
    testId: `history-delete-${item.id}`,
    onSelect: () => options.onDelete(item.id),
  });
  return actions;
}

export function HistoryPage({
  settings,
  initialSelectedId,
  onConsumeInitialSelectedId,
  onSetHistoryRetention,
  refreshVersion,
  onDataMutated,
  onNotify,
}: HistoryPageProps) {
  const { lang, t } = useI18n();
  const [modeFilter, setModeFilter] = useState<ModeFilter>('all');
  const [searchInput, setSearchInput] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [searchOpen, setSearchOpen] = useState(false);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const [items, setItems] = useState<HistoryItem[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);

  const [selectedId, setSelectedId] = useState<string | null>(initialSelectedId);
  const [detail, setDetail] = useState<HistoryDetail | null>(null);

  const [batchMode, setBatchMode] = useState(false);
  const [checkedIds, setCheckedIds] = useState<string[]>([]);
  const [exporting, setExporting] = useState(false);
  const [retryingId, setRetryingId] = useState<string | null>(null);
  const [savingAudioId, setSavingAudioId] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  // Dialog states
  const [pendingRetention, setPendingRetention] = useState<HistoryRetention | null>(null);
  const [pendingDeleteIds, setPendingDeleteIds] = useState<string[] | null>(null);
  const [clearConfirmOpen, setClearConfirmOpen] = useState(false);
  // Stable identities for the dialog close callbacks: the shared Dialog re-runs its focus
  // handling whenever `onClose` changes, and an inline function would pull the focus back to
  // the dialog panel on every re-render of the page.
  const closeRetentionDialog = useCallback(() => setPendingRetention(null), []);
  const closeDeleteDialog = useCallback(() => setPendingDeleteIds(null), []);
  const closeClearDialog = useCallback(() => setClearConfirmOpen(false), []);
  const [dialogBusy, setDialogBusy] = useState(false);

  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Debounce search query
  useEffect(() => {
    const timer = setTimeout(() => {
      setDebouncedQuery(searchInput.trim());
    }, 250);
    return () => clearTimeout(timer);
  }, [searchInput]);

  useEffect(() => {
    if (!initialSelectedId) {
      return;
    }
    const timer = setTimeout(() => {
      setSelectedId(initialSelectedId);
      onConsumeInitialSelectedId();
    }, 0);
    return () => clearTimeout(timer);
  }, [initialSelectedId, onConsumeInitialSelectedId]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  // Opening the search box moves the focus into it.
  useEffect(() => {
    if (searchOpen) {
      searchInputRef.current?.focus();
    }
  }, [searchOpen]);

  // Leaving batch mode happens in the handlers (cancel button, Escape, a filter click): the
  // search box is hidden while batch mode is active, so a new query cannot arrive then.

  // Escape leaves batch mode.
  useEffect(() => {
    if (!batchMode) {
      return undefined;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setBatchMode(false);
        setCheckedIds([]);
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [batchMode]);

  // Pages the user currently sees; a refresh re-reads the same depth so the
  // list never collapses back to a single page. Read in effects/handlers only.
  const loadedPagesRef = useRef(1);
  const hasLoadedRef = useRef(false);
  const queryKeyRef = useRef('');
  const queryKey = `${modeFilter}\u0000${debouncedQuery}`;

  const requestIdRef = useRef(0);

  /**
   * Re-reads history from the first page, following the cursor at most
   * `maxPages` pages deep.
   */
  const loadFromStart = useCallback(
    async (maxPages: number) => {
      const rows: HistoryItem[] = [];
      const seen = new Set<string>();
      let cursor: string | null = null;
      const pageCount = Math.min(Math.max(1, maxPages), MAX_RELOAD_PAGES);
      for (let pageIndex = 0; pageIndex < pageCount; pageIndex += 1) {
        const page = await listHistory({
          mode: modeFilter,
          query: debouncedQuery,
          cursor,
          limit: PAGE_SIZE,
        });
        const rowsBeforePage = rows.length;
        for (const row of page.items) {
          if (!seen.has(row.id)) {
            seen.add(row.id);
            rows.push(row);
          }
        }
        cursor = page.nextCursor;
        // A page that adds no new rows means the cursor is not advancing: stop
        // instead of re-reading the same page until the page cap is reached.
        if (cursor === null || rows.length === rowsBeforePage) {
          break;
        }
      }
      return { rows, nextCursor: cursor };
    },
    [modeFilter, debouncedQuery],
  );

  const applyLoadedRows = useCallback((rows: HistoryItem[], cursor: string | null) => {
    setItems(rows);
    setNextCursor(cursor);
    // Keep only the selections that are still part of the list.
    setCheckedIds((prev) => prev.filter((id) => rows.some((row) => row.id === id)));
  }, []);

  // Initial load, filter/search changes and refreshes requested by the shell.
  useEffect(() => {
    const requestId = requestIdRef.current + 1;
    requestIdRef.current = requestId;
    // A new filter or search starts from a single page again.
    if (queryKeyRef.current !== queryKey) {
      queryKeyRef.current = queryKey;
      loadedPagesRef.current = 1;
    }
    // Only the very first read shows a loading state; refreshes keep the rows on screen.
    if (!hasLoadedRef.current) {
      setLoading(true);
    }
    void loadFromStart(loadedPagesRef.current)
      .then((result) => {
        if (requestIdRef.current !== requestId) {
          return;
        }
        hasLoadedRef.current = true;
        setLoadFailed(false);
        applyLoadedRows(result.rows, result.nextCursor);
      })
      .catch(() => {
        if (requestIdRef.current === requestId) {
          setLoadFailed(true);
          onNotify('error', t('main.feedback.actionFailed'));
        }
      })
      .finally(() => {
        if (requestIdRef.current === requestId) {
          setLoading(false);
        }
      });
  }, [loadFromStart, refreshVersion, applyLoadedRows, onNotify, t, queryKey]);

  /** Re-reads the list after a change, keeping every page the user already loaded. */
  const refreshList = useCallback(async () => {
    const result = await loadFromStart(loadedPagesRef.current);
    applyLoadedRows(result.rows, result.nextCursor);
  }, [loadFromStart, applyLoadedRows]);

  // Fetch record detail when selectedId changes
  useEffect(() => {
    if (!selectedId) {
      return undefined;
    }
    let active = true;
    void (async () => {
      try {
        const fetched = await getHistory({ id: selectedId });
        if (active) {
          setDetail(fetched);
        }
      } catch {
        if (active) {
          setDetail(null);
          setSelectedId(null);
        }
      }
    })();
    return () => {
      active = false;
    };
  }, [selectedId, refreshVersion]);

  const closeDetail = useCallback(() => {
    setSelectedId(null);
    setDetail(null);
  }, []);

  const handleLoadMore = async () => {
    if (!nextCursor || loadingMore) {
      return;
    }
    setLoadingMore(true);
    try {
      const page = await listHistory({
        mode: modeFilter,
        query: debouncedQuery,
        cursor: nextCursor,
        limit: PAGE_SIZE,
      });
      setItems((prev) => {
        const seen = new Set(prev.map((item) => item.id));
        const appended = page.items.filter((item) => !seen.has(item.id));
        return [...prev, ...appended];
      });
      setNextCursor(page.nextCursor);
      loadedPagesRef.current += 1;
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setLoadingMore(false);
    }
  };

  const handleRetentionChange = async (nextValue: HistoryRetention) => {
    if (nextValue === settings.historyRetention) {
      return;
    }
    if (isShorteningRetention(settings.historyRetention, nextValue)) {
      setPendingRetention(nextValue);
      return;
    }
    try {
      await onSetHistoryRetention(nextValue);
      await refreshList();
      onDataMutated();
      onNotify('success', t('main.history.retentionUpdated'));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    }
  };

  const handleConfirmShortenRetention = async () => {
    if (!pendingRetention) {
      return;
    }
    setDialogBusy(true);
    try {
      await onSetHistoryRetention(pendingRetention);
      setPendingRetention(null);
      closeDetail();
      await refreshList();
      onDataMutated();
      onNotify('success', t('main.history.retentionUpdated'));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setDialogBusy(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!pendingDeleteIds || pendingDeleteIds.length === 0) {
      return;
    }
    setDialogBusy(true);
    try {
      const idsToDelete = [...pendingDeleteIds];
      await deleteHistory({ ids: idsToDelete });
      setPendingDeleteIds(null);
      if (selectedId && idsToDelete.includes(selectedId)) {
        closeDetail();
      }
      setCheckedIds((prev) => prev.filter((id) => !idsToDelete.includes(id)));
      // A deletion started from the batch bar ends batch mode.
      if (batchMode) {
        setBatchMode(false);
      }
      await refreshList();
      onDataMutated();
      onNotify('success', t('main.history.deleteSuccess', { count: idsToDelete.length }));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setDialogBusy(false);
    }
  };

  const handleConfirmClear = async () => {
    setDialogBusy(true);
    try {
      await clearHistory({ mode: modeFilter });
      setClearConfirmOpen(false);
      closeDetail();
      setCheckedIds([]);
      setBatchMode(false);
      await refreshList();
      onDataMutated();
      onNotify('success', t('main.history.clearSuccess'));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setDialogBusy(false);
    }
  };

  const handleExportWord = async () => {
    if (checkedIds.length === 0 || exporting) {
      return;
    }
    setExporting(true);
    try {
      const res = await exportHistoryDocx({ ids: checkedIds });
      if (res.path) {
        onNotify('success', t('main.history.exportSuccess', { path: res.path }));
      } else {
        onNotify('info', t('main.history.exportCancelled'));
      }
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setExporting(false);
    }
  };

  const handleSaveAudio = async (id: string) => {
    setSavingAudioId(id);
    try {
      const res = await saveHistoryAudio({ id });
      if (res.path) {
        onNotify('success', t('main.history.saveAudioSuccess', { path: res.path }));
      } else {
        onNotify('info', t('main.history.saveAudioCancelled'));
      }
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setSavingAudioId(null);
    }
  };

  const handleRetry = async (historyId: string) => {
    setRetryingId(historyId);
    try {
      await retryDictation({ historyId });
      await waitForRetryToSettle();
      await refreshList();
      const refreshed = await getHistory({ id: historyId });
      if (selectedId === historyId) {
        setDetail(refreshed);
      }
      onDataMutated();
      if (refreshed.status === 'failed') {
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

  const handleCopy = async (key: string, text: string) => {
    const ok = await copyTextToClipboard(text);
    if (!ok) {
      onNotify('error', t('main.feedback.copyFailed'));
      return;
    }
    setCopiedKey(key);
    onNotify('success', t('main.feedback.copied'));
    if (copyTimerRef.current !== null) {
      clearTimeout(copyTimerRef.current);
    }
    copyTimerRef.current = setTimeout(() => {
      setCopiedKey(null);
      copyTimerRef.current = null;
    }, 1800);
  };

  const toggleItemChecked = (id: string) => {
    if (!batchMode) {
      // Checking a single row straight from the list starts batch selection with it.
      setCheckedIds([id]);
      setBatchMode(true);
      return;
    }
    setCheckedIds((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id],
    );
  };

  const allVisibleSelected = items.length > 0 && checkedIds.length === items.length;

  const handleToggleSelectAll = () => {
    if (allVisibleSelected) {
      setCheckedIds([]);
    } else {
      setCheckedIds(items.map((item) => item.id));
    }
  };

  const exitBatchMode = () => {
    setBatchMode(false);
    setCheckedIds([]);
  };

  const enterBatchMode = () => {
    setCheckedIds([]);
    setBatchMode(true);
  };

  const groupedItems = useMemo(() => {
    const groups: { dateKey: string; label: string; records: HistoryItem[] }[] = [];
    const byKey = new Map<string, HistoryItem[]>();
    const now = new Date();
    for (const item of items) {
      const key = formatLocalDateKey(item.createdAt);
      const bucket = byKey.get(key);
      if (bucket) {
        bucket.push(item);
      } else {
        const nextBucket = [item];
        byKey.set(key, nextBucket);
        groups.push({
          dateKey: key,
          label: getDateGroupLabel(key, t, now, lang),
          records: nextBucket,
        });
      }
    }
    return groups;
  }, [items, t, lang]);

  const retentionOptions: { value: HistoryRetention; label: string }[] = [
    { value: 'forever', label: t('main.history.retentionForever') },
    { value: '30', label: t('main.history.retention30') },
    { value: '7', label: t('main.history.retention7') },
    { value: '1', label: t('main.history.retention1') },
    { value: 'never', label: t('main.history.retentionNever') },
  ];

  // Rows for a different record are never shown: switching selection shows a
  // loading state instead of the previously opened record.
  const activeDetail = detail && detail.id === selectedId ? detail : null;

  const modeFilterLabel = t(
    modeFilter === 'all'
      ? 'main.history.filterAll'
      : modeFilter === 'dictate'
        ? 'main.history.filterDictate'
        : 'main.history.filterTranslate',
  );

  const rowActionHandlers = {
    onRetry: (id: string) => void handleRetry(id),
    onSaveAudio: (id: string) => void handleSaveAudio(id),
    onDelete: (id: string) => setPendingDeleteIds([id]),
  };

  const moreMenuItems: PageMenuItem[] = [
    {
      id: 'batch',
      label: t('main.history.batchEnter'),
      icon: <ListChecks aria-hidden="true" />,
      testId: 'history-batch-toggle',
      onSelect: enterBatchMode,
    },
    {
      id: 'clear',
      label: t('main.history.clearAll'),
      icon: <Trash2 aria-hidden="true" />,
      danger: true,
      disabled: items.length === 0,
      testId: 'history-clear-btn',
      onSelect: () => setClearConfirmOpen(true),
    },
  ];

  const hasActiveFilter = debouncedQuery !== '' || modeFilter !== 'all';

  const listView = (
    <>
      <div className="vd-pg__title-row">
        <h1 className="vd-pg__title">{t('main.history.title')}</h1>
      </div>

      {batchMode ? (
        <div
          className="vd-batch"
          role="toolbar"
          aria-label={t('main.history.batchLabel')}
          data-testid="history-batch-bar"
        >
          <button
            type="button"
            role="checkbox"
            aria-checked={allVisibleSelected}
            className="vd-batch__all"
            title={allVisibleSelected ? t('main.history.deselectAll') : t('main.history.selectAll')}
            data-testid="history-select-all"
            onClick={handleToggleSelectAll}
          >
            <SelectionCheck checked={allVisibleSelected} />
            <span>{t('main.history.selectedCount', { count: checkedIds.length })}</span>
          </button>
          <div className="vd-batch__actions">
            <button
              type="button"
              className="vd-batch__cancel"
              title={t('main.history.batchExit')}
              data-testid="history-batch-cancel"
              onClick={exitBatchMode}
            >
              {t('main.history.batchCancel')}
            </button>
            <button
              type="button"
              className="vd-batch__action"
              title={t('main.history.exportTooltip')}
              disabled={checkedIds.length === 0 || exporting}
              data-testid="history-export-docx-btn"
              onClick={() => void handleExportWord()}
            >
              <Download aria-hidden="true" />
              <span>{exporting ? t('main.history.exportingWord') : t('main.history.exportWord')}</span>
            </button>
            <button
              type="button"
              className="vd-batch__action is-danger"
              title={t('main.history.deleteSelected')}
              disabled={checkedIds.length === 0}
              data-testid="history-batch-delete-btn"
              onClick={() => setPendingDeleteIds([...checkedIds])}
            >
              <Trash2 aria-hidden="true" />
              <span>{t('main.history.deleteWord')}</span>
            </button>
          </div>
        </div>
      ) : (
        <div className="vd-pg__toolbar">
          <div className="vd-seg" role="tablist" aria-label={t('main.history.filtersLabel')}>
            {MODE_FILTERS.map((item) => (
              <button
                key={item}
                type="button"
                role="tab"
                aria-selected={modeFilter === item}
                className={`vd-seg__btn ${modeFilter === item ? 'is-active' : ''}`}
                data-testid={`history-filter-${item}`}
                onClick={() => {
                  setModeFilter(item);
                  exitBatchMode();
                }}
              >
                {item === 'all'
                  ? t('main.history.filterAll')
                  : item === 'dictate'
                    ? t('main.history.filterDictate')
                    : t('main.history.filterTranslate')}
              </button>
            ))}
          </div>

          <div className="vd-pg__actions">
            {searchOpen ? (
              <div
                className="vd-search vd-history__search"
                onBlur={(event) => {
                  // The box collapses when it loses focus with an empty query.
                  if (!event.currentTarget.contains(event.relatedTarget) && searchInput === '') {
                    setSearchOpen(false);
                  }
                }}
              >
                <Search aria-hidden="true" />
                <input
                  ref={searchInputRef}
                  type="text"
                  className="vd-search__input"
                  value={searchInput}
                  aria-label={t('main.history.searchLabel')}
                  placeholder={t('main.history.searchPlaceholder')}
                  onChange={(event) => setSearchInput(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                      event.stopPropagation();
                      setSearchInput('');
                      setSearchOpen(false);
                      event.currentTarget.blur();
                    }
                  }}
                  data-testid="history-search-input"
                />
                {searchInput ? (
                  <button
                    type="button"
                    className="vd-search__clear"
                    aria-label={t('main.history.clearSearch')}
                    data-testid="history-search-clear"
                    onClick={() => {
                      setSearchInput('');
                      searchInputRef.current?.focus();
                    }}
                  >
                    <X aria-hidden="true" />
                  </button>
                ) : null}
              </div>
            ) : (
              <button
                type="button"
                className="vd-pg__icon-btn"
                aria-label={t('main.history.searchLabel')}
                title={t('main.history.searchLabel')}
                data-testid="history-search-btn"
                onClick={() => setSearchOpen(true)}
              >
                <Search aria-hidden="true" />
              </button>
            )}
            <PageMenu
              label={t('main.history.moreActions')}
              items={moreMenuItems}
              testId="history-more-btn"
              menuTestId="history-more-menu"
            />
          </div>
        </div>
      )}

      <div className="vd-history__retention">
        <div className="vd-history__retention-text">
          <strong>{t('main.history.retentionTitle')}</strong>
          <p>{t('main.history.retentionDesc')}</p>
        </div>
        <Select
          variant="transparent"
          options={retentionOptions}
          value={settings.historyRetention}
          onChange={(val) => void handleRetentionChange(val)}
          ariaLabel={t('main.history.retentionLabel')}
          className="vd-history-retention-select"
        />
      </div>

      <div className="vd-history__timeline" data-testid="history-timeline">
        {loading && !hasActiveFilter ? (
          <div className="vd-history__foot" role="status">
            {t('main.history.loading')}
          </div>
        ) : loadFailed ? (
          <div className="vd-history__foot is-error" role="status">
            <span>{t('main.history.loadFailed')}</span>
            <button
              type="button"
              className="vd-history__foot-btn"
              data-testid="history-retry-load"
              onClick={() => void refreshList().catch(() => onNotify('error', t('main.feedback.actionFailed')))}
            >
              {t('main.history.retry')}
            </button>
          </div>
        ) : items.length === 0 ? (
          <div className="vd-hist-empty" role="status">
            <Clock aria-hidden="true" />
            <span className="vd-hist-empty__title">
              {hasActiveFilter ? t('main.history.emptySearchTitle') : t('main.history.emptyTitle')}
            </span>
            <span className="vd-hist-empty__desc">
              {hasActiveFilter ? t('main.history.emptySearchDesc') : t('main.history.emptyDesc')}
            </span>
            {hasActiveFilter ? (
              <button
                type="button"
                className="vd-hist-empty__btn"
                data-testid="history-clear-filters"
                onClick={() => {
                  setModeFilter('all');
                  setSearchInput('');
                }}
              >
                {t('main.history.clearFilters')}
              </button>
            ) : null}
          </div>
        ) : (
          <>
            {groupedItems.map((group) => (
              <section key={group.dateKey} className="vd-history__group">
                <h2>{group.label}</h2>
                <div className="vd-history__list">
                  {group.records.map((item) => {
                    const isChecked = checkedIds.includes(item.id);
                    const isFailed = item.status === 'failed';
                    const primaryText = item.resultText || item.sourceText;

                    return (
                      <RecordRow
                        key={item.id}
                        item={item}
                        testId={`history-item-${item.id}`}
                        idPrefix="history"
                        modeTag="overlay"
                        copied={copiedKey === `list-${item.id}`}
                        copyLabel={t('main.history.copyResult')}
                        moreLabel={t('main.history.moreActions')}
                        onCopy={primaryText ? () => void handleCopy(`list-${item.id}`, primaryText) : undefined}
                        actions={() => buildRowActions(item, {
                          retryLabel: t('main.history.retry'),
                          retryingLabel: t('main.history.retrying'),
                          saveAudioLabel: t('main.history.saveAudio'),
                          deleteLabel: t('main.history.deleteItem'),
                          retrying: retryingId === item.id,
                          saving: savingAudioId === item.id,
                          ...rowActionHandlers,
                        })}
                        onOpen={() => {
                          setSelectedId(item.id);
                          setDetail(null);
                        }}
                        openLabel={t('main.history.viewRecordAt', {
                          time: formatShortTime(item.createdAt, lang),
                        })}
                        selectionMode={batchMode}
                        selected={isChecked}
                        onToggleSelected={() => toggleItemChecked(item.id)}
                        selectLabel={t('main.history.selectItem')}
                        hint={
                          isFailed && primaryText ? (
                            <RecordIncompleteHint label={t('main.history.incompleteHint')} />
                          ) : item.audioSaveFailed ? (
                            <RecordIncompleteHint label={t('main.history.audioSaveFailedHint')} />
                          ) : undefined
                        }
                      />
                    );
                  })}
                </div>
              </section>
            ))}

            {nextCursor ? (
              <div className="vd-history__foot">
                <button
                  type="button"
                  className="vd-history__foot-btn"
                  disabled={loadingMore}
                  data-testid="history-load-more"
                  onClick={() => void handleLoadMore()}
                >
                  {t('main.history.loadMore')}
                </button>
              </div>
            ) : null}
          </>
        )}
      </div>
    </>
  );

  const detailFullText = activeDetail?.resultText || activeDetail?.sourceText || '';

  const detailView = selectedId ? (
    <>
      <header className="vd-hist-detail__header">
        <button
          type="button"
          className="vd-hist-detail__back"
          aria-label={t('main.history.detailBack')}
          title={t('main.history.detailBack')}
          data-testid="history-detail-close"
          onClick={closeDetail}
        >
          <ArrowLeft aria-hidden="true" />
        </button>
        <h1 id="history-detail-title" className="vd-hist-detail__title">
          {activeDetail
            ? `${formatDetailDate(activeDetail.createdAt, lang)} · ${
                activeDetail.mode === 'translate'
                  ? t('main.history.detailTranslation')
                  : t('main.history.detailDictation')
              }`
            : t('main.history.loading')}
        </h1>
        {activeDetail && detailFullText ? (
          <button
            type="button"
            className={`vd-hist-detail__copy ${copiedKey === 'detail-full' ? 'is-done' : ''}`}
            aria-label={t('main.history.detailCopy')}
            title={t('main.history.detailCopy')}
            data-testid="history-detail-copy"
            onClick={() => void handleCopy('detail-full', detailFullText)}
          >
            {copiedKey === 'detail-full' ? (
              <Check aria-hidden="true" />
            ) : (
              <Copy aria-hidden="true" />
            )}
          </button>
        ) : null}
      </header>

      <div className="vd-hist-detail__body" data-testid="history-detail-body">
        {!activeDetail ? (
          <p className="vd-hist-detail__muted" role="status">
            {t('main.history.loading')}
          </p>
        ) : (
          <>
            {activeDetail.status === 'failed' ? (
              <p className="vd-hist-detail__error" role="status">
                <AlertTriangle aria-hidden="true" />
                <span>{getFailureLabel(activeDetail.failureCode, t)}</span>
              </p>
            ) : null}
            {activeDetail.audioSaveFailed ? (
              <p className="vd-hist-detail__error" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{t('main.history.detailAudioSaveFailed')}</span>
              </p>
            ) : null}

            {activeDetail.sourceText || activeDetail.resultText ? (
              <>
                <section className="vd-hist-detail__section">
                  <h2>{t('main.history.detailOriginal')}</h2>
                  <p>
                    {activeDetail.mode === 'translate'
                      ? activeDetail.sourceText || '—'
                      : activeDetail.resultText || activeDetail.sourceText}
                  </p>
                </section>
                {activeDetail.mode === 'translate' && activeDetail.resultText ? (
                  <section className="vd-hist-detail__section">
                    <h2>{t('main.history.detailTranslated')}</h2>
                    <p>{activeDetail.resultText}</p>
                  </section>
                ) : null}
              </>
            ) : (
              <p className="vd-hist-detail__muted">{t('main.history.detailNoText')}</p>
            )}

            {activeDetail.contextText ? (
              <section className="vd-hist-detail__section">
                <h2>{t('main.history.detailContextText')}</h2>
                <p>{activeDetail.contextText}</p>
              </section>
            ) : null}
          </>
        )}
      </div>
    </>
  ) : null;

  return (
    <div
      className={`vd-pg ${selectedId ? 'vd-hist-detail' : 'vd-history'}`}
      data-testid="page-history"
      data-history-detail={selectedId ? 'true' : undefined}
    >
      {detailView ?? listView}

      {/* Retention shorten confirmation dialog */}
      <Dialog
        open={pendingRetention !== null}
        onClose={closeRetentionDialog}
        title={t('main.history.retentionConfirmTitle')}
        description={
          pendingRetention === 'never'
            ? t('main.history.retentionNeverConfirmDesc')
            : pendingRetention
              ? t('main.history.retentionConfirmDesc', {
                  target: t(getRetentionLabelKey(pendingRetention)),
                })
              : ''
        }
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setPendingRetention(null)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              loading={dialogBusy}
              onClick={() => void handleConfirmShortenRetention()}
              data-testid="retention-confirm-btn"
            >
              {t('main.history.retentionConfirmAction')}
            </Button>
          </>
        }
      />

      {/* Delete confirmation dialog */}
      <Dialog
        open={pendingDeleteIds !== null}
        onClose={closeDeleteDialog}
        title={
          pendingDeleteIds && pendingDeleteIds.length === 1
            ? t('main.history.deleteSingleTitle')
            : t('main.history.deleteConfirmTitle', { count: pendingDeleteIds?.length ?? 0 })
        }
        description={t('main.history.deleteConfirmDesc', {
          count: pendingDeleteIds?.length ?? 0,
        })}
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setPendingDeleteIds(null)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              loading={dialogBusy}
              onClick={() => void handleConfirmDelete()}
              data-testid="history-delete-confirm-btn"
            >
              {t('common.confirm')}
            </Button>
          </>
        }
      />

      {/* Clear all confirmation dialog */}
      <Dialog
        open={clearConfirmOpen}
        onClose={closeClearDialog}
        title={t('main.history.clearConfirmTitle')}
        description={t('main.history.clearConfirmDesc', { mode: modeFilterLabel })}
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setClearConfirmOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              loading={dialogBusy}
              onClick={() => void handleConfirmClear()}
              data-testid="history-clear-confirm-btn"
            >
              {t('common.confirm')}
            </Button>
          </>
        }
      />
    </div>
  );
}
