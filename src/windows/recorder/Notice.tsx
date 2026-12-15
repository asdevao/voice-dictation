import { AlertCircle, AlertTriangle, Info, X } from 'lucide-react';
import type { ReactNode } from 'react';
import { splitHotkeyLabel } from './helpers';

export type NoticeTone = 'info' | 'warning' | 'error';

const TONE_ICON = {
  info: Info,
  warning: AlertTriangle,
  error: AlertCircle,
} as const;

/** Renders a formatted hotkey label as one key cap per key. */
export function HotkeyKeys({ label }: { label: string }) {
  const parts = splitHotkeyLabel(label);
  return (
    <>
      {parts.map((part, index) => (
        <kbd key={`${part}-${index}`} className="vd-notice__key">
          {part}
        </kbd>
      ))}
    </>
  );
}

export interface NoticeProps {
  tone?: NoticeTone;
  /** Show the tone icon on the left (default true). */
  icon?: boolean;
  /** Network notices are narrower than other notices. */
  network?: boolean;
  /** Accessible name of the close button; omit to render no close button. */
  closeLabel?: string | null;
  onClose?: () => void;
  /** Extra control placed after the message (for example "configure services"). */
  action?: ReactNode;
  testId?: string;
  dismissTestId?: string;
  onPointerEnter?: () => void;
  onPointerLeave?: () => void;
  children: ReactNode;
}

/**
 * Notice strip shown above everything else in the recorder window
 * (hotkey reminder, network warning, service configuration reminder).
 */
export function Notice({
  tone = 'info',
  icon = true,
  network = false,
  closeLabel = null,
  onClose,
  action = null,
  testId,
  dismissTestId,
  onPointerEnter,
  onPointerLeave,
  children,
}: NoticeProps) {
  const Icon = TONE_ICON[tone];

  return (
    <div
      className={['vd-notice', `vd-notice--${tone}`, network ? 'vd-notice--network' : '']
        .filter(Boolean)
        .join(' ')}
      role="status"
      data-testid={testId}
      data-recorder-hit-region=""
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
    >
      {icon ? (
        <span className="vd-notice__icon" aria-hidden="true">
          <Icon size={16} strokeWidth={2} />
        </span>
      ) : null}

      <div className="vd-notice__copy">
        {children}
        {action}
      </div>

      {closeLabel ? (
        <button
          type="button"
          className="vd-notice__close"
          onClick={onClose}
          aria-label={closeLabel}
          data-testid={dismissTestId}
        >
          <X size={14} strokeWidth={2} aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}
