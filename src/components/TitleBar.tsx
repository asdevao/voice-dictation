import { Copy, Minus, Square, X } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import { hasTauriRuntime } from '../bridge';
import { useI18n } from '../i18n';
import './TitleBar.css';

/**
 * @deprecated Full-width title bars were replaced by floating {@link WindowControls} (spec §3.0, §4.1).
 */
export interface TitleBarProps {
  title?: ReactNode;
  icon?: ReactNode;
  left?: ReactNode;
  right?: ReactNode;
  hideMinimize?: boolean;
  hideMaximize?: boolean;
  hideClose?: boolean;
  compact?: boolean;
  onMinimize?: () => void;
  onMaximize?: () => void;
  onClose?: () => void;
  className?: string;
}

async function getTauriCurrentWindow() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  return getCurrentWindow();
}

export function TitleBar({
  title,
  icon,
  left,
  right,
  hideMinimize = false,
  hideMaximize = false,
  hideClose = false,
  compact = false,
  onMinimize,
  onMaximize,
  onClose,
  className,
}: TitleBarProps) {
  const { t } = useI18n();
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (hideMaximize || !hasTauriRuntime()) {
      return;
    }
    let active = true;
    void getTauriCurrentWindow()
      .then((win) => win.isMaximized())
      .then((value) => {
        if (active) {
          setMaximized(value);
        }
      })
      .catch(() => {
        // Gracefully ignore window state errors outside Tauri shell.
      });

    return () => {
      active = false;
    };
  }, [hideMaximize]);

  const handleMinimize = () => {
    if (onMinimize) {
      onMinimize();
      return;
    }
    if (!hasTauriRuntime()) {
      return;
    }
    void getTauriCurrentWindow()
      .then((win) => win.minimize())
      .catch(() => {});
  };

  const handleMaximize = () => {
    if (onMaximize) {
      onMaximize();
      return;
    }
    if (!hasTauriRuntime()) {
      setMaximized((prev) => !prev);
      return;
    }
    void getTauriCurrentWindow()
      .then(async (win) => {
        await win.toggleMaximize();
        const next = await win.isMaximized();
        setMaximized(next);
      })
      .catch(() => {});
  };

  const handleClose = () => {
    if (onClose) {
      onClose();
      return;
    }
    if (!hasTauriRuntime()) {
      return;
    }
    void getTauriCurrentWindow()
      .then((win) => win.close())
      .catch(() => {});
  };

  const classes = ['vd-titlebar', compact ? 'vd-titlebar--compact' : '', className]
    .filter(Boolean)
    .join(' ');

  return (
    <header className={classes} data-tauri-drag-region>
      <div className="vd-titlebar__left" data-tauri-drag-region>
        {left ? <div className="vd-titlebar__slot">{left}</div> : null}
        {icon || title ? (
          <div className="vd-titlebar__brand" data-tauri-drag-region>
            {icon ? <span className="vd-titlebar__icon">{icon}</span> : null}
            {title ? <span className="vd-titlebar__title">{title}</span> : null}
          </div>
        ) : null}
      </div>

      <div className="vd-titlebar__drag-spacer" data-tauri-drag-region />

      <div className="vd-titlebar__right">
        {right ? <div className="vd-titlebar__slot">{right}</div> : null}
        <div className="vd-titlebar__controls">
          {!hideMinimize ? (
            <button
              type="button"
              className="vd-titlebar__control"
              onClick={handleMinimize}
              aria-label={t('common.window.minimize')}
            >
              <Minus size={14} />
            </button>
          ) : null}
          {!hideMaximize ? (
            <button
              type="button"
              className="vd-titlebar__control"
              onClick={handleMaximize}
              aria-label={
                maximized ? t('common.window.restore') : t('common.window.maximize')
              }
            >
              {maximized ? <Copy size={12} /> : <Square size={12} />}
            </button>
          ) : null}
          {!hideClose ? (
            <button
              type="button"
              className="vd-titlebar__control vd-titlebar__control--close"
              onClick={handleClose}
              aria-label={t('common.window.close')}
            >
              <X size={14} />
            </button>
          ) : null}
        </div>
      </div>
    </header>
  );
}
