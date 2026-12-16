import { Languages, RefreshCw } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  cancelDictation,
  listInputDevices,
  openLanguagePicker,
  openSettings,
  setOnboardingActive,
  startDictation,
  stopDictation,
} from '../../../bridge';
import { KeyCap, MicTestPanel, Select } from '../../../components';
import { useI18n } from '../../../i18n';
import type { DictationState, InputDevice, Settings } from '../../../types/ipc';
import { getFailureLabel, getLanguageDisplayName } from '../types';

export interface OnboardingOverlayProps {
  open: boolean;
  settings: Settings;
  dictationState: DictationState;
  onUpdateSettings: (patch: Partial<Settings>) => Promise<Settings>;
  onComplete: () => void;
}

type Step = 1 | 2 | 3;
type PracticeMode = 'dictate' | 'translate';
type DeviceError = 'none' | 'noMic' | 'listFailed' | 'switchFailed';

const STEP_COUNT = 3;

export function OnboardingOverlay({
  open,
  settings,
  dictationState,
  onUpdateSettings,
  onComplete,
}: OnboardingOverlayProps) {
  const { lang, t, formatHotkey } = useI18n();
  const [step, setStep] = useState<Step>(1);
  const [devices, setDevices] = useState<InputDevice[]>([]);
  const [deviceError, setDeviceError] = useState<DeviceError>('none');
  const [refreshing, setRefreshing] = useState(true);
  const [selectedDeviceId, setSelectedDeviceId] = useState<string>(settings.inputDeviceId ?? '');
  const [micPassed, setMicPassed] = useState(false);
  const [micTestFailed, setMicTestFailed] = useState(false);
  const [dictateText, setDictateText] = useState<string | null>(null);
  const [translateSource, setTranslateSource] = useState<string | null>(null);
  const [translateText, setTranslateText] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [startFailed, setStartFailed] = useState(false);

  const langBtnRef = useRef<HTMLButtonElement | null>(null);
  const micCardRef = useRef<HTMLElement | null>(null);

  // The microphone card is at most 284 px high and scrolls, as in the original
  // guide. When the playback controls appear after a test, the card is scrolled
  // to its end so that the play button is not cut off by the card border.
  useEffect(() => {
    if (!open || step !== 1) {
      return;
    }
    const card = micCardRef.current;
    const scroller = card?.querySelector<HTMLElement>('.vd-onboarding__mic-scroll');
    if (!card || !scroller) {
      return;
    }
    let hadPlayer = card.querySelector('.vd-mic-test__player') !== null;
    const observer = new MutationObserver(() => {
      const hasPlayer = card.querySelector('.vd-mic-test__player') !== null;
      if (hasPlayer && !hadPlayer && typeof scroller.scrollTo === 'function') {
        scroller.scrollTo({ top: scroller.scrollHeight, behavior: 'smooth' });
      }
      hadPlayer = hasPlayer;
    });
    observer.observe(card, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [open, step]);

  // The shell remounts this component (React `key`) for every opening, so a
  // first run and each replay from "Watch demo" always start a clean session.
  // The device saved before this opening is read once: the list below is loaded
  // once per opening, and a later device choice must not load it again.
  const [savedDeviceId] = useState(settings.inputDeviceId);

  // A dictation that was already running when this guide opened does not count
  // as a practice result; only a session started from here is shown.
  const [preexistingSessionId] = useState<string | null>(() => dictationState.sessionId);

  // While the guide is on screen, a start from the hotkey is a practice like
  // the button below: the recorder bar stays hidden and nothing is pasted
  // into another program. The backend reads this flag on every hotkey start.
  useEffect(() => {
    if (!open) {
      return;
    }
    void setOnboardingActive({ active: true }).catch(() => {});
    return () => {
      void setOnboardingActive({ active: false }).catch(() => {});
    };
  }, [open]);

  useEffect(() => {
    if (!open) {
      return;
    }
    let active = true;
    listInputDevices()
      .then((list) => {
        if (!active) {
          return;
        }
        setDevices(list);
        setDeviceError(list.length === 0 ? 'noMic' : 'none');
        if (!savedDeviceId) {
          const fallback = list.find((device) => device.isDefault) ?? list[0];
          if (fallback) {
            setSelectedDeviceId(fallback.id);
          }
        }
      })
      .catch(() => {
        if (!active) {
          return;
        }
        setDevices([]);
        setDeviceError('listFailed');
      })
      .finally(() => {
        if (active) {
          setRefreshing(false);
        }
      });
    return () => {
      active = false;
    };
  }, [open, savedDeviceId]);

  if (!open) {
    return null;
  }

  const isBusyPhase =
    dictationState.phase === 'connecting' ||
    dictationState.phase === 'recording' ||
    dictationState.phase === 'reconnecting' ||
    dictationState.phase === 'processing';

  // Only a session started from this guide is a practice attempt.
  const practicedHere =
    dictationState.sessionId !== null && dictationState.sessionId !== preexistingSessionId;

  const currentResultText =
    practicedHere && dictationState.phase === 'done' && dictationState.result?.text
      ? dictationState.result.text
      : null;

  const dictateResult = dictationState.mode === 'dictate' ? currentResultText : null;
  const translateResult = dictationState.mode === 'translate' ? currentResultText : null;
  const practiceFailed =
    practicedHere &&
    dictationState.phase === 'failed' &&
    dictationState.mode === (step === 2 ? 'dictate' : 'translate');

  const practiceMode: PracticeMode = step === 2 ? 'dictate' : 'translate';
  const practiceKeys =
    step === 2
      ? (settings.hotkeys.dictate[0] ?? ['RightAlt'])
      : (settings.hotkeys.translate[0] ?? ['RightAlt', 'RightShift']);
  const practiceActive = isBusyPhase && dictationState.mode === practiceMode;
  const keyLabel = formatHotkey(practiceKeys);

  const stepTitleKey =
    step === 1
      ? 'main.onboarding.step1Title'
      : step === 2
        ? 'main.onboarding.step2Title'
        : 'main.onboarding.step3Title';

  // While a practice started here is running, the card shows the live text; it shows
  // the sample sentence until a first text exists.
  const livePracticeText =
    practicedHere && isBusyPhase && dictationState.mode === practiceMode && dictationState.transcript
      ? dictationState.transcript
      : null;
  const shownDictateText =
    dictateResult ??
    (practiceMode === 'dictate' ? livePracticeText : null) ??
    dictateText ??
    t('main.onboarding.sampleText');

  // Step 3 shows the result card once a translation exists; while a practice started
  // here is running, the card shows the live source text and the live translation.
  const liveTranslate = practiceMode === 'translate' && livePracticeText ? livePracticeText : null;
  const shownTranslateSource =
    liveTranslate || translateResult ? dictationState.transcript : translateSource;
  const shownTranslateText =
    translateResult ?? translateText ?? (liveTranslate ? dictationState.translatePreview : null);
  const hasTranslation = Boolean(shownTranslateText) || Boolean(liveTranslate);

  let hintText = t('main.onboarding.hintIdle', { keys: keyLabel });
  if (practiceActive) {
    if (dictationState.phase === 'connecting' || dictationState.phase === 'reconnecting') {
      hintText = t('main.onboarding.hintConnecting');
    } else if (dictationState.phase === 'processing') {
      hintText = t('main.onboarding.hintProcessing');
    } else {
      hintText = t('main.onboarding.hintRecording', { keys: keyLabel });
    }
  }

  // A rejected start has no feedback code; the general failure text covers it.
  const shownAlert = startFailed
    ? t('main.feedback.actionFailed')
    : practiceFailed
      ? getFailureLabel(dictationState.feedback?.code ?? null, t)
      : null;

  const deviceErrorText = {
    none: '',
    noMic: t('main.onboarding.noMic'),
    listFailed: t('main.onboarding.listFailed'),
    switchFailed: t('main.onboarding.switchFailed'),
  }[deviceError];

  // The system default microphone is the first choice, named as in the original guide.
  const deviceOptions = [...devices]
    .sort((a, b) => Number(b.isDefault) - Number(a.isDefault))
    .map((device) => ({
      value: device.id,
      label: device.isDefault
        ? t('main.onboarding.systemDefault', { name: device.name })
        : device.name,
    }));

  const targetLangName = getLanguageDisplayName(settings.targetLanguage, lang);
  // Without a microphone the test can never pass, and a test that heard no
  // voice ends the same way: the guide must stay escapable in both cases.
  const showSkip =
    step === 2 || (step === 1 && !micPassed && (deviceError !== 'none' || micTestFailed));

  const handleMicTestResult = (passed: boolean) => {
    setMicPassed(passed);
    setMicTestFailed(!passed);
  };

  const stopPractice = async () => {
    if (isBusyPhase) {
      await cancelDictation().catch(() => {});
    }
  };

  // Keep a finished practice result on screen when the live session is replaced.
  const rememberResults = () => {
    if (dictateResult) {
      setDictateText(dictateResult);
    }
    if (translateResult) {
      setTranslateSource(dictationState.transcript);
      setTranslateText(translateResult);
    }
  };

  const handleFinish = async () => {
    setSubmitting(true);
    await stopPractice();
    if (!settings.onboardingCompleted) {
      // A failed write must not trap the user in the guide. It only means the
      // guide is offered again on the next launch.
      await onUpdateSettings({ onboardingCompleted: true }).catch(() => {});
    }
    onComplete();
  };

  const handleContinue = async () => {
    if (step === 3) {
      await handleFinish();
      return;
    }
    rememberResults();
    await stopPractice();
    setStartFailed(false);
    setStep((step + 1) as Step);
  };

  const handleTogglePractice = async () => {
    if (isBusyPhase) {
      await stopDictation().catch(() => {});
      return;
    }
    rememberResults();
    setStartFailed(false);
    try {
      await startDictation({ mode: practiceMode, source: 'onboarding' });
    } catch {
      // Show the failure inline; without it a rejected start would do nothing visible.
      setStartFailed(true);
    }
  };

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      const list = await listInputDevices();
      setDevices(list);
      setDeviceError(list.length === 0 ? 'noMic' : 'none');
    } catch {
      setDevices([]);
      setDeviceError('listFailed');
    } finally {
      setRefreshing(false);
    }
  };

  const handleDeviceChange = async (deviceId: string) => {
    const previous = selectedDeviceId;
    setSelectedDeviceId(deviceId);
    // The test result belongs to the microphone it was made with.
    setMicPassed(false);
    setDeviceError('none');
    try {
      await onUpdateSettings({ inputDeviceId: deviceId || null });
    } catch {
      setSelectedDeviceId(previous);
      setDeviceError('switchFailed');
    }
  };

  const handleOpenLanguagePicker = () => {
    const rect = langBtnRef.current?.getBoundingClientRect();
    const anchor = rect ? { x: Math.round(rect.left), y: Math.round(rect.bottom + 6) } : null;
    void openLanguagePicker({ anchor }).catch(() => {});
  };

  const handleChangeShortcut = () => {
    void openSettings({ tab: 'shortcuts' }).catch(() => {});
  };

  const mainLabel =
    step === 1 && !micPassed
      ? t('main.onboarding.continueLocked')
      : step === 3
        ? t('main.onboarding.finish')
        : t('main.onboarding.continue');

  return (
    <div
      className="vd-onboarding-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={t(stepTitleKey)}
      data-testid="onboarding-overlay"
      data-step={step}
    >
      <div className="vd-onboarding__stage">
        <div className="vd-onboarding__body">
          <div
            className={`vd-onboarding__title-row${step === 1 ? ' vd-onboarding__title-row--mic' : ''}`}
          >
            <h1 className="vd-onboarding__title">{t(stepTitleKey)}</h1>

            {step === 3 ? (
              <button
                ref={langBtnRef}
                type="button"
                className="vd-onboarding__lang"
                onClick={handleOpenLanguagePicker}
                aria-label={t('main.home.changeLanguage')}
                data-testid="onboarding-lang-btn"
              >
                <Languages aria-hidden="true" />
                <span className="vd-onboarding__lang-label">{targetLangName}</span>
              </button>
            ) : null}

            {showSkip ? (
              <button
                type="button"
                className="vd-onboarding__skip"
                onClick={() => void handleFinish()}
                data-testid="onboarding-skip-btn"
              >
                {t('main.onboarding.skip')}
              </button>
            ) : null}
          </div>

          {step === 1 ? (
            <section
              ref={micCardRef}
              className="vd-onboarding__mic-card"
              aria-label={t('main.onboarding.step1Title')}
              data-testid="onboarding-step-1"
            >
              <div className="vd-onboarding__mic-scroll">
                <div className="vd-onboarding__device">
                  <label htmlFor="onboarding-mic-select">{t('main.onboarding.micLabel')}</label>
                  {/*
                    The list arrives after the first render. The whole select is mounted
                    again with its list, because a select that was mounted without any
                    option keeps showing an empty value afterwards (Chromium only
                    rebuilds the selected value for a newly inserted select).
                  */}
                  <Select
                    key={deviceOptions.map((option) => option.value).join('|')}
                    id="onboarding-mic-select"
                    size="sm"
                    options={deviceOptions}
                    value={selectedDeviceId}
                    onChange={(value) => {
                      void handleDeviceChange(value);
                    }}
                    disabled={devices.length === 0}
                  />
                  <button
                    type="button"
                    className="vd-onboarding__refresh"
                    onClick={() => void handleRefresh()}
                    aria-label={t('main.onboarding.refreshDevices')}
                    title={t('main.onboarding.refreshDevices')}
                    aria-busy={refreshing}
                    data-testid="onboarding-mic-refresh-btn"
                  >
                    <RefreshCw aria-hidden="true" />
                  </button>
                </div>

                {deviceError !== 'none' ? (
                  <p className="vd-onboarding__error" role="alert" data-testid="onboarding-device-error">
                    {deviceErrorText}
                  </p>
                ) : null}

                {devices.length > 0 ? (
                  <MicTestPanel
                    key={selectedDeviceId}
                    variant="onboarding"
                    deviceId={selectedDeviceId || null}
                    onResult={handleMicTestResult}
                  />
                ) : null}
              </div>
            </section>
          ) : null}

          {step === 2 ? (
            <section aria-label={t('main.onboarding.step2Title')} data-testid="onboarding-step-2">
              <div className="vd-onboarding__card">
                <p data-testid="onboarding-dictate-output">{shownDictateText}</p>
              </div>
            </section>
          ) : null}

          {step === 3 ? (
            <section aria-label={t('main.onboarding.step3Title')} data-testid="onboarding-step-3">
              {hasTranslation ? (
                <div className="vd-onboarding__result">
                  <div
                    className="vd-onboarding__result-source"
                    title={shownTranslateSource ?? ''}
                    aria-label={t('main.onboarding.translationSource')}
                  >
                    {shownTranslateSource}
                  </div>
                  <div
                    className="vd-onboarding__result-output"
                    aria-label={t('main.onboarding.translationOutput')}
                    data-testid="onboarding-translate-output"
                  >
                    {shownTranslateText || '…'}
                  </div>
                </div>
              ) : (
                <div className="vd-onboarding__card">
                  <p>{t('main.onboarding.translatePrompt')}</p>
                </div>
              )}
            </section>
          ) : null}

          {step !== 1 ? (
            <div
              className={`vd-onboarding__hint${step === 3 && hasTranslation ? ' vd-onboarding__hint--low' : ''}`}
            >
              <button
                type="button"
                className="vd-onboarding__keybtn"
                onClick={() => void handleTogglePractice()}
                aria-label={hintText}
                data-testid={step === 2 ? 'onboarding-dictate-btn' : 'onboarding-translate-btn'}
              >
                <KeyCap
                  keys={practiceKeys}
                  size="hero"
                  pressed={practiceActive}
                  tone={step === 2 ? 'blue' : 'green'}
                />
              </button>
              <p className="vd-onboarding__hint-text" data-testid="onboarding-hint">
                {hintText}
              </p>
              {shownAlert ? (
                <p className="vd-onboarding__alert" role="alert" data-testid="onboarding-practice-error">
                  {shownAlert}
                </p>
              ) : null}
            </div>
          ) : null}
        </div>

        <div
          className="vd-onboarding__dots"
          role="img"
          aria-label={t('main.onboarding.stepIndicator', { current: step, total: STEP_COUNT })}
          data-testid="onboarding-dots"
        >
          {([1, 2, 3] as const).map((item) => (
            <span
              key={item}
              className={`vd-onboarding__dot${step === item ? ' is-current' : ''}`}
            />
          ))}
        </div>

        <div className="vd-onboarding__actions">
          {step !== 1 ? (
            <button
              type="button"
              className="vd-onboarding__btn vd-onboarding__btn--secondary"
              onClick={handleChangeShortcut}
              data-testid="onboarding-shortcut-btn"
            >
              {t('main.onboarding.changeShortcut')}
            </button>
          ) : null}

          <button
            type="button"
            className="vd-onboarding__btn vd-onboarding__btn--primary"
            disabled={(step === 1 && !micPassed) || submitting}
            onClick={() => void handleContinue()}
            data-testid={step === 3 ? 'onboarding-finish-btn' : 'onboarding-next-btn'}
          >
            {mainLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
