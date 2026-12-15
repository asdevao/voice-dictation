import { Check, CircleX, CornerDownLeft, Info, Leaf, Search, SquarePen, Trash2, Upload, X } from 'lucide-react';
import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import {
  addHotWords,
  deleteHotWords,
  importHotWordsFile,
  isMockBridge,
  listHotWords,
  updateHotWord,
} from '../../../bridge';
import { Button, Dialog } from '../../../components';
import { useI18n } from '../../../i18n';
import type { HotWord, HotWordImportResult } from '../../../types/ipc';
import { PageMenu, SelectionCheck, type PageMenuItem } from '../components/PageMenu';

export interface DictionaryPageProps {
  onNotify: (tone: 'success' | 'info' | 'error', text: string) => void;
}

const SOURCE_TABS = ['all', 'manual', 'auto'] as const;

type SourceFilterTab = (typeof SOURCE_TABS)[number];

type DictDialog =
  | { mode: 'add' }
  | { mode: 'edit'; word: HotWord }
  | { mode: 'import' }
  | { mode: 'importResult'; result: HotWordImportResult };

/** Upper bound for one selection and for one "add words" dialog (spec §3.5.5). */
const MAX_SELECTION = 100;
/** Upper bound for the length of one entry, shared with the bridge validation. */
const MAX_WORD_LENGTH = 64;
/** The skeleton rows only appear when loading takes longer than this (spec §3.5.4). */
const SKELETON_DELAY_MS = 360;
const SEARCH_DEBOUNCE_MS = 200;

/**
 * Opens the system file dialog through the dialog plugin command
 * (`plugin:dialog|open`, the same command that `@tauri-apps/plugin-dialog`'s `open()` calls).
 * Resolves to `null` when the user cancels and to `undefined` when the native dialog is unavailable.
 */
async function pickTxtPathWithNativeDialog(title: string): Promise<string | null | undefined> {
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    const picked = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: {
        multiple: false,
        directory: false,
        title,
        filters: [{ name: 'TXT', extensions: ['txt'] }],
      },
    });
    if (typeof picked === 'string') {
      return picked.trim() ? picked : null;
    }
    if (Array.isArray(picked) && typeof picked[0] === 'string') {
      return picked[0];
    }
    return null;
  } catch {
    return undefined;
  }
}

/** Webview file picker fallback. Resolves to `null` when the user cancels. */
function pickTxtFileWithBrowserInput(): Promise<File | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.txt,text/plain';
    input.style.display = 'none';
    const finish = (file: File | null) => {
      input.remove();
      resolve(file);
    };
    input.addEventListener('change', () => finish(input.files?.[0] ?? null), { once: true });
    input.addEventListener('cancel', () => finish(null), { once: true });
    document.body.appendChild(input);
    input.click();
  });
}

/** One entry per line; blank lines are dropped. */
function splitEntries(value: string): string[] {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

function mergeTokens(
  existing: string[],
  incoming: string[],
): { merged: string[]; error: 'tooLong' | 'full' | null } {
  if (incoming.some((item) => item.length > MAX_WORD_LENGTH)) {
    return { merged: existing, error: 'tooLong' };
  }
  if (incoming.length > 0 && existing.length >= MAX_SELECTION) {
    return { merged: existing, error: 'full' };
  }
  const merged = [...existing];
  for (const item of incoming) {
    if (merged.length >= MAX_SELECTION) {
      break;
    }
    if (!merged.includes(item)) {
      merged.push(item);
    }
  }
  return { merged, error: null };
}

/** The word with every case-insensitive match of the search text coloured (spec §3.5.4). */
function HighlightedWord({ word, query }: { word: string; query: string }) {
  const parts = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const result: Array<{ text: string; hit: boolean }> = [];
    if (!needle) {
      return result;
    }
    const haystack = word.toLowerCase();
    let cursor = 0;
    while (cursor <= word.length) {
      const index = haystack.indexOf(needle, cursor);
      if (index === -1) {
        break;
      }
      if (index > cursor) {
        result.push({ text: word.slice(cursor, index), hit: false });
      }
      result.push({ text: word.slice(index, index + needle.length), hit: true });
      cursor = index + needle.length;
    }
    if (result.length > 0 && cursor < word.length) {
      result.push({ text: word.slice(cursor), hit: false });
    }
    return result;
  }, [word, query]);

  if (parts.length === 0) {
    return <>{word}</>;
  }
  return (
    <>
      {parts.map((part, index) =>
        part.hit ? (
          <mark key={index} className="vd-dict__mark">
            {part.text}
          </mark>
        ) : (
          <Fragment key={index}>{part.text}</Fragment>
        ),
      )}
    </>
  );
}

/** Document with a "TXT" label, shown above the drop zone of the import dialog. */
function TxtIllustration() {
  return (
    <svg
      className="vd-dict-dialog__drop-art"
      viewBox="0 0 78 78"
      fill="none"
      aria-hidden="true"
      focusable="false"
    >
      <rect x="21" y="9" width="34" height="44" rx="5" fill="#ffffff" stroke="#d9dde3" strokeWidth="1.5" />
      <path
        d="M43 9v9a5 5 0 0 0 5 5h7"
        fill="#f1f3f5"
        stroke="#d9dde3"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
      <rect x="28" y="29" width="20" height="2.5" rx="1.25" fill="#d9dde3" />
      <rect x="28" y="35" width="20" height="2.5" rx="1.25" fill="#d9dde3" />
      <rect x="28" y="41" width="13" height="2.5" rx="1.25" fill="#d9dde3" />
      <rect x="11" y="49" width="46" height="18" rx="6" fill="#fff4df" stroke="#ec9e02" strokeWidth="1.5" />
      <text
        x="34"
        y="61.5"
        textAnchor="middle"
        fontSize="10"
        fontWeight="700"
        fill="#c98500"
        fontFamily="inherit"
      >
        TXT
      </text>
    </svg>
  );
}

export function DictionaryPage({ onNotify }: DictionaryPageProps) {
  const { t } = useI18n();
  const [sourceFilter, setSourceFilter] = useState<SourceFilterTab>('all');
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchInput, setSearchInput] = useState('');
  const [searchComposing, setSearchComposing] = useState(false);
  const [debouncedQuery, setDebouncedQuery] = useState('');

  const [words, setWords] = useState<HotWord[]>([]);
  const [loading, setLoading] = useState(true);
  const [skeletonLate, setSkeletonLate] = useState(false);

  // Title tooltip
  const [infoOpen, setInfoOpen] = useState(false);
  const infoWrapRef = useRef<HTMLSpanElement | null>(null);
  const infoButtonRef = useRef<HTMLButtonElement | null>(null);

  // Search box
  const searchBoxRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  // Add / edit / import dialog
  const [dialog, setDialog] = useState<DictDialog | null>(null);
  const [tokens, setTokens] = useState<string[]>([]);
  const [draft, setDraft] = useState('');
  const [draftError, setDraftError] = useState<string | null>(null);
  const [addSubmitting, setAddSubmitting] = useState(false);
  const [editValue, setEditValue] = useState('');
  const [editError, setEditError] = useState<string | null>(null);
  const [savingEdit, setSavingEdit] = useState(false);
  const [importing, setImporting] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);

  // Batch delete
  const [batchMode, setBatchMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [pendingDeleteIds, setPendingDeleteIds] = useState<string[] | null>(null);
  const [deleting, setDeleting] = useState(false);
  const batchReturnRef = useRef<HTMLElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (searchComposing) {
      return undefined;
    }
    const timer = setTimeout(() => {
      const next = searchInput.trim();
      if (next !== debouncedQuery) {
        setLoading(true);
        setDebouncedQuery(next);
      }
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [searchInput, searchComposing, debouncedQuery]);

  // Title tooltip: close on Escape or on an outside press
  useEffect(() => {
    if (!infoOpen) {
      return undefined;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setInfoOpen(false);
        infoButtonRef.current?.focus();
      }
    };
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (target && infoWrapRef.current && !infoWrapRef.current.contains(target)) {
        setInfoOpen(false);
      }
    };
    document.addEventListener('keydown', handleKeyDown);
    document.addEventListener('pointerdown', handlePointerDown);
    return () => {
      document.removeEventListener('keydown', handleKeyDown);
      document.removeEventListener('pointerdown', handlePointerDown);
    };
  }, [infoOpen]);

  // An open search box that is still empty folds away on an outside press (spec §3.5.3)
  useEffect(() => {
    if (!searchOpen) {
      return undefined;
    }
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (
        target &&
        searchBoxRef.current &&
        !searchBoxRef.current.contains(target) &&
        searchInput.trim().length === 0
      ) {
        setSearchOpen(false);
      }
    };
    document.addEventListener('pointerdown', handlePointerDown);
    return () => document.removeEventListener('pointerdown', handlePointerDown);
  }, [searchOpen, searchInput]);

  useEffect(() => {
    if (!searchOpen) {
      return undefined;
    }
    const timer = window.setTimeout(() => searchInputRef.current?.focus(), 0);
    return () => window.clearTimeout(timer);
  }, [searchOpen]);

  // Escape leaves batch mode (spec §3.5.5)
  const exitBatchMode = useCallback(() => {
    setBatchMode(false);
    setSelectedIds([]);
    const previous = batchReturnRef.current;
    batchReturnRef.current = null;
    window.setTimeout(() => {
      if (previous?.isConnected) {
        previous.focus();
        return;
      }
      listRef.current?.querySelector<HTMLElement>('.vd-dict__item')?.focus();
    }, 0);
  }, []);

  useEffect(() => {
    if (!batchMode) {
      return undefined;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && pendingDeleteIds === null) {
        exitBatchMode();
      }
    };
    document.addEventListener('keydown', handleKeyDown);
    return () => document.removeEventListener('keydown', handleKeyDown);
  }, [batchMode, pendingDeleteIds, exitBatchMode]);

  useEffect(() => {
    if (!loading) {
      return undefined;
    }
    const timer = window.setTimeout(() => setSkeletonLate(true), SKELETON_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [loading]);

  // The text field of the add and edit dialog receives the focus
  useEffect(() => {
    if (dialog?.mode !== 'add' && dialog?.mode !== 'edit') {
      return undefined;
    }
    const timer = window.setTimeout(() => {
      inputRef.current?.focus();
      if (dialog.mode === 'edit') {
        inputRef.current?.select();
      }
    }, 0);
    return () => window.clearTimeout(timer);
  }, [dialog]);

  const fetchWords = useCallback(async () => {
    setLoading(true);
    try {
      const page = await listHotWords({
        source: sourceFilter,
        query: debouncedQuery,
        cursor: null,
        limit: 200,
      });
      setWords(page.items);
      setSelectedIds((prev) => prev.filter((id) => page.items.some((item) => item.id === id)));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setLoading(false);
      setSkeletonLate(false);
    }
  }, [sourceFilter, debouncedQuery, onNotify, t]);

  useEffect(() => {
    let active = true;
    void listHotWords({
      source: sourceFilter,
      query: debouncedQuery,
      cursor: null,
      limit: 200,
    })
      .then((page) => {
        if (!active) {
          return;
        }
        setWords(page.items);
        setSelectedIds((prev) => prev.filter((id) => page.items.some((item) => item.id === id)));
      })
      .catch(() => {
        if (active) {
          onNotify('error', t('main.feedback.actionFailed'));
        }
      })
      .finally(() => {
        if (active) {
          setLoading(false);
          setSkeletonLate(false);
        }
      });
    return () => {
      active = false;
    };
  }, [sourceFilter, debouncedQuery, onNotify, t]);

  const openAddDialog = () => {
    setTokens([]);
    setDraft('');
    setDraftError(null);
    setDialog({ mode: 'add' });
  };

  const openEditDialog = (entry: HotWord) => {
    setEditValue(entry.word);
    setEditError(null);
    setDialog({ mode: 'edit', word: entry });
  };

  const openImportDialog = () => {
    setDialog({ mode: 'import' });
  };

  // `closeDialog` keeps the same identity across renders: the shared Dialog re-runs its focus
  // handling whenever `onClose` changes, and an inline function would pull the focus out of the
  // add-dialog input after the first typed character.
  const closeDialog = useCallback(() => {
    if (importing) {
      return;
    }
    setDialog(null);
    setTokens([]);
    setDraft('');
    setDraftError(null);
    setEditError(null);
  }, [importing]);
  const closeDeleteDialog = useCallback(() => {
    if (deleting) {
      return;
    }
    setPendingDeleteIds(null);
  }, [deleting]);

  /** Moves the draft into the token list. Returns the resulting list, or null when rejected. */
  const commitDraft = (): string[] | null => {
    const incoming = splitEntries(draft);
    if (incoming.length === 0) {
      setDraftError(null);
      return tokens;
    }
    const { merged, error } = mergeTokens(tokens, incoming);
    if (error) {
      setDraftError(
        error === 'tooLong'
          ? t('main.dictionary.wordTooLongError')
          : t('main.dictionary.tokenLimit', { max: MAX_SELECTION }),
      );
      return null;
    }
    setTokens(merged);
    setDraft('');
    setDraftError(null);
    return merged;
  };

  const removeToken = (index: number) => {
    setTokens((prev) => prev.filter((_, position) => position !== index));
  };

  const handleAddSubmit = async () => {
    if (addSubmitting) {
      return;
    }
    const list = commitDraft();
    if (list === null) {
      return;
    }
    if (list.length === 0) {
      setDraftError(t('main.dictionary.addEmptyError'));
      return;
    }

    setAddSubmitting(true);
    try {
      const result = await addHotWords({ words: list });
      closeDialog();
      await fetchWords();
      if (result.added > 0 && result.duplicated > 0) {
        onNotify(
          'success',
          t('main.dictionary.addWithDup', {
            added: result.added,
            duplicated: result.duplicated,
          }),
        );
      } else if (result.added > 0) {
        onNotify('success', t('main.dictionary.addSuccess', { count: result.added }));
      } else {
        onNotify(
          'info',
          t('main.dictionary.addOnlyDup', { duplicated: result.duplicated }),
        );
      }
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setAddSubmitting(false);
    }
  };

  const handleSaveEdit = async () => {
    if (dialog?.mode !== 'edit' || savingEdit) {
      return;
    }
    const trimmed = editValue.trim();
    if (!trimmed) {
      setEditError(t('main.dictionary.addEmptyError'));
      return;
    }
    if (trimmed.length > MAX_WORD_LENGTH) {
      setEditError(t('main.dictionary.wordTooLongError'));
      return;
    }
    setSavingEdit(true);
    try {
      await updateHotWord({ id: dialog.word.id, word: trimmed });
      closeDialog();
      await fetchWords();
      onNotify('success', t('main.dictionary.updateSuccess'));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setSavingEdit(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!pendingDeleteIds || pendingDeleteIds.length === 0 || deleting) {
      return;
    }
    setDeleting(true);
    try {
      const ids = [...pendingDeleteIds];
      await deleteHotWords({ ids });
      setPendingDeleteIds(null);
      setSelectedIds((prev) => prev.filter((id) => !ids.includes(id)));
      if (batchMode) {
        setBatchMode(false);
      }
      await fetchWords();
      onNotify('success', t('main.dictionary.deleteSuccess', { count: ids.length }));
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setDeleting(false);
    }
  };

  const handleImportTxt = async () => {
    if (importing) {
      return;
    }
    setImporting(true);
    try {
      let path = '';
      if (isMockBridge()) {
        path = 'hotwords.txt';
      } else {
        const nativePath = await pickTxtPathWithNativeDialog(t('main.dictionary.importDialogTitle'));
        if (nativePath === undefined) {
          // Native dialog unavailable: fall back to the webview file picker.
          const file = await pickTxtFileWithBrowserInput();
          if (!file) {
            onNotify('info', t('main.dictionary.importCancelled'));
            return;
          }
          const exposedPath = (file as File & { path?: unknown }).path;
          if (typeof exposedPath !== 'string' || !exposedPath.trim()) {
            onNotify('error', t('main.dictionary.importNoPath'));
            return;
          }
          path = exposedPath;
        } else if (nativePath === null) {
          onNotify('info', t('main.dictionary.importCancelled'));
          return;
        } else {
          path = nativePath;
        }
      }

      const result = await importHotWordsFile({ path });
      setDialog({ mode: 'importResult', result });
      await fetchWords();
    } catch {
      onNotify('error', t('main.feedback.actionFailed'));
    } finally {
      setImporting(false);
    }
  };

  const selectionFull = selectedIds.length >= MAX_SELECTION;
  const allVisibleSelected =
    words.length > 0 && words.every((entry) => selectedIds.includes(entry.id));

  const toggleSelected = (id: string) => {
    setSelectedIds((prev) => {
      if (prev.includes(id)) {
        return prev.filter((item) => item !== id);
      }
      if (prev.length >= MAX_SELECTION) {
        return prev;
      }
      return [...prev, id];
    });
  };

  const toggleSelectAll = () => {
    setSelectedIds((prev) => {
      if (allVisibleSelected) {
        return prev.filter((id) => !words.some((entry) => entry.id === id));
      }
      const merged = [...prev];
      for (const entry of words) {
        if (merged.length >= MAX_SELECTION) {
          break;
        }
        if (!merged.includes(entry.id)) {
          merged.push(entry.id);
        }
      }
      return merged;
    });
  };

  const enterBatchMode = (preselect?: string) => {
    batchReturnRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setBatchMode(true);
    setSelectedIds(preselect ? [preselect] : []);
  };

  const handleFilterChange = (tab: SourceFilterTab) => {
    if (tab !== sourceFilter) {
      setLoading(true);
    }
    setSourceFilter(tab);
    setSelectedIds([]);
  };

  const handleSearchKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Escape') {
      event.stopPropagation();
      setSearchInput('');
      setSearchOpen(false);
    }
  };

  const handleDraftKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
      event.preventDefault();
      commitDraft();
    } else if (event.key === 'Backspace' && draft.length === 0 && tokens.length > 0) {
      event.preventDefault();
      removeToken(tokens.length - 1);
    }
  };

  const menuItems: PageMenuItem[] = [
    {
      id: 'import',
      label: t('main.dictionary.importTxt'),
      icon: <Upload strokeWidth={1.8} />,
      testId: 'dictionary-import-btn',
      onSelect: openImportDialog,
    },
    {
      id: 'batch',
      label: t('main.dictionary.batchDelete'),
      icon: <Trash2 strokeWidth={1.8} />,
      testId: 'dictionary-batch-toggle',
      disabled: words.length === 0,
      onSelect: () => enterBatchMode(),
    },
  ];

  const isEmptySearch = debouncedQuery.length > 0 || sourceFilter !== 'all';
  const dialogTitle =
    dialog?.mode === 'add'
      ? t('main.dictionary.addDialogTitle')
      : dialog?.mode === 'edit'
        ? t('main.dictionary.editDialogTitle')
        : dialog?.mode === 'import'
          ? t('main.dictionary.importTxt')
          : dialog?.mode === 'importResult'
            ? t('main.dictionary.importComplete')
            : '';

  const dialogFooter =
    dialog?.mode === 'add' ? (
      <>
        <button
          type="button"
          className="vd-dict-dialog__btn vd-dict-dialog__btn--secondary"
          onClick={closeDialog}
        >
          {t('main.dictionary.batchCancel')}
        </button>
        <button
          type="button"
          className="vd-dict-dialog__btn vd-dict-dialog__btn--primary"
          disabled={addSubmitting}
          onClick={() => void handleAddSubmit()}
          data-testid="dictionary-add-submit"
        >
          {t('main.dictionary.addSubmit')}
        </button>
      </>
    ) : dialog?.mode === 'edit' ? (
      <>
        <button
          type="button"
          className="vd-dict-dialog__btn vd-dict-dialog__btn--secondary"
          onClick={closeDialog}
        >
          {t('main.dictionary.batchCancel')}
        </button>
        <button
          type="button"
          className="vd-dict-dialog__btn vd-dict-dialog__btn--primary"
          disabled={savingEdit}
          onClick={() => void handleSaveEdit()}
          data-testid="dictionary-edit-save"
        >
          {savingEdit ? t('main.dictionary.saving') : t('main.dictionary.saveWord')}
        </button>
      </>
    ) : dialog?.mode === 'import' ? (
      <button
        type="button"
        className="vd-dict-dialog__btn vd-dict-dialog__btn--secondary"
        disabled={importing}
        onClick={closeDialog}
      >
        {t('main.dictionary.batchCancel')}
      </button>
    ) : dialog?.mode === 'importResult' ? (
      <button
        type="button"
        className="vd-dict-dialog__btn vd-dict-dialog__btn--primary"
        onClick={closeDialog}
        data-testid="dictionary-import-close"
      >
        {t('main.dictionary.done')}
      </button>
    ) : undefined;

  const dialogClassName = `vd-dict-dialog ${dialog?.mode === 'edit' ? 'vd-dict-dialog--edit' : ''} ${
    dialog?.mode === 'importResult' ? 'vd-dict-dialog--result' : ''
  }`.trim();

  return (
    <div className="vd-pg vd-dict" data-testid="page-dictionary">
      <div className="vd-pg__title-row">
        <div className="vd-dict__heading">
          <h1 className="vd-pg__title">{t('main.dictionary.title')}</h1>
          <span
            ref={infoWrapRef}
            className={`vd-dict__tip ${infoOpen ? 'is-open' : ''}`}
            data-testid="dictionary-info"
          >
            <button
              type="button"
              ref={infoButtonRef}
              className="vd-dict__tip-btn"
              aria-label={t('main.dictionary.infoTrigger')}
              aria-expanded={infoOpen}
              onClick={() => setInfoOpen((prev) => !prev)}
              data-testid="dictionary-info-btn"
            >
              <Info strokeWidth={1.8} />
            </button>
            <span
              role="tooltip"
              id="dictionary-info-popover"
              className="vd-dict__tip-bubble"
              data-testid="dictionary-info-popover"
            >
              {t('main.dictionary.infoBody')}
            </span>
          </span>
        </div>
        <button
          type="button"
          className="vd-dict__add"
          onClick={openAddDialog}
          data-testid="dictionary-add-btn"
        >
          <span className="vd-dict__add-plus" aria-hidden="true">
            ＋
          </span>
          <span>{t('main.dictionary.addWord')}</span>
        </button>
      </div>

      {batchMode ? (
        <div
          className="vd-batch"
          role="toolbar"
          aria-label={t('main.dictionary.batchToolbarLabel')}
          data-testid="dictionary-batch-bar"
        >
          <button
            type="button"
            role="checkbox"
            aria-checked={allVisibleSelected}
            className="vd-batch__all"
            title={allVisibleSelected ? t('main.dictionary.deselectAll') : t('main.dictionary.selectAll')}
            onClick={toggleSelectAll}
            data-testid="dictionary-select-all"
          >
            <SelectionCheck checked={allVisibleSelected} />
            <span>{t('main.dictionary.selectedCount', { count: selectedIds.length })}</span>
          </button>
          {selectionFull ? (
            <span className="vd-dict__batch-limit">{t('main.dictionary.selectionLimit')}</span>
          ) : null}
          <div className="vd-batch__actions">
            <button
              type="button"
              className="vd-batch__cancel"
              title={t('main.dictionary.batchExit')}
              onClick={exitBatchMode}
              data-testid="dictionary-batch-cancel"
            >
              {t('main.dictionary.batchCancel')}
            </button>
            <button
              type="button"
              className="vd-batch__action is-danger vd-dict__batch-del"
              title={t('main.dictionary.deleteSelected')}
              aria-label={t('main.dictionary.deleteSelected')}
              disabled={selectedIds.length === 0}
              onClick={() => setPendingDeleteIds([...selectedIds])}
              data-testid="dictionary-batch-delete-btn"
            >
              <Trash2 />
            </button>
          </div>
        </div>
      ) : (
        <div className="vd-pg__toolbar">
          <div className="vd-seg" role="tablist" aria-label={t('main.dictionary.filtersLabel')}>
            {SOURCE_TABS.map((tab) => (
              <button
                key={tab}
                type="button"
                role="tab"
                aria-selected={sourceFilter === tab}
                className={`vd-seg__btn ${sourceFilter === tab ? 'is-active' : ''}`}
                data-testid={`dictionary-filter-${tab}`}
                onClick={() => handleFilterChange(tab)}
              >
                {tab === 'all'
                  ? t('main.dictionary.filterAll')
                  : tab === 'manual'
                    ? t('main.dictionary.filterManual')
                    : t('main.dictionary.filterAuto')}
              </button>
            ))}
          </div>

          <div className="vd-pg__actions vd-pg__actions--narrow vd-dict__tools">
            {loading && debouncedQuery ? (
              <span className="vd-dict__search-status" role="status">
                {t('main.dictionary.searching')}
              </span>
            ) : null}
            {searchOpen ? (
              <div
                ref={searchBoxRef}
                className="vd-dict__search is-open"
                role="search"
                data-testid="dictionary-search-box"
              >
                <button
                  type="button"
                  className="vd-dict__search-btn"
                  aria-label={t('main.dictionary.searchLabel')}
                  onClick={() => searchInputRef.current?.focus()}
                  data-testid="dictionary-search-btn"
                >
                  <Search />
                </button>
                <input
                  ref={searchInputRef}
                  type="text"
                  className="vd-dict__search-input"
                  value={searchInput}
                  aria-label={t('main.dictionary.searchLabel')}
                  placeholder={t('main.dictionary.searchPlaceholder')}
                  onChange={(event) => setSearchInput(event.target.value)}
                  onCompositionStart={() => setSearchComposing(true)}
                  onCompositionEnd={(event) => {
                    setSearchComposing(false);
                    setSearchInput(event.currentTarget.value);
                  }}
                  onKeyDown={handleSearchKeyDown}
                  data-testid="dictionary-search-input"
                />
                <button
                  type="button"
                  className={`vd-dict__search-clear ${searchInput ? 'is-visible' : ''}`}
                  aria-label={t('main.dictionary.clearSearch')}
                  tabIndex={searchInput ? 0 : -1}
                  onClick={() => {
                    setSearchInput('');
                    searchInputRef.current?.focus();
                  }}
                  data-testid="dictionary-search-clear"
                >
                  <CircleX />
                </button>
              </div>
            ) : (
              <button
                type="button"
                className="vd-pg__icon-btn"
                aria-label={t('main.dictionary.searchLabel')}
                onClick={() => setSearchOpen(true)}
                data-testid="dictionary-search-btn"
              >
                <Search />
              </button>
            )}
            <PageMenu
              className="vd-dict__menu"
              label={t('main.dictionary.moreActions')}
              items={menuItems}
              testId="dictionary-more-btn"
              menuTestId="dictionary-more-menu"
            />
          </div>
        </div>
      )}

      <div className="vd-dict__content">
        <div
          ref={listRef}
          className="vd-dict__list"
          role="list"
          aria-busy={loading}
          data-testid="dictionary-word-list"
        >
          {loading && words.length === 0 && skeletonLate
            ? Array.from({ length: 5 }, (_, index) => (
                <div
                  key={`skeleton-${index}`}
                  className="vd-dict__skeleton"
                  role="presentation"
                  aria-hidden="true"
                >
                  <span className="vd-dict__shimmer" />
                </div>
              ))
            : words.length === 0
              ? loading
                ? null
                : (
                    <p className="vd-dict__empty" role="status" data-testid="dictionary-empty">
                      {isEmptySearch
                        ? t('main.dictionary.emptySearchTitle')
                        : t('main.dictionary.emptyTitle')}
                    </p>
                  )
              : words.map((entry) => {
                  const isChecked = selectedIds.includes(entry.id);
                  const selectionDisabled = batchMode && !isChecked && selectionFull;
                  return (
                    <div
                      key={entry.id}
                      role="listitem"
                      tabIndex={0}
                      aria-selected={batchMode ? isChecked : undefined}
                      className={`vd-dict__item ${batchMode ? 'is-batch' : ''} ${
                        isChecked ? 'is-checked' : ''
                      } ${selectionDisabled ? 'is-disabled' : ''}`}
                      onClick={
                        batchMode && !selectionDisabled
                          ? () => toggleSelected(entry.id)
                          : undefined
                      }
                      onKeyDown={
                        batchMode && !selectionDisabled
                          ? (event) => {
                              if (event.key === 'Enter' || event.key === ' ') {
                                event.preventDefault();
                                toggleSelected(entry.id);
                              }
                            }
                          : undefined
                      }
                      data-testid={`dictionary-word-${entry.id}`}
                    >
                      <span className="vd-dict__select">
                        {batchMode || entry.source !== 'auto' ? null : (
                          <Leaf className="vd-dict__leaf" aria-hidden="true" />
                        )}
                        <button
                          type="button"
                          role="checkbox"
                          aria-checked={isChecked}
                          aria-label={t('main.dictionary.selectWord', { word: entry.word })}
                          className="vd-dict__check"
                          tabIndex={batchMode ? 0 : -1}
                          onClick={(event) => {
                            event.stopPropagation();
                            if (batchMode) {
                              if (!selectionDisabled) {
                                toggleSelected(entry.id);
                              }
                            } else {
                              enterBatchMode(entry.id);
                            }
                          }}
                          data-testid={`dictionary-checkbox-${entry.id}`}
                        >
                          <SelectionCheck checked={isChecked} />
                        </button>
                      </span>
                      <span className="vd-dict__word">
                        <span className="vd-dict__text">
                          <HighlightedWord word={entry.word} query={debouncedQuery} />
                        </span>
                      </span>
                      {batchMode ? null : (
                        <span className="vd-dict__actions">
                          {entry.editable ? (
                            <button
                              type="button"
                              className="vd-dict__act"
                              aria-label={t('main.dictionary.editWordNamed', { word: entry.word })}
                              title={t('main.dictionary.editWord')}
                              onClick={() => openEditDialog(entry)}
                              data-testid={`dictionary-edit-${entry.id}`}
                            >
                              <SquarePen />
                            </button>
                          ) : null}
                          <button
                            type="button"
                            className="vd-dict__act"
                            aria-label={t('main.dictionary.deleteWordNamed', { word: entry.word })}
                            title={t('main.dictionary.deleteWord')}
                            onClick={() => setPendingDeleteIds([entry.id])}
                            data-testid={`dictionary-delete-${entry.id}`}
                          >
                            <Trash2 />
                          </button>
                        </span>
                      )}
                    </div>
                  );
                })}
        </div>
      </div>

      {/* Add / edit / import dialog (spec §3.5.6) */}
      <Dialog
        open={dialog !== null}
        onClose={closeDialog}
        title={dialogTitle}
        size="lg"
        className={dialogClassName}
        footer={dialogFooter}
      >
        {dialog?.mode === 'add' ? (
          <div className="vd-dict-dialog__content">
            <div className="vd-dict-dialog__field">
              {tokens.length > 0 ? (
                <ul className="vd-dict-dialog__tokens" aria-label={t('main.dictionary.addWord')}>
                  {tokens.map((token, index) => (
                    <li key={`${token}-${index}`} className="vd-dict-dialog__token">
                      <span>{token}</span>
                      <button
                        type="button"
                        className="vd-dict-dialog__token-remove"
                        aria-label={t('main.dictionary.removeEntry', { word: token })}
                        onClick={() => removeToken(index)}
                      >
                        <X />
                      </button>
                    </li>
                  ))}
                </ul>
              ) : null}
              <div className="vd-dict-dialog__draft">
                <input
                  ref={inputRef}
                  type="text"
                  className="vd-dict-dialog__input"
                  value={draft}
                  aria-invalid={Boolean(draftError)}
                  placeholder={t('main.dictionary.addPlaceholder')}
                  onChange={(event) => {
                    setDraft(event.target.value);
                    setDraftError(null);
                  }}
                  onPaste={(event) => {
                    // Text with line breaks: one entry per line goes straight into the list.
                    const pasted = event.clipboardData.getData('text');
                    if (!/\r?\n/.test(pasted)) {
                      return;
                    }
                    event.preventDefault();
                    const { merged, error } = mergeTokens(
                      [...tokens, ...splitEntries(draft)],
                      splitEntries(pasted),
                    );
                    if (error) {
                      setDraftError(
                        error === 'tooLong'
                          ? t('main.dictionary.wordTooLongError')
                          : t('main.dictionary.tokenLimit', { max: MAX_SELECTION }),
                      );
                      return;
                    }
                    setTokens(merged);
                    setDraft('');
                    setDraftError(null);
                  }}
                  onKeyDown={handleDraftKeyDown}
                  data-testid="dictionary-add-input"
                />
                <button
                  type="button"
                  className="vd-dict-dialog__confirm"
                  aria-label={t('main.dictionary.confirmEntry')}
                  title={t('main.dictionary.confirmEntry')}
                  disabled={!draft.trim()}
                  onClick={commitDraft}
                  data-testid="dictionary-add-confirm"
                >
                  <CornerDownLeft />
                </button>
              </div>
            </div>
            <div className="vd-dict-dialog__meta">
              {draftError ? (
                <p className="vd-dict-dialog__error" role="alert">
                  {draftError}
                </p>
              ) : (
                <span />
              )}
              <span className="vd-dict-dialog__count">
                {t('main.dictionary.tokenCount', { count: tokens.length, max: MAX_SELECTION })}
              </span>
            </div>
          </div>
        ) : dialog?.mode === 'edit' ? (
          <div className="vd-dict-dialog__content">
            <input
              ref={inputRef}
              type="text"
              className="vd-dict-dialog__input"
              value={editValue}
              aria-invalid={Boolean(editError)}
              placeholder={t('main.dictionary.editPlaceholder')}
              onChange={(event) => {
                setEditValue(event.target.value);
                setEditError(null);
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  void handleSaveEdit();
                }
              }}
              data-testid="dictionary-edit-input"
            />
            {editError ? (
              <p className="vd-dict-dialog__error" role="alert">
                {editError}
              </p>
            ) : null}
          </div>
        ) : dialog?.mode === 'import' ? (
          <div className="vd-dict-dialog__content">
            <button
              type="button"
              className="vd-dict-dialog__drop"
              disabled={importing}
              onClick={() => void handleImportTxt()}
              data-testid="dictionary-import-pick"
            >
              {importing ? (
                <span className="vd-dict-dialog__spinner" aria-hidden="true" />
              ) : (
                <TxtIllustration />
              )}
              <strong>
                {importing ? t('main.dictionary.importing') : t('main.dictionary.dropTitle')}
              </strong>
              {importing ? null : <span>{t('main.dictionary.dropHint')}</span>}
            </button>
          </div>
        ) : dialog?.mode === 'importResult' ? (
          <div className="vd-dict-dialog__result" data-testid="dictionary-import-summary">
            <p className="vd-dict-dialog__done">
              <Check aria-hidden="true" />
              {t('main.dictionary.importComplete')}
            </p>
            <dl className="vd-dict-dialog__stats">
              <div>
                <dt>{t('main.dictionary.statTotal')}</dt>
                <dd>{dialog.result.total}</dd>
              </div>
              <div>
                <dt>{t('main.dictionary.statAdded')}</dt>
                <dd className="is-accent">{dialog.result.added}</dd>
              </div>
              <div>
                <dt>{t('main.dictionary.statDuplicated')}</dt>
                <dd>{dialog.result.duplicated}</dd>
              </div>
              <div>
                <dt>{t('main.dictionary.statFailed')}</dt>
                <dd className={dialog.result.failed.length > 0 ? 'is-danger' : undefined}>
                  {dialog.result.failed.length}
                </dd>
              </div>
            </dl>
            {dialog.result.failed.length > 0 ? (
              <div className="vd-dict-dialog__failures">
                <h3>{t('main.dictionary.importFailedListTitle')}</h3>
                <ul>
                  {dialog.result.failed.map((fail) => (
                    <li key={`${fail.line}-${fail.word}`} className="vd-dict-dialog__failure">
                      <span className="vd-dict-dialog__failure-line">
                        {t('main.dictionary.importLine', { line: fail.line })}
                      </span>
                      <span className="vd-dict-dialog__failure-word">{fail.word || '—'}</span>
                      <span className="vd-dict-dialog__failure-reason">
                        {fail.reason === 'emptyWord' || fail.reason === 'wordTooLong'
                          ? t(`main.dictionary.importFailReason.${fail.reason}`)
                          : t('main.dictionary.importFailReason.other')}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </div>
        ) : null}
      </Dialog>

      {/* Delete Confirmation Dialog */}
      <Dialog
        open={pendingDeleteIds !== null}
        onClose={closeDeleteDialog}
        title={t('main.dictionary.deleteConfirmTitle')}
        description={t('main.dictionary.deleteConfirmDesc', {
          count: pendingDeleteIds?.length ?? 0,
        })}
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setPendingDeleteIds(null)}>
              {t('main.dictionary.batchCancel')}
            </Button>
            <Button
              variant="danger"
              loading={deleting}
              onClick={() => void handleConfirmDelete()}
              data-testid="dictionary-delete-confirm"
            >
              {t('main.dictionary.deleteWord')}
            </Button>
          </>
        }
      />
    </div>
  );
}
