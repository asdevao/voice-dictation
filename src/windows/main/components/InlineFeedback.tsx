import { AlertCircle, CheckCircle2, Info, X } from 'lucide-react';
import { useI18n } from '../../../i18n';
import type { FeedbackBannerMessage } from '../types';

export interface InlineFeedbackProps {
  message: FeedbackBannerMessage | null;
  onDismiss: () => void;
}

export function InlineFeedback({ message, onDismiss }: InlineFeedbackProps) {
  const { t } = useI18n();
  if (!message) {
    return null;
  }

  const Icon =
    message.tone === 'success'
      ? CheckCircle2
      : message.tone === 'error'
        ? AlertCircle
        : Info;

  return (
    <div
      className={`vd-main-toast vd-main-toast--${message.tone}`}
      role="status"
      aria-live="polite"
      data-testid="main-feedback-toast"
    >
      <Icon size={16} className="vd-main-toast__icon" aria-hidden="true" />
      <span className="vd-main-toast__text">{message.text}</span>
      <button
        type="button"
        className="vd-main-toast__close"
        aria-label={t('common.close')}
        onClick={onDismiss}
      >
        <X size={13} />
      </button>
    </div>
  );
}
