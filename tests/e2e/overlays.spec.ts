import { expect, test, type Page } from '@playwright/test';

interface MockSeedOptions {
  theme: 'light' | 'dark';
  uiLanguage?: 'zh' | 'en';
  showLiveTranscript?: boolean;
  resultDisplay?: 'none' | 'dictation' | 'translation';
}

function attachErrorCollector(page: Page): {
  consoleErrors: string[];
  pageErrors: string[];
} {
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

  return { consoleErrors, pageErrors };
}

async function seedMockSettings(page: Page, options: MockSeedOptions): Promise<void> {
  await page.addInitScript((seed) => {
    window.localStorage.setItem(
      'vd.mock.settings',
      JSON.stringify({
        theme: seed.theme,
        uiLanguage: seed.uiLanguage ?? 'zh',
        showLiveTranscript: seed.showLiveTranscript ?? false,
        resultDisplay: seed.resultDisplay ?? 'translation',
      }),
    );
  }, options);
}

for (const theme of ['light', 'dark'] as const) {
  test.describe(`overlay windows (${theme} theme)`, () => {
    test(`recorder dictate mode shows fixed 160x40 capsule, waveform, live transcript, and result card with copy capsule (${theme})`, async ({
      page,
    }) => {
      const { consoleErrors, pageErrors } = attachErrorCollector(page);
      await seedMockSettings(page, {
        theme,
        uiLanguage: 'zh',
        showLiveTranscript: true,
        resultDisplay: 'dictation',
      });

      await page.setViewportSize({ width: 420, height: 280 });
      await page.goto('/?window=recorder&autostart=dictate&live=1&demo=controls', {
        waitUntil: 'networkidle',
      });

      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await expect(page.locator('html')).toHaveAttribute('data-window', 'recorder');

      const capsule = page.getByTestId('recorder-capsule');
      await expect(capsule).toBeVisible();
      await expect(capsule).toHaveAttribute('data-mode', 'dictate');
      await expect(capsule).toHaveAttribute('data-phase', 'recording', { timeout: 3000 });
      await expect(capsule).toContainText('直接说');

      // Fixed 160x40 pill with 5 waveform bars and no inline stop/cancel buttons
      const box = await capsule.boundingBox();
      expect(Math.round(box?.width ?? 0)).toBe(160);
      expect(Math.round(box?.height ?? 0)).toBe(40);
      await expect(capsule.locator('.vd-waveform__bar')).toHaveCount(5);
      await expect(page.getByTestId('recorder-stop-btn')).toHaveCount(0);
      await expect(page.getByTestId('recorder-cancel-btn')).toHaveCount(0);

      // Live transcript panel grows while recording
      const livePanel = page.getByTestId('recorder-live-preview');
      await expect(livePanel).toBeVisible({ timeout: 3000 });

      // Finish recording via demo toolbar (native uses global hotkey)
      await page.getByTestId('recorder-demo-stop').click();

      // Result card appears above the capsule, while capsule switches to copy action
      const resultCard = page.getByTestId('recorder-result-card');
      await expect(resultCard).toBeVisible({ timeout: 3000 });
      await expect(resultCard).toHaveAttribute('data-kind', 'dictation');
      await expect(page.getByTestId('recorder-result-copy')).toContainText('点击复制');

      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
    });

    test(`recorder translate mode with paste-fallback displays notice, result card, copy capsule, and dismiss (${theme})`, async ({
      page,
      context,
    }) => {
      await context.grantPermissions(['clipboard-read', 'clipboard-write']);
      const { consoleErrors, pageErrors } = attachErrorCollector(page);
      await seedMockSettings(page, {
        theme,
        uiLanguage: 'zh',
        showLiveTranscript: true,
        resultDisplay: 'translation',
      });

      await page.setViewportSize({ width: 420, height: 320 });
      await page.goto(
        '/?window=recorder&autostart=translate&scenario=paste-fallback&live=1&demo=controls',
        { waitUntil: 'networkidle' },
      );

      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);

      const capsule = page.getByTestId('recorder-capsule');
      await expect(capsule).toBeVisible();
      await expect(capsule).toHaveAttribute('data-mode', 'translate');
      await expect(capsule).toHaveAttribute('data-phase', 'recording', { timeout: 3000 });

      const langTrigger = page.getByTestId('recorder-language-trigger');
      await expect(langTrigger).toBeVisible();
      await expect(langTrigger).toContainText('英语');

      // Wait briefly for transcript & translation preview to populate
      const livePanel = page.getByTestId('recorder-live-preview');
      await expect(livePanel).toBeVisible({ timeout: 3000 });

      // Stop recording to trigger paste-fallback notice + result card
      await page.getByTestId('recorder-demo-stop').click();

      const resultCard = page.getByTestId('recorder-result-card');
      await expect(resultCard).toBeVisible({ timeout: 3000 });
      await expect(resultCard).toHaveAttribute('data-kind', 'translation');
      await expect(page.getByTestId('recorder-paste-status')).toContainText('没能填入当前输入框');

      // R-01: the capsule keeps a 56 px transparent margin to the window bottom and the
      // content area stays centred and at least 265 px wide in every state.
      const viewport = page.viewportSize() ?? { width: 0, height: 0 };
      const capsuleBox = await capsule.boundingBox();
      expect(Math.round((capsuleBox?.y ?? 0) + (capsuleBox?.height ?? 0))).toBe(viewport.height - 56);
      const surfaceBox = await page.locator('.vd-recorder-surface').boundingBox();
      expect(surfaceBox?.width ?? 0).toBeGreaterThanOrEqual(265);
      expect(
        Math.abs((surfaceBox?.x ?? 0) + (surfaceBox?.width ?? 0) / 2 - viewport.width / 2),
      ).toBeLessThan(1);

      // Copy text via capsule button and verify copied feedback
      const copyBtn = page.getByTestId('recorder-result-copy');
      await expect(copyBtn).toContainText('点击复制');
      await copyBtn.click();
      await expect(copyBtn).toContainText('已复制');

      // Dismiss result card
      await page.getByTestId('recorder-result-dismiss').click();
      await expect(resultCard).toBeHidden();

      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
    });

    test(`language-picker renders 3-column grid, searches 125 languages, and selects target language (${theme})`, async ({
      page,
    }) => {
      const { consoleErrors, pageErrors } = attachErrorCollector(page);
      await seedMockSettings(page, { theme, uiLanguage: 'zh' });

      await page.setViewportSize({ width: 450, height: 490 });
      await page.goto('/?window=language-picker', { waitUntil: 'networkidle' });

      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      await expect(page.locator('html')).toHaveAttribute('data-window', 'language-picker');
      await expect(page.getByTestId('language-picker-common')).toBeVisible();
      await expect(page.getByTestId('language-picker-rail')).toBeVisible();
      await expect(page.getByTestId('language-picker-close')).toHaveCount(0);

      // English displays nativeName + 英语 in common 3-column grid
      const commonEn = page.getByTestId('language-picker-common').getByTestId('language-option-en');
      await expect(commonEn).toContainText('English');
      await expect(commonEn).toContainText('英语');
      await expect(commonEn).toHaveAttribute('aria-selected', 'true');

      const searchInput = page.getByTestId('language-picker-search');
      await searchInput.fill('日本語');

      const jaRow = page.getByTestId('language-option-ja');
      await expect(jaRow).toBeVisible();
      await jaRow.click();
      await expect(jaRow).toHaveAttribute('aria-selected', 'true');

      // Clear search and confirm Japanese is selected in common grid
      await searchInput.fill('');
      const commonJa = page.getByTestId('language-picker-common').getByTestId('language-option-ja');
      await expect(commonJa).toHaveAttribute('aria-selected', 'true');

      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
    });

    test(`toast-notice renders forced-dark typingHint and hotWord (single, multi, scroll) with hover pause and undo (${theme})`, async ({
      page,
    }) => {
      const { consoleErrors, pageErrors } = attachErrorCollector(page);
      await seedMockSettings(page, { theme, uiLanguage: 'zh' });

      await page.setViewportSize({ width: 380, height: 240 });

      // 1. typingHint: single dark row aligned to bottom
      await page.goto('/?window=toast-notice&demo=typingHint', { waitUntil: 'networkidle' });
      await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
      const typingToast = page.getByTestId('toast-typing-hint');
      await expect(typingToast).toBeVisible();
      await expect(typingToast).toContainText('按');
      await expect(typingToast).toContainText('右 Alt');
      await expect(typingToast).toContainText('开始说话');
      const typingBg = await typingToast.evaluate((el) => getComputedStyle(el).backgroundColor);
      expect(typingBg).toBe('rgba(11, 12, 13, 0.8)');

      await page.getByTestId('toast-dismiss-btn').click();
      await expect(typingToast).toBeHidden();

      // 2. hotWord single word with countdown ring
      await page.goto('/?window=toast-notice&demo=hotWord', { waitUntil: 'networkidle' });
      const singleToast = page.getByTestId('toast-hotword');
      await expect(singleToast).toBeVisible();
      await expect(singleToast).toHaveAttribute('data-variant', 'single');
      await expect(singleToast).toContainText('「Tauri」已加入词典');
      await expect(page.getByTestId('toast-countdown-ring')).toBeVisible();

      // 3. hotWord with multiple words, hover pause, and per-word undo
      await page.goto('/?window=toast-notice&demo=hotWordMulti', { waitUntil: 'networkidle' });
      const hotWordToast = page.getByTestId('toast-hotword');
      await expect(hotWordToast).toBeVisible();
      await expect(hotWordToast).toHaveAttribute('data-variant', 'multiple');
      await expect(hotWordToast).toContainText('已识别 (2个) 词汇，将自动加入到词典');
      await expect(page.getByTestId('toast-countdown-ring')).toBeVisible();
      await expect(page.getByTestId('toast-undo-all-btn')).toHaveCount(0);

      await hotWordToast.hover();
      await expect(hotWordToast).toHaveAttribute('data-paused', 'true');

      await page.getByTestId('toast-undo-mock-hw-3').click();
      await expect(page.getByTestId('toast-undo-mock-hw-3')).toHaveCount(0);
      await expect(hotWordToast).toHaveAttribute('data-variant', 'single');
      await expect(page.getByTestId('toast-undo-mock-hw-2')).toBeVisible();

      await page.getByTestId('toast-undo-mock-hw-2').click();
      await expect(hotWordToast).toBeHidden();

      // 4. hotWord scrollable 5-word list with bottom fade mask
      await page.goto('/?window=toast-notice&demo=hotWordScroll', { waitUntil: 'networkidle' });
      await expect(page.getByTestId('toast-hotword-list')).toBeVisible();
      await expect(page.locator('.vd-toast-hotword-list-frame')).toHaveAttribute(
        'data-has-more',
        'true',
      );

      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
    });
  });
}

test('recorder failure capsule shows the complete English message without truncation', async ({
  page,
}) => {
  const { consoleErrors, pageErrors } = attachErrorCollector(page);
  await seedMockSettings(page, { theme: 'light', uiLanguage: 'en' });

  await page.setViewportSize({ width: 560, height: 260 });
  await page.goto('/?window=recorder&autostart=dictate&scenario=failed&demo=controls', {
    waitUntil: 'networkidle',
  });

  const capsule = page.getByTestId('recorder-capsule');
  await expect(capsule).toHaveAttribute('data-phase', 'recording', { timeout: 3000 });
  await page.getByTestId('recorder-demo-stop').click();

  // Failed pill: 40px high, wider than the recording pill, text never clipped
  await expect(capsule).toHaveAttribute('data-phase', 'failed', { timeout: 5000 });
  const message = capsule.locator('.vd-capsule__failure-text');
  await expect(message).toHaveText('Speech recognition failed. Please try again.');
  expect(await message.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  const box = await capsule.boundingBox();
  expect(Math.round(box?.height ?? 0)).toBe(40);
  expect(Math.round(box?.width ?? 0)).toBeGreaterThanOrEqual(300);

  // R-01: with only the capsule visible the content area keeps a 265x134 footprint, centred,
  // 56 px above the window bottom (the reported window size is 377 x 246).
  const surface = await page.locator('.vd-recorder-surface').boundingBox();
  expect(Math.round(surface?.width ?? 0)).toBe(265);
  expect(Math.round(surface?.height ?? 0)).toBe(134);
  expect(Math.round((surface?.y ?? 0) + (surface?.height ?? 0))).toBe(260 - 56);
  expect(Math.round((surface?.x ?? 0) + (surface?.width ?? 0) / 2)).toBe(280);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});

test('overlays render English copy cleanly with zero Chinese characters', async ({ page }) => {
  const { consoleErrors, pageErrors } = attachErrorCollector(page);
  await seedMockSettings(page, { theme: 'dark', uiLanguage: 'en' });

  await page.setViewportSize({ width: 450, height: 490 });
  await page.goto('/?window=language-picker', { waitUntil: 'networkidle' });
  await expect(page.locator('h1')).toHaveText('Choose translation language');
  await expect(page.getByTestId('language-picker-search')).toHaveAttribute(
    'placeholder',
    'Search languages',
  );

  await page.setViewportSize({ width: 380, height: 240 });
  await page.goto('/?window=toast-notice&demo=typingHint', { waitUntil: 'networkidle' });
  const toast = page.getByTestId('toast-typing-hint');
  await expect(toast).toContainText('Press');
  await expect(toast).toContainText('Right Alt');
  await expect(toast).toContainText('to start speaking');
  const toastText = (await toast.textContent()) ?? '';
  expect(toastText).not.toMatch(/[\u4e00-\u9fa5]/);

  await page.goto('/?window=toast-notice&demo=hotWordMulti', { waitUntil: 'networkidle' });
  const hwToast = page.getByTestId('toast-hotword');
  await expect(hwToast).toContainText('2 terms recognized and added to dictionary');
  const hwText = (await hwToast.textContent()) ?? '';
  expect(hwText).not.toMatch(/[\u4e00-\u9fa5]/);

  expect(consoleErrors).toEqual([]);
  expect(pageErrors).toEqual([]);
});
