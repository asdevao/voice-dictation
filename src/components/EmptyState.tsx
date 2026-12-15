import type { ReactNode } from 'react';
import './EmptyState.css';

export interface EmptyStateProps {
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  action?: ReactNode;
  compact?: boolean;
  className?: string;
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  compact = false,
  className,
}: EmptyStateProps) {
  const classes = ['vd-empty-state', compact ? 'vd-empty-state--compact' : '', className]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={classes}>
      {icon ? (
        <div className="vd-empty-state__icon" aria-hidden="true">
          {icon}
        </div>
      ) : null}
      <h3 className="vd-empty-state__title">{title}</h3>
      {description ? <p className="vd-empty-state__description">{description}</p> : null}
      {action ? <div className="vd-empty-state__action">{action}</div> : null}
    </div>
  );
}
