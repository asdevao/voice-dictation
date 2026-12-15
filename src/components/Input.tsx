import { Eye, EyeOff, X } from 'lucide-react';
import {
  useId,
  useRef,
  useState,
  type InputHTMLAttributes,
  type ReactNode,
  type Ref,
  type TextareaHTMLAttributes,
} from 'react';
import { useI18n } from '../i18n';
import './Input.css';

export type InputSize = 'sm' | 'md';

export interface InputProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'size'> {
  size?: InputSize;
  prefixIcon?: ReactNode;
  clearable?: boolean;
  onClear?: () => void;
  passwordToggle?: boolean;
  error?: boolean;
  fullWidth?: boolean;
  inputClassName?: string;
  ref?: Ref<HTMLInputElement>;
}

function mergeRefs<T>(
  localRef: { current: T | null },
  externalRef?: Ref<T>,
): (node: T | null) => void {
  return (node) => {
    localRef.current = node;
    if (typeof externalRef === 'function') {
      externalRef(node);
    } else if (externalRef && typeof externalRef === 'object') {
      (externalRef as { current: T | null }).current = node;
    }
  };
}

export function Input({
  size = 'md',
  prefixIcon,
  clearable = false,
  onClear,
  passwordToggle = false,
  error = false,
  fullWidth = false,
  type = 'text',
  value,
  defaultValue,
  disabled = false,
  readOnly = false,
  className,
  inputClassName,
  id,
  onChange,
  ref,
  ...rest
}: InputProps) {
  const { t } = useI18n();
  const autoId = useId();
  const inputId = id ?? autoId;
  const innerRef = useRef<HTMLInputElement | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [uncontrolledHasValue, setUncontrolledHasValue] = useState(() =>
    Boolean(defaultValue !== undefined && String(defaultValue).length > 0),
  );

  const isControlled = value !== undefined;
  const hasValue = isControlled ? String(value).length > 0 : uncontrolledHasValue;
  const isPasswordField = type === 'password';
  const showPasswordButton = isPasswordField && passwordToggle && !disabled;
  const showClearButton = clearable && hasValue && !disabled && !readOnly;
  const resolvedType = isPasswordField && revealed ? 'text' : type;

  const handleChange: InputHTMLAttributes<HTMLInputElement>['onChange'] = (event) => {
    if (!isControlled) {
      setUncontrolledHasValue(event.target.value.length > 0);
    }
    onChange?.(event);
  };

  const handleClear = () => {
    const el = innerRef.current;
    if (onClear) {
      onClear();
    } else if (el) {
      const descriptor = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
      descriptor?.set?.call(el, '');
      el.dispatchEvent(new Event('input', { bubbles: true }));
    }
    if (!isControlled) {
      setUncontrolledHasValue(false);
    }
    el?.focus();
  };

  const wrapperClasses = [
    'vd-input-wrap',
    `vd-input-wrap--${size}`,
    error ? 'vd-input-wrap--error' : '',
    disabled ? 'vd-input-wrap--disabled' : '',
    fullWidth ? 'vd-input-wrap--full' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={wrapperClasses}>
      {prefixIcon ? (
        <span className="vd-input__prefix" aria-hidden="true">
          {prefixIcon}
        </span>
      ) : null}
      <input
        ref={mergeRefs(innerRef, ref)}
        id={inputId}
        type={resolvedType}
        value={value}
        defaultValue={defaultValue}
        disabled={disabled}
        readOnly={readOnly}
        onChange={handleChange}
        aria-invalid={error || undefined}
        className={['vd-input__field', inputClassName].filter(Boolean).join(' ')}
        {...rest}
      />
      {showClearButton || showPasswordButton ? (
        <span className="vd-input__actions">
          {showClearButton ? (
            <button
              type="button"
              className="vd-input__action-btn"
              onClick={handleClear}
              aria-label={t('common.input.clear')}
              tabIndex={-1}
            >
              <X size={13} />
            </button>
          ) : null}
          {showPasswordButton ? (
            <button
              type="button"
              className="vd-input__action-btn"
              onClick={() => setRevealed((prev) => !prev)}
              aria-label={
                revealed ? t('common.input.hidePassword') : t('common.input.showPassword')
              }
              aria-pressed={revealed}
            >
              {revealed ? <EyeOff size={14} /> : <Eye size={14} />}
            </button>
          ) : null}
        </span>
      ) : null}
    </div>
  );
}

export interface TextareaProps extends TextareaHTMLAttributes<HTMLTextAreaElement> {
  error?: boolean;
  fullWidth?: boolean;
  resizable?: boolean;
  ref?: Ref<HTMLTextAreaElement>;
}

export function Textarea({
  error = false,
  fullWidth = false,
  resizable = true,
  className,
  ref,
  ...rest
}: TextareaProps) {
  const classes = [
    'vd-textarea',
    error ? 'vd-textarea--error' : '',
    fullWidth ? 'vd-textarea--full' : '',
    resizable ? '' : 'vd-textarea--no-resize',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  return <textarea ref={ref} aria-invalid={error || undefined} className={classes} {...rest} />;
}
