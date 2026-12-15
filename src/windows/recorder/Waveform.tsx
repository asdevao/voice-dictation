import type { CSSProperties } from 'react';
import { useI18n } from '../../i18n';
import type { Mode } from '../../types/ipc';

/** Relative height weight of each of the five bars. */
const BAR_WEIGHTS = [0.62, 0.9, 1, 0.82, 0.58] as const;
/** Each bar runs on its own period so the five bars never move in sync. */
const BAR_DURATIONS = ['840ms', '720ms', '640ms', '760ms', '880ms'] as const;
const BAR_DELAYS = ['-172ms', '-86ms', '0ms', '86ms', '172ms'] as const;

export interface WaveformProps {
  level: number;
  voiceActive: boolean;
  mode: Mode;
}

export function Waveform({ level, voiceActive, mode }: WaveformProps) {
  const { t } = useI18n();
  const safeLevel = Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : 0;

  return (
    <div
      className={[
        'vd-waveform',
        `vd-waveform--${mode}`,
        voiceActive ? 'vd-waveform--active' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      role="img"
      aria-label={voiceActive ? t('recorder.waveform.speaking') : t('recorder.waveform.waiting')}
      data-voice-active={voiceActive ? 'true' : 'false'}
    >
      {BAR_WEIGHTS.map((weight, index) => (
        <span
          key={index}
          className="vd-waveform__bar"
          style={
            {
              '--bar-level': (Math.max(0.08, safeLevel) * weight).toFixed(4),
              '--wave-duration': BAR_DURATIONS[index],
              '--wave-delay': BAR_DELAYS[index],
            } as CSSProperties
          }
        />
      ))}
    </div>
  );
}
