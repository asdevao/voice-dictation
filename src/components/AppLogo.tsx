import type { SVGProps } from 'react';
import './AppLogo.css';

export interface AppLogoProps extends Omit<SVGProps<SVGSVGElement>, 'children'> {
  size?: number;
  variant?: 'mono' | 'accent';
  title?: string;
}

/**
 * Original geometric VoiceDictation mark: a precision acoustic capsule
 * framed by balanced harmonic wave arcs. Theme-synchronized via currentColor
 * and semantic CSS tokens.
 */
export function AppLogo({
  size = 24,
  variant = 'accent',
  title,
  className,
  ...svgProps
}: AppLogoProps) {
  const classes = ['vd-app-logo', `vd-app-logo--${variant}`, className].filter(Boolean).join(' ');

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={classes}
      role={title ? 'img' : undefined}
      aria-label={title}
      aria-hidden={title ? undefined : true}
      {...svgProps}
    >
      {title ? <title>{title}</title> : null}
      {/* Outer squircle frame */}
      <rect
        x="2"
        y="2"
        width="28"
        height="28"
        rx="8.5"
        className="vd-app-logo__frame"
      />
      {/* Left & right harmonic soundwave bars */}
      <line
        x1="8.5"
        y1="13"
        x2="8.5"
        y2="19"
        stroke="currentColor"
        strokeWidth="2.1"
        strokeLinecap="round"
        className="vd-app-logo__wave-outer"
      />
      <line
        x1="23.5"
        y1="13"
        x2="23.5"
        y2="19"
        stroke="currentColor"
        strokeWidth="2.1"
        strokeLinecap="round"
        className="vd-app-logo__wave-outer"
      />
      {/* Central acoustic capsule */}
      <rect
        x="12.5"
        y="7.5"
        width="7"
        height="11.5"
        rx="3.5"
        className="vd-app-logo__capsule"
      />
      {/* Acoustic pickup cradle arc */}
      <path
        d="M10.5 16.75C10.5 19.79 12.96 22.25 16 22.25C19.04 22.25 21.5 19.79 21.5 16.75"
        stroke="currentColor"
        strokeWidth="2.1"
        strokeLinecap="round"
      />
      {/* Stand stem & base */}
      <line
        x1="16"
        y1="22.25"
        x2="16"
        y2="25.25"
        stroke="currentColor"
        strokeWidth="2.1"
        strokeLinecap="round"
      />
      <line
        x1="13.25"
        y1="25.25"
        x2="18.75"
        y2="25.25"
        stroke="currentColor"
        strokeWidth="2.1"
        strokeLinecap="round"
      />
    </svg>
  );
}
