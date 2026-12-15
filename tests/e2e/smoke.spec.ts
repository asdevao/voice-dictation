import { expect, test } from '@playwright/test';

const WINDOWS = [
  { name: 'recorder', url: '/?window=recorder', expectedTitle: '悬浮录音条' },
  // The settings window shows the name of the current tab as its page title,
  // as the original does; the first tab is 常规.
  { name: 'settings', url: '/?window=settings', expectedTitle: '常规' },
  { name: 'main', url: '/?window=main', expectedTitle: '语音听写' },
] as const;

for (const win of WINDOWS) {
  test(`renders ?window=${win.name} with mock bridge without console errors`, async ({ page }) => {
    const consoleErrors: string[] = [];
    const pageErrors: string[] = [];

    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        consoleErrors.push(msg.text());
      }
    });
    page.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    await page.goto(win.url, { waitUntil: 'networkidle' });

    const root = page.locator(`main[data-window="${win.name}"]`);
    await expect(root).toBeVisible();
    await expect(root.locator('h1')).toHaveText(win.expectedTitle);
    await expect(page.locator('html')).toHaveAttribute('data-window', win.name);

    expect(consoleErrors).toEqual([]);
    expect(pageErrors).toEqual([]);
  });
}
