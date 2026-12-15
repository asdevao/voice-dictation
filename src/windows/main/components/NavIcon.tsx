/**
 * The four main-window navigation icons (spec §3.1): microphone, clock, gauge
 * and a closed book with a letter "A". Each one has an outline version and a
 * filled version for the current page; all are drawn with `currentColor`.
 */
export type NavIconName = 'home' | 'history' | 'usage' | 'dictionary';

export interface NavIconProps {
  name: NavIconName;
  /** True for the current page: the main shape is filled. */
  active: boolean;
}

const STROKE = 1.6;

function SvgProps({ children }: { children: React.ReactNode }) {
  return (
    <svg
      viewBox="0 0 20 20"
      fill="none"
      stroke="currentColor"
      strokeWidth={STROKE}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

export function NavIcon({ name, active }: NavIconProps) {
  if (name === 'home') {
    return (
      <SvgProps>
        {/* Microphone: the capsule is filled on the current page. */}
        <rect
          x="7"
          y="2"
          width="6"
          height="10"
          rx="3"
          fill={active ? 'currentColor' : 'none'}
          stroke={active ? 'none' : 'currentColor'}
        />
        <path d="M4.6 9.6v.9a5.4 5.4 0 0 0 10.8 0v-.9" />
        <path d="M10 15.9v2.1" />
      </SvgProps>
    );
  }

  if (name === 'history') {
    return (
      <SvgProps>
        {/* Clock: the face is filled on the current page, the hands take the inverse colour. */}
        <circle
          cx="10"
          cy="10"
          r={active ? 8.4 : 7.6}
          fill={active ? 'currentColor' : 'none'}
          stroke={active ? 'none' : 'currentColor'}
        />
        <path d="M10 5.7V10h2.9" stroke={active ? 'var(--vd-nav-icon-inverse)' : 'currentColor'} />
      </SvgProps>
    );
  }

  if (name === 'usage') {
    return (
      <SvgProps>
        {/* Gauge: a ring open on the right with a short needle; a filled half disc on the current page. */}
        {active ? (
          <path d="M2.6 11.2a7.4 7.4 0 0 1 14.8 0Z" fill="currentColor" stroke="none" />
        ) : (
          <>
            <path d="M15.36 6.5A7 7 0 1 0 15.36 15.5" />
            <path d="M10 11.2l2.7-3.22" />
          </>
        )}
      </SvgProps>
    );
  }

  return (
    <SvgProps>
      {/* Closed book with a letter "A"; filled with a cut-out letter on the current page. */}
      <rect
        x="3.2"
        y="2.4"
        width="13.6"
        height="15.2"
        rx="2.6"
        fill={active ? 'currentColor' : 'none'}
        stroke={active ? 'none' : 'currentColor'}
      />
      <path
        d="M7.7 13.4 10 6.9l2.3 6.5M8.5 11.3h3"
        stroke={active ? 'var(--vd-nav-icon-inverse)' : 'currentColor'}
      />
    </SvgProps>
  );
}
