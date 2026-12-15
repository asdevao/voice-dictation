import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ErrorBoundary } from '../../src/components/ErrorBoundary';
import { setLanguage } from '../../src/i18n';
import { applyTheme, getResolvedTheme, subscribeTheme } from '../../src/theme';
import { resolveWindowName } from '../../src/windows/registry';

function CrashComponent(): never {
  throw new Error('Render crash test');
}

describe('theme, window registry, and ErrorBoundary', () => {
  const originalMatchMedia = window.matchMedia;

  afterEach(() => {
    window.matchMedia = originalMatchMedia;
    setLanguage('zh');
    applyTheme('light');
  });

  it('applies light, dark, and system themes and reacts to OS preference changes', () => {
    let matchesDark = false;
    const changeListeners = new Set<(event: MediaQueryListEvent) => void>();

    window.matchMedia = vi.fn().mockImplementation((query: string) => ({
      matches: matchesDark,
      media: query,
      onchange: null,
      addEventListener: (_type: string, listener: (event: MediaQueryListEvent) => void) => {
        changeListeners.add(listener);
      },
      removeEventListener: (_type: string, listener: (event: MediaQueryListEvent) => void) => {
        changeListeners.delete(listener);
      },
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }));

    const seen: string[] = [];
    const unsub = subscribeTheme((snap) => seen.push(`${snap.preference}:${snap.resolved}`));

    applyTheme('dark');
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(getResolvedTheme()).toBe('dark');

    applyTheme('system');
    expect(document.documentElement.dataset.theme).toBe('light');

    matchesDark = true;
    for (const listener of changeListeners) {
      listener({ matches: true, media: '(prefers-color-scheme: dark)' } as MediaQueryListEvent);
    }
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(seen).toEqual(['dark:dark', 'system:light', 'system:dark']);

    unsub();
  });

  it('resolves all five window names and defaults unknown/empty params to main', () => {
    expect(resolveWindowName('')).toBe('main');
    expect(resolveWindowName('?window=main')).toBe('main');
    expect(resolveWindowName('?window=settings')).toBe('settings');
    expect(resolveWindowName('?window=recorder')).toBe('recorder');
    expect(resolveWindowName('?window=language-picker')).toBe('language-picker');
    expect(resolveWindowName('?window=toast-notice')).toBe('toast-notice');
    expect(resolveWindowName('?window=unknown')).toBe('main');
  });

  it('renders localized fallback with reload button on uncaught error', () => {
    const consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    const onReload = vi.fn();

    render(
      <ErrorBoundary onReload={onReload}>
        <CrashComponent />
      </ErrorBoundary>,
    );

    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(screen.getByText('界面加载出现异常')).toBeInTheDocument();
    expect(screen.getByText('错误信息：Render crash test')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '重新加载' }));
    expect(onReload).toHaveBeenCalledTimes(1);

    consoleErrorSpy.mockRestore();
  });
});
