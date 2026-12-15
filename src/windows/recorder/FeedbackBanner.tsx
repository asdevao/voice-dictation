import { openSettings } from '../../bridge';
import { type I18nKey, useI18n } from '../../i18n';
import type { DictationFeedback, DictationHints, FeedbackLevel, HotkeyConfig, Mode } from '../../types/ipc';
import { feedbackHasAction, resolveFeedbackKey } from './helpers';
import { HotkeyKeys, type NoticeTone, Notice } from './Notice';

const TONE_BY_LEVEL: Record<FeedbackLevel, NoticeTone> = {
  info: 'info',
  warning: 'warning',
  error: 'error',
  actionRequired: 'error',
};

/** Hotkey reminder kinds that can be dismissed or time out per recording session. */
export type HintKind = 'network' | 'finish' | 'shortcut' | 'quiet';

export interface FeedbackBannerProps {
  feedback: DictationFeedback | null;
  hints: DictationHints;
  mode: Mode;
  hotkeys?: HotkeyConfig;
  /** Dismissed state per hint kind for the current session. */
  dismissedHints: Partial<Record<HintKind, boolean>>;
  onDismissFeedback: () => void;
  onDismissHint: (kind: HintKind) => void;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
}

export function FeedbackBanner({
  feedback,
  hints,
  mode,
  hotkeys,
  dismissedHints,
  onDismissFeedback,
  onDismissHint,
  onPointerEnter,
  onPointerLeave,
}: FeedbackBannerProps) {
  const { t, formatHotkey } = useI18n();

  const defaultBinding = mode === 'translate' ? ['RightAlt', 'RightShift'] : ['RightAlt'];
  const hotkeyLabel = formatHotkey(hotkeys?.[mode]?.[0] ?? defaultBinding);

  // 1. Service / microphone feedback: message, shortcut button, close button.
  if (feedback) {
    const message = t(resolveFeedbackKey(feedback));
    const action =
      feedback.code === 'notConfigured' || feedback.code === 'llmNotConfigured' ? (
        <button
          type="button"
          className="vd-notice__action"
          onClick={() => void openSettings({ tab: 'services' })}
          data-testid="recorder-open-services"
        >
          {t('recorder.action.openServices')}
        </button>
      ) : feedback.code === 'micUnavailable' ? (
        <button
          type="button"
          className="vd-notice__action"
          onClick={() => void openSettings({ tab: 'permissions' })}
          data-testid="recorder-open-permissions"
        >
          {t('recorder.action.openPermissions')}
        </button>
      ) : null;

    return (
      <Notice
        tone={TONE_BY_LEVEL[feedback.level] ?? 'info'}
        icon={!feedbackHasAction(feedback)}
        closeLabel={t('recorder.action.dismiss')}
        onClose={onDismissFeedback}
        action={action}
        testId="recorder-feedback-banner"
        dismissTestId="recorder-feedback-dismiss"
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
      >
        <p className="vd-notice__message">{message}</p>
      </Notice>
    );
  }

  // 2. Unstable network / slow upload (auto-hides after 5 s).
  const networkKey: I18nKey | null = hints.networkUnstable
    ? 'recorder.hint.networkUnstable'
    : hints.uploadSlow
      ? 'recorder.hint.uploadSlow'
      : null;
  if (networkKey && !dismissedHints.network) {
    return (
      <Notice
        tone="warning"
        network
        closeLabel={t('recorder.action.dismiss')}
        onClose={() => onDismissHint('network')}
        testId="recorder-hint-banner"
        dismissTestId="recorder-hint-dismiss"
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
      >
        <p className="vd-notice__message">{t(networkKey)}</p>
      </Notice>
    );
  }

  // 3. "Press <hotkey> again to finish" reminder.
  if (hints.finishTip && !dismissedHints.finish) {
    return (
      <Notice
        closeLabel={t('recorder.action.dismiss')}
        onClose={() => onDismissHint('finish')}
        testId="recorder-hint-banner"
        dismissTestId="recorder-hint-dismiss"
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
      >
        <p className="vd-notice__message vd-notice__message--keys">
          <span>{t('recorder.hint.finishPrefix')}</span>
          <HotkeyKeys label={hotkeyLabel} />
          <span>
            {mode === 'translate'
              ? t('recorder.hint.finishTranslateSuffix')
              : t('recorder.hint.finishDictateSuffix')}
          </span>
        </p>
      </Notice>
    );
  }

  // 4. "Try pressing <hotkey> to start speaking" (auto-hides after 3.2 s).
  if (hints.shortcutTip && !dismissedHints.shortcut) {
    // Placeholder that lets the translated sentence keep its word order around the key caps.
    const slot = '\uE000';
    const [before = '', after = ''] = t('recorder.hint.shortcutTip', { hotkey: slot }).split(slot);
    return (
      <Notice
        icon={false}
        testId="recorder-hint-banner"
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
      >
        <p className="vd-notice__message vd-notice__message--keys">
          {before.trim() ? <span>{before}</span> : null}
          <HotkeyKeys label={hotkeyLabel} />
          {after.trim() ? <span>{after}</span> : null}
        </p>
      </Notice>
    );
  }

  return null;
}
