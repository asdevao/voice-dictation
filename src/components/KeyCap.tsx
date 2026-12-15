import { Fragment } from 'react';
import { useI18n } from '../i18n';
import type { HotkeyKey } from '../types/ipc';
import './KeyCap.css';

export type KeyCapSize = 'xs' | 'sm' | 'md' | 'lg' | 'hero';
export type KeyCapVariant = 'default' | 'overlay' | 'physical';
export type KeyCapTone = 'blue' | 'green' | 'orange';

export interface KeyCapProps {
  keys: readonly HotkeyKey[];
  size?: KeyCapSize;
  variant?: KeyCapVariant;
  pressed?: boolean;
  tone?: KeyCapTone;
  showMouseGlyph?: boolean;
  className?: string;
  'data-testid'?: string;
}

type MouseButtonKind = 'middle' | 'side1' | 'side2';

function getMouseButtonKind(key: HotkeyKey): MouseButtonKind | null {
  if (key === 'MouseMiddle') {
    return 'middle';
  }
  if (key === 'MouseSide1') {
    return 'side1';
  }
  if (key === 'MouseSide2') {
    return 'side2';
  }
  return null;
}

function isWideKey(key: HotkeyKey): boolean {
  return (
    key === 'Space' ||
    key === 'Shift' ||
    key === 'LeftShift' ||
    key === 'RightShift' ||
    key === 'Enter' ||
    key === 'Backspace' ||
    key === 'CapsLock' ||
    key === 'Tab'
  );
}

function getShiftAlignment(key: HotkeyKey): 'left' | 'right' | null {
  if (key === 'RightShift') {
    return 'right';
  }
  if (key === 'Shift' || key === 'LeftShift') {
    return 'left';
  }
  return null;
}

function ShiftCornerIcon({ align }: { align: 'left' | 'right' }) {
  return (
    <svg
      className={`vd-keycap__corner-icon vd-keycap__corner-icon--${align}`}
      width="14"
      height="14"
      viewBox="0 0 16 16"
      fill="none"
      aria-hidden="true"
    >
      <path
        d="M8 2.75L13.25 8.25H10.25V13H5.75V8.25H2.75L8 2.75Z"
        stroke="currentColor"
        strokeWidth="1.35"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function InlineMouseGlyph({ button }: { button: MouseButtonKind }) {
  return (
    <svg
      className="vd-keycap__inline-mouse"
      width="13"
      height="16"
      viewBox="0 0 18 22"
      fill="none"
      aria-hidden="true"
    >
      {/* Mouse shell */}
      <rect
        x="4.5"
        y="1.75"
        width="10.5"
        height="18.5"
        rx="5.25"
        stroke="currentColor"
        strokeWidth="1.35"
      />
      {/* Top split */}
      <line x1="9.75" y1="2" x2="9.75" y2="9" stroke="currentColor" strokeWidth="1.1" />
      <line x1="4.75" y1="9" x2="14.75" y2="9" stroke="currentColor" strokeWidth="1.1" />
      {/* Middle scroll wheel */}
      <rect
        x="8.35"
        y="4.1"
        width="2.8"
        height="4.4"
        rx="1.4"
        className={button === 'middle' ? 'vd-keycap__mouse-part--active' : 'vd-keycap__mouse-part'}
      />
      {/* Left flank side buttons */}
      <rect
        x="1.6"
        y="7.6"
        width="2.1"
        height="3.5"
        rx="1"
        className={button === 'side1' ? 'vd-keycap__mouse-part--active' : 'vd-keycap__mouse-part'}
      />
      <rect
        x="1.6"
        y="12"
        width="2.1"
        height="3.5"
        rx="1"
        className={button === 'side2' ? 'vd-keycap__mouse-part--active' : 'vd-keycap__mouse-part'}
      />
    </svg>
  );
}

function PhysicalMouseGlyph({ button }: { button: MouseButtonKind }) {
  return (
    <svg
      className="vd-keycap__mouse-svg"
      viewBox="0 0 76 92"
      fill="none"
      aria-hidden="true"
    >
      {/* Outer body */}
      <rect
        x="17"
        y="6"
        width="48"
        height="80"
        rx="24"
        className="vd-keycap__mouse-body"
        strokeWidth="1.6"
      />
      {/* Left/right click divider */}
      <line x1="41" y1="6.8" x2="41" y2="36" className="vd-keycap__mouse-line" strokeWidth="1.4" />
      <line x1="17.8" y1="36" x2="64.2" y2="36" className="vd-keycap__mouse-line" strokeWidth="1.4" />

      {/* Middle scroll wheel */}
      <rect
        x="36"
        y="15"
        width="10"
        height="16"
        rx="5"
        strokeWidth="1.5"
        className={
          button === 'middle'
            ? 'vd-keycap__mouse-target vd-keycap__mouse-target--active'
            : 'vd-keycap__mouse-target'
        }
      />

      {/* Side button 1 (upper / forward) */}
      <rect
        x="10.5"
        y="31"
        width="6"
        height="14"
        rx="3"
        strokeWidth="1.5"
        className={
          button === 'side1'
            ? 'vd-keycap__mouse-target vd-keycap__mouse-target--active'
            : 'vd-keycap__mouse-target'
        }
      />

      {/* Side button 2 (lower / back) */}
      <rect
        x="10.5"
        y="49"
        width="6"
        height="14"
        rx="3"
        strokeWidth="1.5"
        className={
          button === 'side2'
            ? 'vd-keycap__mouse-target vd-keycap__mouse-target--active'
            : 'vd-keycap__mouse-target'
        }
      />
    </svg>
  );
}

export function KeyCap({
  keys,
  size = 'sm',
  variant = 'default',
  pressed = false,
  tone = 'blue',
  showMouseGlyph = true,
  className,
  'data-testid': dataTestId,
}: KeyCapProps) {
  const { formatHotkey } = useI18n();

  if (keys.length === 0) {
    return null;
  }

  const isPhysical = variant === 'physical' || size === 'lg' || size === 'hero';
  const fullLabel = formatHotkey(keys);
  const classes = [
    'vd-keycap-group',
    `vd-keycap-group--${size}`,
    `vd-keycap-group--${variant}`,
    isPhysical ? 'vd-keycap-group--physical-style' : '',
    `vd-keycap-group--tone-${tone}`,
    pressed ? 'vd-keycap-group--pressed' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <span
      className={classes}
      aria-label={fullLabel}
      data-size={size}
      data-variant={variant}
      data-tone={tone}
      data-pressed={pressed ? 'true' : 'false'}
      data-testid={dataTestId}
    >
      {keys.map((key, index) => {
        const keyLabel = formatHotkey([key]);
        const mouseKind = getMouseButtonKind(key);
        const shiftAlign = isPhysical ? getShiftAlignment(key) : null;
        const wide = isPhysical && isWideKey(key);

        return (
          <Fragment key={`${key}-${index}`}>
            {index > 0 ? (
              <span className="vd-keycap__plus" aria-hidden="true">
                +
              </span>
            ) : null}

            {mouseKind && showMouseGlyph && isPhysical ? (
              <kbd
                className="vd-keycap__mouse"
                data-key={key}
                data-mouse-button={mouseKind}
              >
                <PhysicalMouseGlyph button={mouseKind} />
                <span className="vd-sr-only">{keyLabel}</span>
              </kbd>
            ) : (
              <kbd
                className={[
                  'vd-keycap__pill',
                  wide ? 'vd-keycap__pill--wide' : '',
                  mouseKind && showMouseGlyph ? 'vd-keycap__pill--mouse' : '',
                ]
                  .filter(Boolean)
                  .join(' ')}
                data-key={key}
                data-mouse-button={mouseKind ?? undefined}
              >
                {mouseKind && showMouseGlyph ? <InlineMouseGlyph button={mouseKind} /> : null}
                {shiftAlign ? <ShiftCornerIcon align={shiftAlign} /> : null}
                <span className="vd-keycap__label">{keyLabel}</span>
              </kbd>
            )}
          </Fragment>
        );
      })}
    </span>
  );
}
