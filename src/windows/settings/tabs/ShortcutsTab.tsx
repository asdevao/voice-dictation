import { Keyboard, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  beginHotkeyCapture,
  endHotkeyCapture,
  isMockBridge,
  on,
} from '../../../bridge';
import { KeyCap } from '../../../components';
import { formatHotkey, useI18n } from '../../../i18n';
import type { HotkeyConfig, HotkeyKey } from '../../../types/ipc';
import {
  MAX_BINDINGS_PER_ACTION,
  type HotkeyAction,
  mapBrowserKeyCode,
  mapBrowserMouseButton,
  normalizeBinding,
  validateHotkeyCandidate,
} from '../hotkeyUtils';
import { extractErrorCode, formatSettingsError } from '../types';

export interface ShortcutsTabProps {
  hotkeys: HotkeyConfig;
  onSaveHotkeys: (next: HotkeyConfig) => Promise<boolean>;
}

interface CaptureTarget {
  action: HotkeyAction;
  /** Index into existing list, or equal to list.length when adding a new binding. */
  slotIndex: number;
}

export function ShortcutsTab({ hotkeys, onSaveHotkeys }: ShortcutsTabProps) {
  const { t } = useI18n();
  const [capture, setCapture] = useState<CaptureTarget | null>(null);
  const [liveKeys, setLiveKeys] = useState<HotkeyKey[]>([]);
  const [errorByAction, setErrorByAction] = useState<Partial<Record<HotkeyAction, string>>>({});
  /** Action whose hotkeys are being saved right now. */
  const [savingAction, setSavingAction] = useState<HotkeyAction | null>(null);
  /** Slot that produced the current error, so its frame keeps the error outline. */
  const [errorTarget, setErrorTarget] = useState<CaptureTarget | null>(null);
  const saving = savingAction !== null;

  const captureRef = useRef<CaptureTarget | null>(null);
  const hotkeysRef = useRef<HotkeyConfig>(hotkeys);
  const pressedSetRef = useRef<Set<HotkeyKey>>(new Set());
  const peakKeysRef = useRef<HotkeyKey[]>([]);
  const committedRef = useRef(false);

  useEffect(() => {
    captureRef.current = capture;
  }, [capture]);

  useEffect(() => {
    hotkeysRef.current = hotkeys;
  }, [hotkeys]);

  const stopCapture = useCallback(() => {
    const hadCapture = captureRef.current !== null;
    captureRef.current = null;
    pressedSetRef.current.clear();
    peakKeysRef.current = [];
    committedRef.current = false;
    setCapture(null);
    setLiveKeys([]);
    if (hadCapture) {
      void endHotkeyCapture().catch(() => {});
    }
  }, []);

  // Ensure capture stops cleanly on unmount
  useEffect(() => {
    return () => {
      if (captureRef.current !== null) {
        captureRef.current = null;
        void endHotkeyCapture().catch(() => {});
      }
    };
  }, []);

  const formatConflictError = useCallback(
    (conflictAction: HotkeyAction) =>
      t('settings.shortcuts.conflict', {
        action: t(
          conflictAction === 'dictate'
            ? 'settings.shortcuts.action.dictate'
            : 'settings.shortcuts.action.translate',
        ),
      }),
    [t],
  );

  const applyCapturedKeys = useCallback(
    async (keys: HotkeyKey[]) => {
      const target = captureRef.current;
      if (!target) {
        return;
      }

      const validation = validateHotkeyCandidate(
        hotkeysRef.current,
        target.action,
        target.slotIndex,
        keys,
      );

      stopCapture();

      if (!validation.ok) {
        const message =
          validation.code === 'duplicateHotkey' && validation.conflictAction
            ? formatConflictError(validation.conflictAction)
            : formatSettingsError(validation.code, t);
        setErrorByAction((prev) => ({ ...prev, [target.action]: message }));
        setErrorTarget(target);
        return;
      }

      setErrorByAction((prev) => ({ ...prev, [target.action]: undefined }));
      setErrorTarget(null);
      setSavingAction(target.action);
      try {
        await onSaveHotkeys(validation.next);
      } catch (err) {
        const otherAction: HotkeyAction =
          target.action === 'dictate' ? 'translate' : 'dictate';
        const message =
          extractErrorCode(err) === 'duplicateHotkey'
            ? formatConflictError(otherAction)
            : formatSettingsError(err, t);
        setErrorByAction((prev) => ({
          ...prev,
          [target.action]: message,
        }));
      } finally {
        setSavingAction(null);
      }
    },
    [formatConflictError, onSaveHotkeys, stopCapture, t],
  );

  // Listen to backend `hotkey:captured` events during capture
  useEffect(() => {
    if (!capture) {
      return;
    }
    const unlisten = on('hotkey:captured', (payload) => {
      if (!captureRef.current) {
        return;
      }
      if (payload.keys.includes('Escape')) {
        stopCapture();
        return;
      }
      void applyCapturedKeys(payload.keys);
    });

    return () => {
      unlisten();
    };
  }, [applyCapturedKeys, capture, stopCapture]);

  // Browser mock fallback: capture keyboard & mouse side/middle buttons in pure browser / Playwright
  useEffect(() => {
    if (!capture || !isMockBridge()) {
      return;
    }

    pressedSetRef.current.clear();
    peakKeysRef.current = [];
    committedRef.current = false;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (!captureRef.current) return;
      event.preventDefault();
      event.stopPropagation();

      if (event.code === 'Escape' || event.key === 'Escape') {
        stopCapture();
        return;
      }

      const mapped = mapBrowserKeyCode(event.code);
      if (!mapped) {
        return;
      }

      if (!pressedSetRef.current.has(mapped)) {
        pressedSetRef.current.add(mapped);
        const currentHeld = Array.from(pressedSetRef.current);
        if (currentHeld.length >= peakKeysRef.current.length) {
          peakKeysRef.current = currentHeld;
        }
        setLiveKeys(normalizeBinding(peakKeysRef.current));
      }
    };

    const handleKeyUp = (event: KeyboardEvent) => {
      if (!captureRef.current) return;
      event.preventDefault();
      event.stopPropagation();

      if (!committedRef.current && peakKeysRef.current.length > 0) {
        committedRef.current = true;
        const finalKeys = [...peakKeysRef.current];
        void applyCapturedKeys(finalKeys);
      }
    };

    const handleMouseDown = (event: MouseEvent) => {
      if (!captureRef.current) return;
      const targetEl = event.target as HTMLElement | null;
      if (targetEl?.closest('[data-hotkey-cancel="true"]')) {
        return;
      }

      const mapped = mapBrowserMouseButton(event.button);
      if (mapped) {
        event.preventDefault();
        event.stopPropagation();
        if (!pressedSetRef.current.has(mapped)) {
          pressedSetRef.current.add(mapped);
          const currentHeld = Array.from(pressedSetRef.current);
          if (currentHeld.length >= peakKeysRef.current.length) {
            peakKeysRef.current = currentHeld;
          }
          setLiveKeys(normalizeBinding(peakKeysRef.current));
        }
        return;
      }

      // Clicking inside the active capture frame with left/right mouse shows forbidden button hint
      if (targetEl?.closest('[data-hotkey-capture-box="true"]')) {
        event.preventDefault();
        event.stopPropagation();
        const forbidden = event.button === 2 ? 'MouseRight' : 'MouseLeft';
        void applyCapturedKeys([forbidden]);
      }
    };

    const handleMouseUp = (event: MouseEvent) => {
      if (!captureRef.current) return;
      const mapped = mapBrowserMouseButton(event.button);
      if (!mapped) return;
      event.preventDefault();
      event.stopPropagation();

      if (!committedRef.current && peakKeysRef.current.length > 0) {
        committedRef.current = true;
        const finalKeys = [...peakKeysRef.current];
        void applyCapturedKeys(finalKeys);
      }
    };

    const handleContextMenu = (event: MouseEvent) => {
      const targetEl = event.target as HTMLElement | null;
      if (targetEl?.closest('[data-hotkey-capture-box="true"]')) {
        event.preventDefault();
      }
    };

    window.addEventListener('keydown', handleKeyDown, true);
    window.addEventListener('keyup', handleKeyUp, true);
    window.addEventListener('mousedown', handleMouseDown, true);
    window.addEventListener('mouseup', handleMouseUp, true);
    window.addEventListener('contextmenu', handleContextMenu, true);

    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
      window.removeEventListener('keyup', handleKeyUp, true);
      window.removeEventListener('mousedown', handleMouseDown, true);
      window.removeEventListener('mouseup', handleMouseUp, true);
      window.removeEventListener('contextmenu', handleContextMenu, true);
    };
  }, [applyCapturedKeys, capture, stopCapture]);

  const startCapture = async (action: HotkeyAction, slotIndex: number) => {
    if (saving) return;
    if (captureRef.current) {
      stopCapture();
    }
    setErrorByAction((prev) => ({ ...prev, [action]: undefined }));
    setErrorTarget(null);
    const nextTarget: CaptureTarget = { action, slotIndex };
    captureRef.current = nextTarget;
    setCapture(nextTarget);
    setLiveKeys([]);
    try {
      await beginHotkeyCapture();
    } catch (err) {
      stopCapture();
      setErrorByAction((prev) => ({
        ...prev,
        [action]: formatSettingsError(err, t),
      }));
    }
  };

  const handleRemoveBinding = async (action: HotkeyAction, slotIndex: number) => {
    const list = hotkeys[action];
    if (list.length <= 1 || saving) {
      return;
    }
    if (captureRef.current?.action === action) {
      stopCapture();
    }
    const nextList = list.filter((_, idx) => idx !== slotIndex);
    setErrorByAction((prev) => ({ ...prev, [action]: undefined }));
    setErrorTarget(null);
    setSavingAction(action);
    try {
      await onSaveHotkeys({
        ...hotkeys,
        [action]: nextList,
      });
    } catch (err) {
      setErrorByAction((prev) => ({
        ...prev,
        [action]: formatSettingsError(err, t),
      }));
    } finally {
      setSavingAction(null);
    }
  };

  const sections: {
    action: HotkeyAction;
    title: string;
    description: string;
  }[] = [
    {
      action: 'dictate',
      title: t('settings.shortcuts.dictate.title'),
      description: t('settings.shortcuts.dictate.description'),
    },
    {
      action: 'translate',
      title: t('settings.shortcuts.translate.title'),
      description: t('settings.shortcuts.translate.description'),
    },
  ];

  const renderCaptureFrame = (testId: string, isNew: boolean) => (
    <div
      className="settings-hotkey-frame is-recording"
      data-hotkey-capture-box="true"
      data-testid={testId}
      role="status"
      aria-live="polite"
    >
      <div className="settings-hotkey-frame__keys">
        {liveKeys.length > 0 ? (
          <KeyCap keys={liveKeys} size="sm" />
        ) : (
          <span className="settings-hotkey-prompt">
            <Keyboard
              size={13}
              className="settings-hotkey-pulse"
              aria-hidden="true"
            />
            {isNew
              ? t('settings.shortcuts.capture.addPrompt')
              : t('settings.shortcuts.capture.reRecordPrompt')}
          </span>
        )}
      </div>
      <button
        type="button"
        className="settings-hotkey-remove"
        data-hotkey-cancel="true"
        aria-label={t('settings.shortcuts.capture.cancel')}
        title={t('settings.shortcuts.capture.cancel')}
        data-testid="shortcut-capture-cancel"
        onClick={stopCapture}
      >
        <X size={14} aria-hidden="true" />
      </button>
    </div>
  );

  return (
    <div
      className="settings-page"
      data-settings-page="shortcuts"
      data-testid="settings-tab-shortcuts"
    >
      <h1 className="settings-page__title">{t('settings.shortcuts.title')}</h1>

      <div className="settings-page__scroll">
        <section
          className="settings-card settings-card--shortcut"
          aria-label={t('settings.shortcuts.cardAriaLabel')}
        >
          <p className="settings-shortcut-hint">{t('settings.shortcuts.hint')}</p>

          {sections.map(({ action, title, description }) => {
            const bindings = hotkeys[action];
            const isAdding =
              capture?.action === action && capture.slotIndex === bindings.length;
            const atLimit = bindings.length >= MAX_BINDINGS_PER_ACTION;
            const errorText = errorByAction[action];

            return (
              <div
                key={action}
                className="settings-shortcut-row"
                data-testid={`shortcut-section-${action}`}
              >
                <div className="settings-shortcut-copy">
                  <strong>{title}</strong>
                  <span>{description}</span>
                </div>

                <div className="settings-shortcut-control">
                  <div className="settings-hotkey-list">
                    {bindings.map((binding, idx) => {
                      const isRecording =
                        capture?.action === action && capture.slotIndex === idx;

                      if (isRecording) {
                        return (
                          <div
                            key={`${action}-capture-${idx}`}
                            className="settings-hotkey-slot"
                          >
                            {renderCaptureFrame(`shortcut-capture-${action}-${idx}`, false)}
                          </div>
                        );
                      }

                      const removeDisabled = bindings.length <= 1 || saving;
                      const hasError =
                        errorTarget?.action === action && errorTarget.slotIndex === idx;

                      return (
                        <div
                          key={`${action}-slot-${idx}`}
                          className={
                            hasError
                              ? 'settings-hotkey-frame is-error'
                              : 'settings-hotkey-frame'
                          }
                          data-testid={`shortcut-slot-${action}-${idx}`}
                        >
                          <button
                            type="button"
                            className="settings-hotkey-keys"
                            aria-label={t('settings.shortcuts.slot.reRecord', {
                              keys: formatHotkey(binding),
                            })}
                            disabled={saving}
                            onClick={() => void startCapture(action, idx)}
                          >
                            <KeyCap keys={binding} size="sm" />
                          </button>
                          <button
                            type="button"
                            className="settings-hotkey-remove"
                            disabled={removeDisabled}
                            aria-label={
                              removeDisabled
                                ? t('settings.shortcuts.removeDisabled')
                                : t('settings.shortcuts.remove')
                            }
                            title={
                              removeDisabled
                                ? t('settings.shortcuts.removeDisabled')
                                : t('settings.shortcuts.remove')
                            }
                            data-testid={`shortcut-remove-${action}-${idx}`}
                            onClick={() => void handleRemoveBinding(action, idx)}
                          >
                            <X size={14} aria-hidden="true" />
                          </button>
                        </div>
                      );
                    })}

                    {isAdding ? (
                      <div className="settings-hotkey-slot">
                        {renderCaptureFrame(`shortcut-capture-${action}-add`, true)}
                      </div>
                    ) : null}
                  </div>

                  {errorText ? (
                    <div
                      className="settings-hotkey-feedback is-error"
                      role="alert"
                      data-testid={`shortcut-error-${action}`}
                    >
                      {errorText}
                    </div>
                  ) : savingAction === action ? (
                    <div className="settings-hotkey-feedback" role="status">
                      <span className="settings-hotkey-spinner" aria-hidden="true" />
                      {t('settings.shortcuts.saving')}
                    </div>
                  ) : null}

                  {isAdding ? null : atLimit ? (
                    <span className="settings-hotkey-limit">
                      {t('settings.shortcuts.limitHint')}
                    </span>
                  ) : (
                    <button
                      type="button"
                      className="settings-hotkey-add"
                      disabled={saving}
                      data-testid={`shortcut-add-${action}`}
                      onClick={() => void startCapture(action, bindings.length)}
                    >
                      {t('settings.shortcuts.add')}
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </section>
      </div>
    </div>
  );
}
