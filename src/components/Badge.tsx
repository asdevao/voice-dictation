import type { HTMLAttributes, ReactNode } from 'react';
import './Badge.css';

export type BadgeVariant = 'default' | 'info' | 'success' | 'warning' | 'danger';
export type BadgeSize = 'sm' | 'md';

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
  size?: BadgeSize;
  dot?: boolean;
  icon?: ReactNode;
  children: ReactNode;
}

export function Badge({
  variant = 'default',
  size = 'md',
  dot = false,
  icon,
  className,
  children,
  ...rest
}: BadgeProps) {
  const classes = ['vd-badge', `vd-badge--${variant}`, `vd-badge--${size}`, className]
    .filter(Boolean)
    .join(' ');

  return (
    <span className={classes} {...rest}>
      {dot ? <span className="vd-badge__dot" aria-hidden="true" /> : null}
      {icon ? (
        <span className="vd-badge__icon" aria-hidden="true">
          {icon}
        </span>
      ) : null}
      <span className="vd-badge__label">{children}</span>
    </span>
  );
}
