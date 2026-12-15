import { Component, type ErrorInfo, type ReactNode } from 'react';
import { useI18n } from '../i18n';
import './ErrorBoundary.css';

interface ErrorFallbackProps {
  error: Error | null;
  onReload: () => void;
}

function ErrorFallback({ error, onReload }: ErrorFallbackProps) {
  const { t } = useI18n();

  return (
    <div className="vd-error-boundary" role="alert">
      <div className="vd-error-boundary__card">
        <h1 className="vd-error-boundary__title">{t('common.errorBoundary.title')}</h1>
        <p className="vd-error-boundary__description">{t('common.errorBoundary.description')}</p>
        {error?.message ? (
          <p className="vd-error-boundary__details">
            {t('common.errorBoundary.details', { message: error.message })}
          </p>
        ) : null}
        <button type="button" className="vd-error-boundary__reload" onClick={onReload}>
          {t('common.reload')}
        </button>
      </div>
    </div>
  );
}

export interface ErrorBoundaryProps {
  children: ReactNode;
  onReload?: () => void;
}

interface ErrorBoundaryState {
  hasError: boolean;
  error: Error | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = {
    hasError: false,
    error: null,
  };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return {
      hasError: true,
      error,
    };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error('[ErrorBoundary] Uncaught render error:', error, info.componentStack);
  }

  private handleReload = (): void => {
    if (this.props.onReload) {
      this.props.onReload();
      return;
    }
    window.location.reload();
  };

  render(): ReactNode {
    if (this.state.hasError) {
      return <ErrorFallback error={this.state.error} onReload={this.handleReload} />;
    }
    return this.props.children;
  }
}
