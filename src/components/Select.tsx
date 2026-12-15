import { ChevronDown } from 'lucide-react';
import { createElement, useId, type ChangeEvent } from 'react';
import './Select.css';

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  disabled?: boolean;
}

export type SelectSize = 'sm' | 'md';
export type SelectVariant = 'default' | 'settings' | 'compact' | 'overlay' | 'onboarding' | 'transparent';

export interface SelectProps<T extends string = string> {
  options: readonly SelectOption<T>[];
  value: T;
  onChange: (value: T) => void;
  disabled?: boolean;
  placeholder?: string;
  id?: string;
  name?: string;
  ariaLabel?: string;
  size?: SelectSize;
  variant?: SelectVariant;
  fullWidth?: boolean;
  className?: string;
  'data-testid'?: string;
}

export function Select<T extends string = string>({
  options,
  value,
  onChange,
  disabled = false,
  placeholder,
  id,
  name,
  ariaLabel,
  size = 'md',
  variant = 'default',
  fullWidth = false,
  className,
  'data-testid': dataTestId,
}: SelectProps<T>) {
  const autoId = useId();
  const selectId = id ?? autoId;
  // `<selectedcontent>` (Chromium) does not refresh when an option label changes
  // while the value stays the same (for example after a UI language switch), so
  // the element that holds it is re-mounted whenever the selected label changes.
  const selectedLabel =
    options.find((option) => option.value === value)?.label ?? placeholder ?? '';

  const handleChange = (event: ChangeEvent<HTMLSelectElement>) => {
    onChange(event.target.value as T);
  };

  const classes = [
    'vd-select',
    `vd-select--${size}`,
    `vd-select--${variant}`,
    disabled ? 'vd-select--disabled' : '',
    fullWidth ? 'vd-select--full' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <span className={classes}>
      <select
        id={selectId}
        name={name}
        value={value}
        disabled={disabled}
        aria-label={ariaLabel}
        data-testid={dataTestId}
        onChange={handleChange}
        className="vd-select__native"
      >
        <button
          key={selectedLabel}
          type="button"
          className="vd-select__trigger-btn"
          tabIndex={-1}
          aria-hidden="true"
        >
          {createElement('selectedcontent', { className: 'vd-select__value' })}
        </button>
        {placeholder ? (
          <option value="" disabled>
            {placeholder}
          </option>
        ) : null}
        {options.map((option) => (
          <option key={option.value} value={option.value} disabled={option.disabled}>
            {option.label}
          </option>
        ))}
      </select>
      <span className="vd-select__chevron" aria-hidden="true">
        <ChevronDown size={14} strokeWidth={1.8} />
      </span>
    </span>
  );
}
