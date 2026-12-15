import {
  AlertTriangle,
  Check,
  Copy,
  EllipsisVertical,
  type LucideIcon,
} from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useI18n } from '../../../i18n';
import type { HistoryItem } from '../../../types/ipc';
import { formatShortTime } from '../types';
import { SelectionCheck } from './PageMenu';

/** One entry of the row's "more" menu. */
export interface RecordRowAction {
  id: string;
  label: string;
  icon: LucideIcon;
  danger?: boolean;
  disabled?: boolean;
  testId?: string;
  onSelect: () => void;
}

export interface RecordRowProps {
  item: HistoryItem;
  /** `data-testid` of the row element. */
  testId: string;
  /**
   * Prefix for the test ids of the row's buttons
   * (`${idPrefix}-open-<recordId>`, `${idPrefix}-copy-<recordId>`, `${idPrefix}-more-<recordId>`,
   * `${idPrefix}-checkbox-<recordId>`).
   */
  idPrefix: string;
  /**
   * Shows the mode tag. `inline` (Home「今天」list) takes a column at the right of the
   * text; `overlay` (History) floats over the right end of the row and yields to the
   * hover actions.
   */
  modeTag?: 'inline' | 'overlay';
  copied?: boolean;
  /** Omit when the record has no text: a blank placeholder keeps the layout. */
  onCopy?: () => void;
  copyLabel: string;
  moreLabel: string;
  /**
   * Menu actions of the「more」button. Pass a function when the actions close over event
   * handlers: the row calls it while rendering, which keeps the caller's render free of calls
   * into functions that read refs.
   */
  actions?: RecordRowAction[] | (() => RecordRowAction[]);
  /** When given, the row body is a button that opens the record. */
  onOpen?: () => void;
  openLabel?: string;
  selectionMode?: boolean;
  selected?: boolean;
  onToggleSelected?: () => void;
  selectLabel?: string;
  /** Extra line rendered below the text. */
  hint?: ReactNode;
}

export function RecordRow({
  item,
  testId,
  idPrefix,
  modeTag,
  copied = false,
  onCopy,
  copyLabel,
  moreLabel,
  actions = [],
  onOpen,
  openLabel,
  selectionMode = false,
  selected = false,
  onToggleSelected,
  selectLabel,
  hint,
}: RecordRowProps) {
  const { lang, t } = useI18n();
  const rowActions = typeof actions === 'function' ? actions() : actions;
  const [menuOpen, setMenuOpen] = useState(false);
  // The menu is rendered in a portal with fixed coordinates so that no list frame can clip it.
  const [menuPos, setMenuPos] = useState<{ left: number; top: number } | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const rootRef = useRef<HTMLElement | null>(null);
  const [actionsHeld, setActionsHeld] = useState(false);

  const displayText = item.resultText || item.sourceText;
  const isFailed = item.status === 'failed';
  const hasTranslation = item.mode === 'translate' && Boolean(item.resultText);

  // The menu closes on an outside press, on Escape, or when the page scrolls under it.
  useEffect(() => {
    if (!menuOpen) {
      return undefined;
    }
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!rootRef.current?.contains(target) && !menuRef.current?.contains(target)) {
        setMenuOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setMenuOpen(false);
      }
    };
    const close = () => setMenuOpen(false);
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    window.addEventListener('scroll', close, true);
    window.addEventListener('resize', close);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('scroll', close, true);
      window.removeEventListener('resize', close);
    };
  }, [menuOpen]);

  const modeLabel = t(item.mode === 'translate' ? 'main.badge.translate' : 'main.badge.dictate');

  let content: ReactNode;
  if (hasTranslation) {
    content = (
      <>
        <span className="vd-hrow__source">{item.sourceText || '—'}</span>
        <span className="vd-hrow__text">{item.resultText}</span>
      </>
    );
  } else {
    content = <span className={`vd-hrow__text ${isFailed ? 'is-failed' : ''}`}>{displayText || '—'}</span>;
  }

  const classes = [
    'vd-hrow',
    isFailed ? 'is-error' : '',
    hint ? 'has-extra' : '',
    menuOpen ? 'is-menu-open' : '',
    modeTag === 'inline' ? 'has-inline-mode' : '',
    modeTag === 'overlay' ? 'has-overlay-mode' : '',
    selectionMode || onToggleSelected ? 'is-selectable' : '',
    selectionMode ? 'is-selection-mode' : '',
    selected ? 'is-selected' : '',
    actionsHeld ? 'is-actions-held' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const mainClasses = 'vd-hrow__main';

  const body = (
    <>
      <time className="vd-hrow__time" dateTime={new Date(item.createdAt).toISOString()}>
        {formatShortTime(item.createdAt, lang)}
      </time>
      <span className={`vd-hrow__content ${hasTranslation ? 'is-translation' : ''}`}>
        {content}
        {hint}
      </span>
    </>
  );

  return (
    <article ref={rootRef} className={classes} data-testid={testId}>
      {/* The checkbox exists whenever the row can be selected: it is revealed by hovering
          the row (checking it then starts batch selection) and stays visible in batch mode. */}
      {selectionMode || onToggleSelected ? (
        <button
          type="button"
          role="checkbox"
          aria-checked={selected}
          aria-label={selectLabel ?? t('main.history.selectItem')}
          className="vd-hrow__check"
          tabIndex={selectionMode ? 0 : -1}
          data-testid={`${idPrefix}-checkbox-${item.id}`}
          onClick={(event) => {
            event.stopPropagation();
            onToggleSelected?.();
          }}
        >
          <SelectionCheck checked={selected} />
        </button>
      ) : null}

      {selectionMode ? (
        <div
          className={`${mainClasses} is-select-target`}
          role="checkbox"
          aria-checked={selected}
          tabIndex={0}
          onClick={() => onToggleSelected?.()}
          onKeyDown={(event) => {
            if (event.key === ' ' || event.key === 'Enter') {
              event.preventDefault();
              onToggleSelected?.();
            }
          }}
        >
          {body}
        </div>
      ) : onOpen ? (
        <button
          type="button"
          className={`${mainClasses} is-open-target`}
          aria-label={openLabel}
          data-testid={`${idPrefix}-open-${item.id}`}
          onClick={onOpen}
        >
          {body}
        </button>
      ) : (
        <div className={mainClasses}>{body}</div>
      )}

      {modeTag ? <span className="vd-hrow__mode">{modeLabel}</span> : null}

      {selectionMode ? null : (
        <div
          className="vd-hrow__actions"
          onMouseEnter={() => setActionsHeld(true)}
          onMouseLeave={() => setActionsHeld(false)}
        >
          {onCopy ? (
            <button
              type="button"
              className="vd-hrow__act"
              aria-label={copyLabel}
              data-testid={`${idPrefix}-copy-${item.id}`}
              onClick={(event) => {
                event.stopPropagation();
                onCopy();
              }}
            >
              {copied ? <Check size={15} aria-hidden="true" /> : <Copy size={15} aria-hidden="true" />}
            </button>
          ) : (
            <span className="vd-hrow__act-placeholder" aria-hidden="true" />
          )}
          {rowActions.length > 0 ? (
            <div className="vd-hrow__menu-anchor">
              <button
                type="button"
                className="vd-hrow__act"
                aria-label={moreLabel}
                aria-haspopup="menu"
                aria-expanded={menuOpen}
                data-testid={`${idPrefix}-more-${item.id}`}
                onClick={(event) => {
                  event.stopPropagation();
                  const anchor = event.currentTarget.getBoundingClientRect();
                  const width = 112;
                  const height = rowActions.length * 32 + 12;
                  const left = Math.max(8, anchor.right - width);
                  // Opens under the button, or above it when there is no room below.
                  const top =
                    anchor.bottom + 5 + height <= window.innerHeight - 8
                      ? anchor.bottom + 5
                      : Math.max(8, anchor.top - 5 - height);
                  setMenuPos({ left, top });
                  setMenuOpen((open) => !open);
                }}
              >
                <EllipsisVertical size={16} aria-hidden="true" />
              </button>
              {menuOpen && menuPos
                ? createPortal(
                    <div
                      ref={menuRef}
                      className="vd-hrow__menu"
                      role="menu"
                      style={{ left: menuPos.left, top: menuPos.top }}
                      data-testid={`${idPrefix}-menu-${item.id}`}
                    >
                      {rowActions.map((action) => (
                        <button
                          key={action.id}
                          type="button"
                          role="menuitem"
                          className={`vd-hrow__menu-item ${action.danger ? 'is-danger' : ''}`}
                          disabled={action.disabled}
                          data-testid={action.testId}
                          onClick={(event) => {
                            event.stopPropagation();
                            setMenuOpen(false);
                            action.onSelect();
                          }}
                        >
                          <action.icon size={15} aria-hidden="true" />
                          <span>{action.label}</span>
                        </button>
                      ))}
                    </div>,
                    document.body,
                  )
                : null}
            </div>
          ) : null}
        </div>
      )}
    </article>
  );
}

/** Standard hint line for a failed record that kept its recognised text. */
export function RecordIncompleteHint({ label }: { label: string }) {
  return (
    <span className="vd-hrow__incomplete">
      <AlertTriangle size={16} aria-hidden="true" />
      <span>{label}</span>
    </span>
  );
}
