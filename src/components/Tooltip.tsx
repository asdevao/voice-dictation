import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import './Tooltip.css';

export type TooltipPlacement = 'top' | 'bottom' | 'left' | 'right';

export interface TooltipProps {
  content: ReactNode;
  children: ReactNode;
  placement?: TooltipPlacement;
  delayMs?: number;
  disabled?: boolean;
  className?: string;
}

export function Tooltip({
  content,
  children,
  placement = 'top',
  delayMs = 140,
  disabled = false,
  className,
}: TooltipProps) {
  const tooltipId = useId();
  const [visible, setVisible] = useState(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
      }
    };
  }, []);

  const clearTimer = () => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  };

  const handleShow = () => {
    if (disabled) {
      return;
    }
    clearTimer();
    if (delayMs <= 0) {
      setVisible(true);
      return;
    }
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      setVisible(true);
    }, delayMs);
  };

  const handleHide = () => {
    clearTimer();
    setVisible(false);
  };

  const isShown = visible && !disabled && content !== null && content !== undefined && content !== '';

  return (
    <span
      className={['vd-tooltip', className].filter(Boolean).join(' ')}
      onMouseEnter={handleShow}
      onMouseLeave={handleHide}
      onFocus={handleShow}
      onBlur={handleHide}
    >
      <span className="vd-tooltip__trigger" aria-describedby={isShown ? tooltipId : undefined}>
        {children}
      </span>
      {isShown ? (
        <span
          id={tooltipId}
          role="tooltip"
          className={`vd-tooltip__bubble vd-tooltip__bubble--${placement}`}
        >
          {content}
        </span>
      ) : null}
    </span>
  );
}
