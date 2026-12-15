import { Badge, type BadgeProps, type BadgeVariant } from '../../../components';
import { useI18n } from '../../../i18n';
import type { Mode } from '../../../types/ipc';

/**
 * Colour of a badge. `neutral` is the base category of a group (dictate mode, a manually added
 * dictionary entry, the idle status); every other tone maps to the tinted variant of the shared
 * Badge that has the same name.
 */
export type ToneBadgeTone = 'neutral' | 'info' | 'success' | 'warning' | 'danger';

const TONE_VARIANT: Record<ToneBadgeTone, BadgeVariant> = {
  neutral: 'default',
  info: 'info',
  success: 'success',
  warning: 'warning',
  danger: 'danger',
};

export interface ToneBadgeProps extends Omit<BadgeProps, 'variant'> {
  /** Colour of the badge. Shape, size and typography never depend on it. */
  tone?: ToneBadgeTone;
}

/**
 * The badge used for every label in the main window: dictation mode, dictionary source, live
 * status, weekly counts. All labels of a group share this one component, and only the
 * `vd-tone-badge--{tone}` class carries the colour.
 *
 * The shared Badge has no neutral tint: its `default` variant is an outline whose fill matches the
 * card surface, so the base category read as plain gray text next to its tinted siblings. The
 * neutral tone is therefore styled in `main.css` with the same 12% fill / 28% border recipe as the
 * tinted variants.
 */
export function ToneBadge({ tone = 'neutral', size = 'sm', className, ...rest }: ToneBadgeProps) {
  const classes = ['vd-tone-badge', `vd-tone-badge--${tone}`, className].filter(Boolean).join(' ');

  return <Badge size={size} variant={TONE_VARIANT[tone]} className={classes} {...rest} />;
}

export interface ModeBadgeProps extends Omit<ToneBadgeProps, 'tone' | 'icon' | 'children'> {
  mode: Mode;
}

/** Dictation-mode label: dictate is neutral, translate is blue. */
export function ModeBadge({ mode, ...rest }: ModeBadgeProps) {
  const { t } = useI18n();
  const isTranslate = mode === 'translate';

  return (
    <ToneBadge tone={isTranslate ? 'info' : 'neutral'} {...rest}>
      {t(isTranslate ? 'main.badge.translate' : 'main.badge.dictate')}
    </ToneBadge>
  );
}
