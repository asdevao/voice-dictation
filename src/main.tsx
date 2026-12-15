import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { ErrorBoundary } from './components/ErrorBoundary';
import { applyTheme } from './theme';
import { resolveWindowName } from './windows/registry';
import { WindowHost } from './windows/WindowHost';
import './styles/tokens.css';
import './styles/base.css';

const windowName = resolveWindowName(window.location.search);
document.documentElement.dataset.window = windowName;
applyTheme('system');

const container = document.getElementById('root');

if (!container) {
  throw new Error('Root container "#root" not found in index.html.');
}

createRoot(container).render(
  <StrictMode>
    <ErrorBoundary>
      <WindowHost windowName={windowName} />
    </ErrorBoundary>
  </StrictMode>,
);
