import { AlertCircle, Check, Loader2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { checkMicrophone, openWindowsMicrophoneSettings } from '../../../bridge';
import { useI18n } from '../../../i18n';
import type { TestResult } from '../../../types/ipc';
import { formatSettingsError } from '../types';

type MicCheckState =
  | 'notChecked'
  | 'ok'
  | 'notFound'
  | 'noSignal'
  | 'unavailable';

function mapCheckResultState(result: TestResult): MicCheckState {
  if (result.ok || result.code === 'ok') return 'ok';
  if (result.code === 'notFound' || result.code === 'noDevice') return 'notFound';
  if (result.code === 'noSignal') return 'noSignal';
  return 'unavailable';
}

const PROBLEM_STATES: readonly MicCheckState[] = ['notFound', 'noSignal', 'unavailable'];

/**
 * Permissions page (spec §4.6): one card with a single "Microphone" row.
 * The row shows the check result on the left and the check / open-settings
 * buttons on the right; errors appear in an inline line under the card.
 */
export function PermissionsTab() {
  const { t } = useI18n();
  const [resultState, setResultState] = useState<MicCheckState>('notChecked');
  const [checking, setChecking] = useState(false);
  const [inlineError, setInlineError] = useState<string | null>(null);

  const runCheck = useCallback(async () => {
    setChecking(true);
    setInlineError(null);
    try {
      const result = await checkMicrophone();
      setResultState(mapCheckResultState(result));
    } catch (err) {
      setResultState('unavailable');
      setInlineError(formatSettingsError(err, t));
    } finally {
      setChecking(false);
    }
  }, [t]);

  // Run once when the page opens; the ref keeps the latest translator without
  // re-running the check when the UI language changes.
  const runCheckRef = useRef(runCheck);
  useEffect(() => {
    runCheckRef.current = runCheck;
  });
  useEffect(() => {
    void runCheckRef.current();
  }, []);

  const handleOpenSystemMicSettings = async () => {
    try {
      await openWindowsMicrophoneSettings();
    } catch (err) {
      setInlineError(formatSettingsError(err, t));
    }
  };

  const checkedBefore = resultState !== 'notChecked';
  const granted = resultState === 'ok';
  const hasProblem = PROBLEM_STATES.includes(resultState);

  const resultText = (() => {
    switch (resultState) {
      case 'ok':
        return t('settings.permissions.result.ok');
      case 'notFound':
        return t('settings.permissions.result.notFound');
      case 'noSignal':
        return t('settings.permissions.result.noSignal');
      case 'unavailable':
        return t('settings.permissions.result.unavailable');
      default:
        return t('settings.permissions.microphone.description');
    }
  })();

  const resultClass = granted
    ? 'settings-permission-result is-ok'
    : hasProblem
      ? 'settings-permission-result is-problem'
      : 'settings-permission-result';

  const checkButtonLabel = checking
    ? t('settings.permissions.action.checking')
    : checkedBefore
      ? t('settings.permissions.action.recheck')
      : t('settings.permissions.action.check');

  return (
    <div
      className="settings-page"
      data-settings-page="permissions"
      data-testid="settings-tab-permissions"
    >
      <h1 className="settings-page__title">{t('settings.permissions.title')}</h1>

      <div className="settings-page__scroll">
        <section
          className="settings-card settings-card--permission"
          aria-label={t('settings.permissions.cardAriaLabel')}
          data-testid="mic-status-card"
        >
          <div className="settings-permission-row">
            <div className="settings-permission-copy">
              <div className="settings-permission-copy__head">
                <strong>{t('settings.permissions.microphone.label')}</strong>
                {granted ? (
                  <span className="settings-permission-granted" data-testid="mic-granted">
                    <span className="settings-permission-granted__icon" aria-hidden="true">
                      <Check size={10} strokeWidth={3} />
                    </span>
                    {t('settings.permissions.granted')}
                  </span>
                ) : null}
              </div>
              <span
                className={resultClass}
                data-testid="mic-check-result"
                data-state={resultState}
              >
                {resultText}
              </span>
            </div>

            <div className="settings-permission-actions">
              {hasProblem ? (
                <button
                  type="button"
                  className="settings-permission-action"
                  data-testid="open-windows-mic-settings-btn"
                  onClick={() => void handleOpenSystemMicSettings()}
                >
                  {t('settings.permissions.action.openSettings')}
                </button>
              ) : null}
              <button
                type="button"
                className="settings-permission-action"
                data-testid="mic-recheck-btn"
                disabled={checking}
                aria-busy={checking || undefined}
                onClick={() => void runCheck()}
              >
                {checking ? (
                  <Loader2 size={15} className="settings-spin" aria-hidden="true" />
                ) : null}
                {checkButtonLabel}
              </button>
            </div>
          </div>
        </section>

        {inlineError ? (
          <p className="settings-permission-error" role="alert" data-testid="mic-check-error">
            <AlertCircle size={15} aria-hidden="true" />
            <span>{inlineError}</span>
          </p>
        ) : null}
      </div>
    </div>
  );
}
