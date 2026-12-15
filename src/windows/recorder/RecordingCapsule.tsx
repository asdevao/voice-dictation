import { AlertCircle, AlertTriangle, Check, Copy, Info, type LucideIcon } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useI18n } from '../../i18n';
import type { DictationState, FeedbackLevel } from '../../types/ipc';
import { getRemainingSeconds, resolveFeedbackKey, WARNING_START_SECONDS } from './helpers';
import { Waveform } from './Waveform';

const WARNING_CAPTION_FLIP_MS = 3000;
const URGENT_SECONDS = 10;
const COPY_FEEDBACK_RESET_MS = 1500;
const COPY_FAILURE_RESET_MS = 1400;

/** `actionrequired` covers both `error` and `actionRequired` feedback levels. */
export type CapsuleSeverity = 'info' | 'warning' | 'actionrequired';

const SEVERITY_BY_LEVEL: Record<FeedbackLevel, CapsuleSeverity> = {
  info: 'info',
  warning: 'warning',
  error: 'actionrequired',
  actionRequired: 'actionrequired',
};

const FAILURE_ICON: Record<CapsuleSeverity, LucideIcon> = {
  info: Info,
  warning: AlertTriangle,
  actionrequired: AlertCircle,
};

type CopyState = 'idle' | 'copying' | 'copied' | 'failed';

function CopyCapsuleButton({ text }: { text: string }) {
  const { t } = useI18n();
  const [copyState, setCopyState] = useState<CopyState>('idle');
  const copyRequestRef = useRef(0);
  const copyResetTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(
    () => () => {
      if (copyResetTimerRef.current !== null) {
        clearTimeout(copyResetTimerRef.current);
      }
    },
    [],
  );

  const handleCopy = async () => {
    if (!text || copyState === 'copying') {
      return;
    }
    const requestId = copyRequestRef.current + 1;
    copyRequestRef.current = requestId;
    setCopyState('copying');
    if (copyResetTimerRef.current !== null) {
      clearTimeout(copyResetTimerRef.current);
      copyResetTimerRef.current = null;
    }

    let nextState: CopyState;
    try {
      if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
        throw new Error('Clipboard API unavailable');
      }
      await navigator.clipboard.writeText(text);
      nextState = 'copied';
    } catch {
      nextState = 'failed';
    }

    if (requestId !== copyRequestRef.current) {
      return;
    }
    setCopyState(nextState);
    copyResetTimerRef.current = setTimeout(
      () => {
        if (requestId === copyRequestRef.current) {
          setCopyState('idle');
        }
      },
      nextState === 'copied' ? COPY_FEEDBACK_RESET_MS : COPY_FAILURE_RESET_MS,
    );
  };

  const copyLabel =
    copyState === 'copying'
      ? t('recorder.action.copying')
      : copyState === 'copied'
        ? t('common.copied')
        : copyState === 'failed'
          ? t('recorder.action.retryCopy')
          : t('recorder.action.copy');

  return (
    <button
      type="button"
      className={[
        'vd-capsule__copy',
        copyState === 'failed' ? 'vd-capsule__copy--failed' : '',
        copyState === 'copied' ? 'vd-capsule__copy--copied' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      onClick={() => void handleCopy()}
      disabled={copyState === 'copying'}
      data-copy-state={copyState}
      data-testid="recorder-result-copy"
    >
      <Copy size={18} strokeWidth={2} className="vd-capsule__copy-icon" aria-hidden="true" />
      <span>{copyLabel}</span>
    </button>
  );
}

export interface RecordingCapsuleProps {
  state: DictationState;
  /**
   * `status`: waveform, thinking, done, cancelled and failure states.
   * `copy`: the whole pill is the "click to copy" button of the result card.
   */
  variant?: 'status' | 'copy';
  onPointerEnter: () => void;
  onPointerLeave: () => void;
}

export function RecordingCapsule({
  state,
  variant = 'status',
  onPointerEnter,
  onPointerLeave,
}: RecordingCapsuleProps) {
  const { t } = useI18n();
  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  const [warningAlt, setWarningAlt] = useState(false);

  const { phase } = state;
  const isActiveRecording = phase === 'connecting' || phase === 'recording' || phase === 'reconnecting';

  useEffect(() => {
    if (!isActiveRecording || state.startedAt === null) {
      return;
    }
    const timer = setInterval(() => {
      setNowMs(Date.now());
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  }, [isActiveRecording, state.startedAt]);

  const elapsedSec =
    isActiveRecording && state.startedAt !== null
      ? Math.max(0, Math.floor((nowMs - state.startedAt) / 1000))
      : 0;

  const showDurationWarning =
    phase === 'recording' &&
    (elapsedSec >= WARNING_START_SECONDS || Boolean(state.hints.durationWarning));

  const remainingSec = getRemainingSeconds(elapsedSec);
  const isUrgentCountdown = showDurationWarning && remainingSec <= URGENT_SECONDS;

  // The countdown caption alternates every 3 s; hovering or focusing flips it once more.
  useEffect(() => {
    if (!showDurationWarning) {
      return;
    }
    const timer = setInterval(() => {
      setWarningAlt((prev) => !prev);
    }, WARNING_CAPTION_FLIP_MS);
    return () => {
      clearInterval(timer);
    };
  }, [showDurationWarning]);

  const toggleWarningCaption = () => {
    if (showDurationWarning) {
      setWarningAlt((prev) => !prev);
    }
  };

  const isRecovering = phase === 'recording' && Boolean(state.hints.reconnecting);
  const isThinking = phase === 'processing';
  // A finished session without any text is shown like a failure, with its reason.
  const failureFeedback =
    phase === 'failed' || (phase === 'done' && state.result === null) ? state.feedback : null;
  const isFailed = phase === 'failed' || (phase === 'done' && state.result === null && Boolean(state.feedback));
  const severity: CapsuleSeverity = SEVERITY_BY_LEVEL[failureFeedback?.level ?? 'info'] ?? 'info';
  const FailureIcon = FAILURE_ICON[severity];

  const voiceActive =
    state.voiceActive &&
    (phase === 'connecting' || phase === 'recording') &&
    !showDurationWarning &&
    !isRecovering;

  const capsuleClasses = [
    'vd-capsule',
    `vd-capsule--${state.mode}`,
    `vd-capsule--${phase}`,
    voiceActive ? 'vd-capsule--voice-active' : '',
    isThinking ? 'vd-capsule--thinking' : '',
    showDurationWarning ? 'vd-capsule--duration-warning' : '',
    isUrgentCountdown ? 'vd-capsule--urgent' : '',
    isFailed ? 'vd-capsule--failed' : '',
    isFailed ? `vd-capsule--severity-${severity}` : '',
    variant === 'copy' ? 'vd-capsule--copy' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const hitRegion = phase !== 'cancelled';

  let statusContent: ReactNode;
  if (showDurationWarning) {
    const digits = String(remainingSec).padStart(2, '0').split('');
    statusContent = (
      <div
        className="vd-capsule__duration"
        data-testid="recorder-countdown"
        role="status"
        aria-label={t('recorder.duration.remaining', { seconds: remainingSec })}
      >
        <span className="vd-capsule__digits" aria-hidden="true">
          {digits.map((digit, index) => (
            <span key={index} className="vd-capsule__digit">
              <span>{digit}</span>
            </span>
          ))}
        </span>
        <span className="vd-capsule__duration-message" aria-hidden="true">
          {warningAlt ? t('recorder.duration.maxLimit') : t('recorder.duration.endingSoon')}
        </span>
      </div>
    );
  } else if (isRecovering || phase === 'reconnecting') {
    statusContent = (
      <>
        <span className="vd-capsule__spinner" aria-hidden="true" />
        <span className="vd-capsule__prompt">
          {isRecovering ? t('recorder.phase.recovering') : t('recorder.phase.reconnecting')}
        </span>
      </>
    );
  } else if (phase === 'connecting' || phase === 'recording') {
    statusContent = (
      <>
        <Waveform level={state.level} voiceActive={voiceActive} mode={state.mode} />
        <span className="vd-capsule__prompt">{t('recorder.phase.recording')}</span>
      </>
    );
  } else if (phase === 'processing') {
    statusContent = <span className="vd-capsule__thinking-text">{t('recorder.phase.processing')}</span>;
  } else if (isFailed) {
    statusContent = (
      <>
        <FailureIcon size={15} strokeWidth={2.1} className="vd-capsule__failure-icon" aria-hidden="true" />
        <span className="vd-capsule__failure-text" title={t(resolveFeedbackKey(failureFeedback))}>
          {t(resolveFeedbackKey(failureFeedback))}
        </span>
      </>
    );
  } else if (phase === 'done') {
    statusContent = (
      <>
        <Check size={16} strokeWidth={2.2} className="vd-capsule__done-icon" aria-hidden="true" />
        <span className="vd-capsule__prompt">{t('recorder.phase.done')}</span>
      </>
    );
  } else {
    statusContent = <span className="vd-capsule__prompt">{t('recorder.phase.cancelled')}</span>;
  }

  const statusModifier = showDurationWarning
    ? 'duration'
    : isRecovering || phase === 'reconnecting'
      ? 'reconnecting'
      : isFailed
        ? 'failed'
        : isThinking
          ? 'thinking'
          : phase === 'done'
            ? 'done'
            : phase === 'cancelled'
              ? 'cancelled'
              : 'recording';

  return (
    <div
      className={capsuleClasses}
      role="status"
      aria-live="polite"
      data-testid="recorder-capsule"
      data-mode={state.mode}
      data-phase={phase}
      data-recorder-hit-region={hitRegion ? '' : undefined}
      onMouseEnter={() => {
        onPointerEnter();
        toggleWarningCaption();
      }}
      onMouseLeave={onPointerLeave}
      onFocus={toggleWarningCaption}
    >
      {variant === 'copy' ? (
        <CopyCapsuleButton key={state.sessionId ?? state.result?.text ?? 'copy'} text={state.result?.text ?? ''} />
      ) : (
        <div className={`vd-capsule__status vd-capsule__status--${statusModifier}`}>
          {statusContent}
        </div>
      )}
    </div>
  );
}
