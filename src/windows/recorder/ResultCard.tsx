import { X } from 'lucide-react';
import type { ReactNode } from 'react';

export type ResultCardTone = 'dictate' | 'translate' | 'neutral';

export interface ResultCardProps {
  /** Short line at the top of the card. */
  hint: string;
  hintTone?: 'normal' | 'warning';
  /** Accessible name of the card. */
  label: string;
  /** Accessible name of the close button. */
  closeLabel: string;
  tone?: ResultCardTone;
  /** Written to `data-kind` (for example `dictation` / `translation`). */
  kind?: string;
  onDismiss: () => void;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
  testId: string;
  dismissTestId: string;
  /** Body: up to two lines. */
  children?: ReactNode;
}

/**
 * Compact 265x82 card: one hint line, a close button and a two-line body.
 * Used for the dictation / translation result and for the "sound is very quiet" tip.
 */
export function ResultCard({
  hint,
  hintTone = 'normal',
  label,
  closeLabel,
  tone = 'neutral',
  kind,
  onDismiss,
  onPointerEnter,
  onPointerLeave,
  testId,
  dismissTestId,
  children = null,
}: ResultCardProps) {
  return (
    <section
      className={['vd-result-card', tone !== 'neutral' ? `vd-result-card--${tone}` : ''].join(
        ' ',
      )}
      aria-label={label}
      data-testid={testId}
      data-kind={kind}
      data-recorder-hit-region=""
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
    >
      <div className="vd-result-card__header">
        <span
          className={[
            'vd-result-card__hint',
            hintTone === 'warning' ? 'vd-result-card__hint--warning' : '',
          ]
            .filter(Boolean)
            .join(' ')}
          title={hint}
        >
          {hint}
        </span>
        <button
          type="button"
          className="vd-result-card__close"
          onClick={onDismiss}
          aria-label={closeLabel}
          data-testid={dismissTestId}
        >
          <X size={14} strokeWidth={2.2} aria-hidden="true" />
        </button>
      </div>
      {children}
    </section>
  );
}
