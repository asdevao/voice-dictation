import { Loader2 } from 'lucide-react';
import type { ButtonHTMLAttributes, ReactNode, Ref } from 'react';
import './Button.css';

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger';
export type ButtonSize = 'sm' | 'md';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
  icon?: ReactNode;
  iconRight?: ReactNode;
  iconOnly?: boolean;
  fullWidth?: boolean;
  ref?: Ref<HTMLButtonElement>;
}

export function Button({
  variant = 'secondary',
  size = 'md',
  loading = false,
  icon,
  iconRight,
  iconOnly = false,
  fullWidth = false,
  disabled = false,
  type = 'button',
  className,
  children,
  ref,
  ...rest
}: ButtonProps) {
  const isDisabled = disabled || loading;
  const classes = [
    'vd-btn',
    `vd-btn--${variant}`,
    `vd-btn--${size}`,
    iconOnly ? 'vd-btn--icon-only' : '',
    fullWidth ? 'vd-btn--full' : '',
    loading ? 'vd-btn--loading' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <button
      ref={ref}
      type={type}
      className={classes}
      disabled={isDisabled}
      aria-busy={loading || undefined}
      {...rest}
    >
      {loading ? (
        <span className="vd-btn__icon vd-btn__spinner" aria-hidden="true">
          <Loader2 size={size === 'sm' ? 13 : 15} />
        </span>
      ) : icon ? (
        <span className="vd-btn__icon" aria-hidden="true">
          {icon}
        </span>
      ) : null}
      {children !== undefined && children !== null ? (
        <span className="vd-btn__label">{children}</span>
      ) : null}
      {!loading && iconRight ? (
        <span className="vd-btn__icon" aria-hidden="true">
          {iconRight}
        </span>
      ) : null}
    </button>
  );
}
