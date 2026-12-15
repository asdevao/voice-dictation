import { useEffect, useState } from 'react';
import { hasTauriRuntime } from '../bridge';
import { useI18n } from '../i18n';
import './WindowControls.css';

export type WindowControlsVariant = 'main' | 'settings';

export interface WindowControlsProps {
  variant: WindowControlsVariant;
  onMinimize?: () => void;
  onMaximize?: () => void;
  onClose?: () => void;
  showMaximize?: boolean;
  className?: string;
}

async function getTauriCurrentWindow() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  return getCurrentWindow();
}

function MinimizeIcon() {
  return (
    <svg
      className="vd-window-controls__icon"
      width="20"
      height="20"
      viewBox="0 0 20 20"
      fill="none"
      aria-hidden="true"
    >
      <rect x="5" y="9.5" width="10" height="1.15" rx="0.575" fill="currentColor" />
    </svg>
  );
}

function MaximizeIcon() {
  return (
    <svg
      className="vd-window-controls__icon"
      width="20"
      height="20"
      viewBox="0 0 20 20"
      fill="none"
      aria-hidden="true"
    >
      <rect
        x="4.5"
        y="4.5"
        width="11"
        height="11"
        rx="1.5"
        stroke="currentColor"
        strokeWidth="1.15"
      />
    </svg>
  );
}

function RestoreIcon() {
  return (
    <svg
      className="vd-window-controls__icon"
      width="20"
      height="20"
      viewBox="0 0 20 20"
      fill="none"
      aria-hidden="true"
    >
      <path
        d="M6.75 6.5V5.25C6.75 4.42 7.42 3.75 8.25 3.75H14.75C15.58 3.75 16.25 4.42 16.25 5.25V11.75C16.25 12.58 15.58 13.25 14.75 13.25H13.5"
        stroke="currentColor"
        strokeWidth="1.15"
        strokeLinecap="round"
      />
      <rect
        x="3.75"
        y="6.75"
        width="9.5"
        height="9.5"
        rx="1.5"
        stroke="currentColor"
        strokeWidth="1.15"
      />
    </svg>
  );
}

function CloseIcon() {
  return (
    <svg
      className="vd-window-controls__icon"
      width="20"
      height="20"
      viewBox="0 0 20 20"
      fill="none"
      aria-hidden="true"
    >
      <path
        d="M5.25 5.25L14.75 14.75M14.75 5.25L5.25 14.75"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
      />
    </svg>
  );
}

export function WindowControls({
  variant,
  onMinimize,
  onMaximize,
  onClose,
  showMaximize,
  className,
}: WindowControlsProps) {
  const { t } = useI18n();
  const canMaximize = showMaximize ?? variant === 'main';
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (typeof document === 'undefined') {
      return;
    }
    const root = document.documentElement;
    root.classList.add('windowsCustomTitlebarRoot');
    return () => {
      root.classList.remove('windowsCustomTitlebarRoot');
      root.classList.remove('windowsMainWindowMaximized');
    };
  }, []);

  useEffect(() => {
    if (typeof document === 'undefined') {
      return;
    }
    document.documentElement.classList.toggle(
      'windowsMainWindowMaximized',
      variant === 'main' && maximized,
    );
  }, [variant, maximized]);

  useEffect(() => {
    if (!canMaximize || !hasTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenResize: (() => void) | null = null;

    const syncMaximized = async () => {
      try {
        const win = await getTauriCurrentWindow();
        const isMax = await win.isMaximized();
        if (active) {
          setMaximized(isMax);
        }
        const unlisten = await win.onResized(() => {
          void win
            .isMaximized()
            .then((next) => {
              if (active) {
                setMaximized(next);
              }
            })
            .catch(() => {});
        });
        if (active) {
          unlistenResize = unlisten;
        } else {
          unlisten();
        }
      } catch {
        // Gracefully ignore window state errors outside Tauri shell.
      }
    };

    void syncMaximized();

    return () => {
      active = false;
      if (unlistenResize) {
        unlistenResize();
        unlistenResize = null;
      }
    };
  }, [canMaximize]);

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
      setMaximized((prev) => !prev);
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

  const handleDragDoubleClick = () => {
    if (!canMaximize) {
      return;
    }
    // In Tauri runtime, data-tauri-drag-region already handles double-click toggleMaximize natively.
    if (hasTauriRuntime()) {
      return;
    }
    handleMaximize();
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

  const classes = ['vd-window-controls', `vd-window-controls--${variant}`, className]
    .filter(Boolean)
    .join(' ');

  const minimizeLabel = t('common.window.minimize');
  const maximizeLabel = maximized ? t('common.window.restore') : t('common.window.maximize');
  const closeLabel = t('common.window.close');

  return (
    <div
      className={classes}
      role="toolbar"
      aria-label={t('common.window.controls')}
      data-tauri-drag-region
      data-variant={variant}
      data-testid="window-controls"
    >
      <div
        className="vd-window-controls__drag"
        data-tauri-drag-region
        data-testid="window-controls-drag"
        onDoubleClick={handleDragDoubleClick}
      />

      <div className="vd-window-controls__group">
        <button
          type="button"
          tabIndex={-1}
          className="vd-window-controls__btn"
          onClick={handleMinimize}
          aria-label={minimizeLabel}
          title={minimizeLabel}
          data-testid="window-control-minimize"
        >
          <MinimizeIcon />
        </button>

        {canMaximize ? (
          <button
            type="button"
            tabIndex={-1}
            className="vd-window-controls__btn"
            onClick={handleMaximize}
            aria-label={maximizeLabel}
            title={maximizeLabel}
            data-maximized={maximized ? 'true' : 'false'}
            data-testid="window-control-maximize"
          >
            {maximized ? <RestoreIcon /> : <MaximizeIcon />}
          </button>
        ) : null}

        <button
          type="button"
          tabIndex={-1}
          className="vd-window-controls__btn vd-window-controls__btn--close"
          onClick={handleClose}
          aria-label={closeLabel}
          title={closeLabel}
          data-testid="window-control-close"
        >
          <CloseIcon />
        </button>
      </div>
    </div>
  );
}
