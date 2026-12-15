import { ChevronDown } from 'lucide-react';
import type { MouseEvent } from 'react';
import { openLanguagePicker } from '../../bridge';
import { useI18n } from '../../i18n';
import { getLanguageLabel } from './helpers';

export type TranslateTargetVariant = 'floating' | 'embedded';

export interface TranslateTargetBarProps {
  targetLanguage: string;
  /**
   * `floating`: standalone pill-like bar shown above the capsule.
   * `embedded`: bare label + button row placed at the top of the live preview.
   */
  variant?: TranslateTargetVariant;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
}

export function TranslateTargetBar({
  targetLanguage,
  variant = 'floating',
  onPointerEnter,
  onPointerLeave,
}: TranslateTargetBarProps) {
  const { lang, t } = useI18n();

  const handleOpenPicker = (event: MouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    const rect = event.currentTarget.getBoundingClientRect();
    void openLanguagePicker({
      anchor: {
        x: Math.round(rect.left + rect.width / 2),
        y: Math.round(rect.top),
      },
    });
  };

  return (
    <div
      className={['vd-target', `vd-target--${variant}`].join(' ')}
      data-testid="recorder-language-target"
      data-recorder-hit-region=""
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
    >
      <span className="vd-target__label">{t('recorder.translateLabel')}</span>
      <button
        type="button"
        className="vd-target__button"
        onClick={handleOpenPicker}
        aria-label={t('recorder.action.selectLanguage')}
        aria-haspopup="listbox"
        title={t('recorder.action.selectLanguage')}
        data-testid="recorder-language-trigger"
      >
        <span className="vd-target__value">{getLanguageLabel(targetLanguage, lang)}</span>
        <ChevronDown size={11} strokeWidth={2} aria-hidden="true" />
      </button>
    </div>
  );
}
