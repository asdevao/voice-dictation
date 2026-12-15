import { X } from 'lucide-react';
import { useEffect, useId, useRef, type MouseEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useI18n } from '../i18n';
import './Dialog.css';

export type DialogSize = 'sm' | 'md' | 'lg';

export interface DialogProps {
  open: boolean;
  onClose: () => void;
  title?: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
  footer?: ReactNode;
  size?: DialogSize;
  closeOnBackdrop?: boolean;
  closeOnEscape?: boolean;
  hideCloseButton?: boolean;
  ariaLabel?: string;
  className?: string;
}

export function Dialog({
  open,
  onClose,
  title,
  description,
  children,
  footer,
  size = 'md',
  closeOnBackdrop = true,
  closeOnEscape = true,
  hideCloseButton = false,
  ariaLabel,
  className,
}: DialogProps) {
  const { t } = useI18n();
  const titleId = useId();
  const descId = useId();
  const panelRef = useRef<HTMLDivElement | null>(null);
  // The close callbacks are read through refs so that the focus handling below
  // depends on `open` only. A parent that passes a new function on every render
  // would otherwise make this component move the focus on each keystroke.
  const onCloseRef = useRef(onClose);
  const closeOnEscapeRef = useRef(closeOnEscape);

  useEffect(() => {
    onCloseRef.current = onClose;
    closeOnEscapeRef.current = closeOnEscape;
  });

  useEffect(() => {
    if (!open) {
      return;
    }

    const previousActive =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;

    panelRef.current?.focus();

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && closeOnEscapeRef.current) {
        event.stopPropagation();
        onCloseRef.current();
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      previousActive?.focus();
    };
  }, [open]);

  if (!open) {
    return null;
  }

  const handleBackdropClick = (event: MouseEvent<HTMLDivElement>) => {
    if (closeOnBackdrop && event.target === event.currentTarget) {
      onClose();
    }
  };

  const panelClasses = ['vd-dialog__panel', `vd-dialog__panel--${size}`, className]
    .filter(Boolean)
    .join(' ');

  const content = (
    <div className="vd-dialog__backdrop" onMouseDown={handleBackdropClick}>
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={title ? titleId : undefined}
        aria-describedby={description ? descId : undefined}
        aria-label={!title ? ariaLabel : undefined}
        tabIndex={-1}
        className={panelClasses}
      >
        {title || !hideCloseButton ? (
          <header className="vd-dialog__header">
            <div className="vd-dialog__headings">
              {title ? (
                <h2 id={titleId} className="vd-dialog__title">
                  {title}
                </h2>
              ) : null}
              {description ? (
                <p id={descId} className="vd-dialog__description">
                  {description}
                </p>
              ) : null}
            </div>
            {!hideCloseButton ? (
              <button
                type="button"
                className="vd-dialog__close"
                onClick={onClose}
                aria-label={t('common.dialog.close')}
              >
                <X size={16} />
              </button>
            ) : null}
          </header>
        ) : null}
        {children !== undefined && children !== null ? (
          <div className="vd-dialog__body">{children}</div>
        ) : null}
        {footer ? <footer className="vd-dialog__footer">{footer}</footer> : null}
      </div>
    </div>
  );

  if (typeof document === 'undefined' || !document.body) {
    return content;
  }

  return createPortal(content, document.body);
}
