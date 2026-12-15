import { useId, type ReactNode } from 'react';
import './Switch.css';

export interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  id?: string;
  label?: ReactNode;
  ariaLabel?: string;
  size?: 'sm' | 'md';
  className?: string;
  'data-testid'?: string;
}

export function Switch({
  checked,
  onChange,
  disabled = false,
  id,
  label,
  ariaLabel,
  size = 'md',
  className,
  'data-testid': dataTestId,
}: SwitchProps) {
  const labelId = useId();
  const handleToggle = () => {
    if (disabled) {
      return;
    }
    onChange(!checked);
  };

  const buttonClasses = [
    'vd-switch',
    `vd-switch--${size}`,
    checked ? 'vd-switch--checked' : '',
    disabled ? 'vd-switch--disabled' : '',
    !label ? className : '',
  ]
    .filter(Boolean)
    .join(' ');

  const control = (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      aria-labelledby={label && !ariaLabel ? labelId : undefined}
      data-checked={checked ? 'true' : 'false'}
      data-testid={dataTestId}
      disabled={disabled}
      className={buttonClasses}
      onClick={handleToggle}
    >
      <span className="vd-switch__thumb" aria-hidden="true" />
    </button>
  );

  if (!label) {
    return control;
  }

  return (
    <span
      className={['vd-switch-field', disabled ? 'vd-switch-field--disabled' : '', className]
        .filter(Boolean)
        .join(' ')}
    >
      {control}
      <span id={labelId} className="vd-switch-field__label" onClick={handleToggle}>
        {label}
      </span>
    </span>
  );
}
