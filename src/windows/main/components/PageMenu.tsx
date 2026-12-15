import { Ellipsis } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';

export interface PageMenuItem {
  id: string;
  label: string;
  icon?: ReactNode;
  danger?: boolean;
  disabled?: boolean;
  testId?: string;
  onSelect: () => void;
}

export interface PageMenuProps {
  /** Accessible name of the button that opens the menu. */
  label: string;
  items: PageMenuItem[];
  testId?: string;
  menuTestId?: string;
  /** Leading icon of the menu; shown before the items. */
  leadingIcon?: ReactNode;
  icon?: ReactNode;
  className?: string;
}

/**
 * Three-dot button with a drop-down menu. The menu closes on an outside press
 * or on Escape and opens upwards when it would leave the window at the bottom.
 */
export function PageMenu({
  label,
  items,
  testId,
  menuTestId,
  leadingIcon,
  icon,
  className,
}: PageMenuProps) {
  const [open, setOpen] = useState(false);
  const [menuUp, setMenuUp] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setOpen(false);
      }
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  return (
    <div
      ref={rootRef}
      className={`vd-menu-anchor ${className ?? ''}`.trim()}
    >
      <button
        type="button"
        className="vd-pg__icon-btn"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        data-testid={testId}
        onClick={(event) => {
          const anchor = event.currentTarget.getBoundingClientRect();
          const menuHeight = items.length * 32 + 14;
          setMenuUp(anchor.bottom + 6 + menuHeight > window.innerHeight);
          setOpen((value) => !value);
        }}
      >
        {icon ?? <Ellipsis aria-hidden="true" />}
      </button>
      {open ? (
        <div className={`vd-menu ${menuUp ? 'is-up' : ''}`} role="menu" data-testid={menuTestId}>
          {leadingIcon}
          {items.map((item) => (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              className={`vd-menu__item ${item.danger ? 'is-danger' : ''}`}
              disabled={item.disabled}
              data-testid={item.testId}
              onClick={() => {
                setOpen(false);
                item.onSelect();
              }}
            >
              {item.icon}
              <span>{item.label}</span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/** 16x16 round selection circle with a tick when checked. */
export function SelectionCheck({ checked = false }: { checked?: boolean }) {
  return (
    <span className={`vd-check ${checked ? 'is-checked' : ''}`} aria-hidden="true">
      <svg viewBox="0 0 16 16" width="16" height="16" focusable="false">
        <circle className="vd-check__outline" cx="8" cy="8" r="7.5" />
        <path className="vd-check__tick" d="M4.7 8.3 7 10.5l4.4-5" />
      </svg>
    </span>
  );
}
