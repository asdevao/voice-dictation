import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test, type Page } from '@playwright/test';

const BANNED_BRAND_RE = /网易|叭哥|有道|bage|youdao|netease/i;
const ALL_TABS = [
  'general',
  'shortcuts',
  'permissions',
  'services',
  'diagnostics',
  'about',
] as const;

// Tab ids that the original also has, with their page titles in zh / en
const PAGE_TITLES: Record<string, { zh: string; en: string }> = {
  general: { zh: '常规', en: 'General' },
  shortcuts: { zh: '快捷键', en: 'Hotkeys' },
  permissions: { zh: '权限设置', en: 'Permissions' },
  services: { zh: '服务配置', en: 'Services' },
  diagnostics: { zh: '诊断', en: 'Diagnostics' },
  about: { zh: '关于', en: 'About' },
};

const SCREENSHOT_DIR = process.env.VD_SCREENSHOT_DIR?.trim() || '';

function attachErrorGuards(page: Page) {
  const errors: string[] = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      errors.push(`console.error: ${msg.text()}`);
    }
  });
  page.on('pageerror', (err) => {
    errors.push(`pageerror: ${err.message}`);
  });
  return errors;
}

async function assertNoHorizontalOverflow(page: Page, contextLabel: string) {
  const metrics = await page.evaluate(() => {
    const content = document.querySelector<HTMLElement>('.settings-content');
    return {
      docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      contentOverflow: content ? content.scrollWidth - content.clientWidth : 0,
    };
  });
  expect(metrics.docOverflow, `${contextLabel}: document horizontal overflow`).toBeLessThanOrEqual(
    2,
  );
  expect(
    metrics.contentOverflow,
    `${contextLabel}: settings content horizontal overflow`,
  ).toBeLessThanOrEqual(2);
}

async function assertNoBannedBrands(page: Page, contextLabel: string) {
  const bodyText = await page.evaluate(() => document.body.innerText);
  expect(BANNED_BRAND_RE.test(bodyText), `${contextLabel}: found banned brand text`).toBe(false);
}

/** Common page layout (S-04): one page title, no subtitle, content inside the scroll area. */
async function assertCommonPageLayout(page: Page, tab: string, lang: 'zh' | 'en') {
  const tabBar = page.getByTestId(`settings-tab-${tab}`);
  await expect(tabBar).toBeVisible();
  await expect(page.locator('h1')).toHaveCount(1);
  await expect(page.locator('h1')).toHaveText(PAGE_TITLES[tab][lang]);
  await expect(page.locator('h1')).toHaveClass(/settings-page__title/);
  await expect(tabBar.locator('.settings-page__subtitle')).toHaveCount(0);
  await expect(tabBar.locator(':scope > .settings-page__scroll')).toHaveCount(1);
  await expect(tabBar.locator(':scope > .settings-card')).toHaveCount(0);
}

/** The save status bar shows only while saving or when a save failed (S-02). */
async function assertNoSaveBar(page: Page) {
  await expect(page.getByTestId('settings-save-feedback')).toHaveCount(0);
}

test.describe('Settings Window', () => {
  test.use({ viewport: { width: 820, height: 600 } });

  test('navigates all 6 tabs cleanly with zero console errors or brand leaks', async ({ page }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings');
    await expect(page.locator('main[data-window="settings"]')).toBeVisible();
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();

    // Six sidebar items, each with an icon and a text label; no extra in-page window title
    await expect(page.locator('.settings-nav__item')).toHaveCount(6);
    await expect(page.locator('.settings-nav__item svg')).toHaveCount(6);
    await expect(page.locator('.settings-nav__label')).toHaveText([
      '常规',
      '快捷键',
      '权限设置',
      '服务配置',
      '诊断',
      '关于',
    ]);

    for (const tab of ALL_TABS) {
      await page.getByTestId(`settings-nav-${tab}`).click();
      await assertCommonPageLayout(page, tab, 'zh');
      await expect(page.getByTestId(`settings-nav-${tab}`)).toHaveAttribute('aria-current', 'page');
      await assertNoHorizontalOverflow(page, `tab:${tab}`);
      await assertNoBannedBrands(page, `tab:${tab}`);
    }

    // Direct URL ?tab=services opens services tab immediately
    await page.goto('/?window=settings&tab=services');
    await expect(page.getByTestId('settings-tab-services')).toBeVisible();

    expect(errors).toEqual([]);
  });

  test('General tab updates theme, language, startup dependency, and result display', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=general');
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();

    // General page = one general card (with the「音频」group heading) + the audio card
    const generalPage = page.getByTestId('settings-tab-general');
    await expect(generalPage.locator('.settings-card')).toHaveCount(2);
    await expect(generalPage.locator('.settings-card--general .settings-section-heading h2')).toHaveText(
      '音频',
    );
    await expect(generalPage.locator('.settings-row__desc, .settings-card__desc')).toHaveCount(0);

    // Result display: three inline thumbnails labelled like the original
    await expect(page.getByTestId('result-display-none')).toContainText('不展示');
    await expect(page.getByTestId('result-display-dictation')).toContainText('口述结果');
    await expect(page.getByTestId('result-display-translation')).toContainText('翻译结果');

    // Theme segment: three text-only options
    const themeGroup = page.getByRole('radiogroup', { name: '皮肤主题' });
    await expect(themeGroup.getByRole('radio')).toHaveCount(3);
    await expect(themeGroup.locator('svg')).toHaveCount(0);
    await page.getByTestId('theme-option-dark').click();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    // A successful save leaves no status bar behind
    await assertNoSaveBar(page);

    // Turning off launchAtLogin disables hiddenOnLaunch
    const launchSwitch = page.getByRole('switch', { name: '开机自启动' });
    const hiddenSwitch = page.getByRole('switch', { name: '开机启动时不显示主窗口' });
    await expect(launchSwitch).toHaveAttribute('aria-checked', 'true');
    await launchSwitch.click();
    await expect(launchSwitch).toHaveAttribute('aria-checked', 'false');
    await expect(hiddenSwitch).toBeDisabled();

    // Result display selection
    const dictationOption = page.getByTestId('result-display-dictation');
    await dictationOption.click();
    await expect(dictationOption).toHaveAttribute('aria-checked', 'true');

    // Switch UI language to English (select on the page, no extra picker window)
    const langSelect = page.getByRole('combobox', { name: '系统语言' });
    await langSelect.selectOption('en');
    await expect(page.locator('h1')).toHaveText('General');
    await expect(page.locator('.settings-nav__label')).toHaveText([
      'General',
      'Hotkeys',
      'Permissions',
      'Services',
      'Diagnostics',
      'About',
    ]);
    await expect(page.getByTestId('result-display-none')).toContainText("Don't show");
    await expect(page.getByTestId('result-display-dictation')).toContainText('Dictation result');
    await expect(page.getByTestId('result-display-translation')).toContainText('Translation result');
    await assertNoHorizontalOverflow(page, 'general:en');

    expect(errors).toEqual([]);
  });

  test('General tab changes the translation language with its select', async ({ page }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=general');
    const select = page.getByTestId('target-language-select');
    await expect(select).toBeVisible();

    const values = await select.locator('option').evaluateAll((options) =>
      options.map((option) => (option as HTMLOptionElement).value),
    );
    const current = await select.inputValue();
    const next = values.find((value) => value !== current);
    expect(next).toBeTruthy();
    await select.selectOption(next as string);
    await expect(select).toHaveValue(next as string);

    // Persists across a reload (mock store keeps settings in localStorage)
    await page.reload();
    await expect(page.getByTestId('target-language-select')).toHaveValue(next as string);

    expect(errors).toEqual([]);
  });

  test('Shortcuts tab supports browser mock live capture, conflict detection, add and remove', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=shortcuts');
    const shortcutsPage = page.getByTestId('settings-tab-shortcuts');
    await expect(shortcutsPage).toBeVisible();

    // One card with a plain-text hint and two hotkey rows; no reset button
    await expect(shortcutsPage.locator('.settings-card')).toHaveCount(1);
    await expect(shortcutsPage.locator('p.settings-shortcut-hint')).toHaveText(
      '支持键盘快捷键、鼠标中键或侧键。',
    );
    await expect(shortcutsPage.locator('.settings-shortcut-row')).toHaveCount(2);
    await expect(shortcutsPage.locator('.settings-hotkey-add')).toHaveText(['添加另一个', '添加另一个']);
    await expect(page.getByTestId('shortcuts-reset-btn')).toHaveCount(0);

    // Single binding cannot be removed
    await expect(page.getByTestId('shortcut-remove-dictate-0')).toBeDisabled();

    // Add a second binding via keyboard capture (LeftCtrl + K)
    await page.getByTestId('shortcut-add-dictate').click();
    await expect(page.getByTestId('shortcut-capture-dictate-add')).toBeVisible();
    await page.keyboard.down('ControlLeft');
    await page.keyboard.down('KeyK');
    await page.keyboard.up('KeyK');
    await page.keyboard.up('ControlLeft');

    await expect(page.getByTestId('shortcut-slot-dictate-1')).toBeVisible();

    // Try binding translate's hotkey (AltRight + ShiftRight) to dictate slot 1 -> conflict error
    await page
      .getByTestId('shortcut-slot-dictate-1')
      .locator('button.settings-hotkey-keys')
      .click();
    await expect(page.getByTestId('shortcut-capture-dictate-1')).toBeVisible();
    await page.keyboard.down('AltRight');
    await page.keyboard.down('ShiftRight');
    await page.keyboard.up('ShiftRight');
    await page.keyboard.up('AltRight');

    await expect(page.getByTestId('shortcut-error-dictate')).toContainText(
      '“翻译”已经在用这个快捷键，请换一个',
    );

    // Remove the added slot -> back to the single default binding
    await page.getByTestId('shortcut-remove-dictate-1').click();
    await expect(page.getByTestId('shortcut-slot-dictate-1')).toHaveCount(0);
    await expect(page.getByTestId('shortcut-remove-dictate-0')).toBeDisabled();
    await assertNoSaveBar(page);

    expect(errors).toEqual([]);
  });

  test('Permissions tab checks the microphone; the mic test opens in place from the General tab', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=permissions');
    const permissionsPage = page.getByTestId('settings-tab-permissions');
    await expect(permissionsPage).toBeVisible();

    // Single card with the single microphone row; no embedded mic test
    await expect(permissionsPage.locator('.settings-card')).toHaveCount(1);
    await expect(permissionsPage.locator('.settings-permission-row')).toHaveCount(1);
    await expect(page.getByTestId('mic-test-start-btn')).toHaveCount(0);

    // Mock bridge reports a working microphone
    await expect(page.getByTestId('mic-check-result')).toContainText('麦克风可用');
    await expect(page.getByTestId('mic-check-result')).toHaveAttribute('data-state', 'ok');
    await expect(page.getByTestId('mic-granted')).toContainText('已开启');
    // Healthy state: no「打开设置」, only「重新检测」
    await expect(page.getByTestId('open-windows-mic-settings-btn')).toHaveCount(0);
    const recheck = page.getByTestId('mic-recheck-btn');
    await expect(recheck).toHaveText('重新检测');
    await recheck.click();
    await expect(page.getByTestId('mic-check-result')).toContainText('麦克风可用');

    // The mic test is a dialog opened in place from the general page
    await page.getByTestId('settings-nav-general').click();
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();
    await expect(page.getByTestId('mic-test-start-btn')).toHaveCount(0);
    const trigger = page.getByTestId('mic-test-open-btn');
    await expect(trigger).toHaveText('试音');
    await expect(trigger).toHaveClass(/vd-mic-test-trigger/);

    await trigger.click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText('麦克风试音');

    const panel = page.getByTestId('settings-mic-test-panel');
    await expect(panel).toHaveAttribute('data-phase', 'idle');

    await page.getByTestId('mic-test-start-btn').click();
    await expect(page.getByTestId('mic-test-stop-btn')).toBeVisible();
    await expect(page.getByTestId('mic-test-volume-bar')).toBeVisible();
    await expect(panel).toHaveAttribute('data-phase', 'recording');

    // Wait briefly for mock meter ticks, then stop
    await page.waitForTimeout(350);
    await page.getByTestId('mic-test-stop-btn').click();

    await expect(panel).toHaveAttribute('data-phase', 'done');
    await expect(page.getByTestId('mic-test-player')).toBeVisible();

    await page.getByTestId('mic-test-close-btn').click();
    await expect(page.getByRole('dialog')).toHaveCount(0);
    // Still on the General tab
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();

    expect(errors).toEqual([]);
  });

  test('Services tab validates endpoints, persists config, and runs connection tests', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=services');
    await expect(page.getByTestId('settings-tab-services')).toBeVisible();

    // Invalid ASR endpoint is rejected locally
    await page.locator('#asr-url-input').fill('ftp://bad-endpoint');
    await page.getByTestId('services-save-btn').click();
    await expect(page.getByTestId('services-asr-section')).toContainText('wss://');

    // Valid endpoints save and test successfully; the status bar disappears after the save
    await page.locator('#asr-url-input').fill('wss://asr.example.test/stream');
    await page.locator('#llm-baseurl-input').fill('https://llm.example.test/v1');
    await page.getByTestId('services-save-btn').click();
    await assertNoSaveBar(page);

    // Saved values survive a reload (mock store keeps settings in localStorage)
    await page.reload();
    await expect(page.locator('#asr-url-input')).toHaveValue('wss://asr.example.test/stream');
    await expect(page.locator('#llm-baseurl-input')).toHaveValue('https://llm.example.test/v1');

    await page.getByTestId('test-asr-btn').click();
    await expect(page.getByTestId('asr-test-result')).toContainText('120 ms');

    await page.getByTestId('test-llm-btn').click();
    await expect(page.getByTestId('llm-test-result')).toContainText('185 ms');

    expect(errors).toEqual([]);
  });

  test('Diagnostics tab displays metrics/logs and About tab shows product card, links, version and local paths', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=diagnostics');
    await expect(page.getByTestId('settings-tab-diagnostics')).toBeVisible();
    await expect(page.getByTestId('metric-last-connect')).toContainText('142 ms');
    expect(await page.getByTestId('log-entry-row').count()).toBeGreaterThan(0);

    // Export logs
    await page.getByTestId('logs-export-btn').click();
    await expect(page.getByTestId('logs-exported-banner')).toContainText(
      'VoiceDictation-logs.txt',
    );

    // Clear log view
    await page.getByTestId('logs-clear-btn').click();
    await expect(page.getByTestId('log-entry-row')).toHaveCount(0);

    // About tab: product card with icon and name, link card with chevrons
    await page.getByTestId('settings-nav-about').click();
    const aboutPage = page.getByTestId('settings-tab-about');
    await expect(aboutPage).toBeVisible();
    const productCard = page.getByTestId('about-product-card');
    await expect(productCard).toBeVisible();
    await expect(productCard.locator('h2')).toHaveCount(1);
    await expect(productCard.locator('svg').first()).toBeVisible();
    await expect(page.getByTestId('about-version-badge')).toContainText('0.1.0');
    await expect(page.getByTestId('about-data-dir')).toContainText('VoiceDictation');
    await expect(page.getByTestId('about-log-dir')).toContainText('logs');

    const linksCard = page.getByTestId('about-links-card');
    await expect(linksCard.locator('button.settings-about-link svg')).toHaveCount(4);
    await expect(aboutPage.getByTestId('about-privacy-detail')).toHaveCount(0);
    await page.getByTestId('about-privacy-link').click();
    await expect(aboutPage.getByTestId('about-privacy-detail')).toBeVisible();
    await page.getByTestId('about-privacy-link').click();
    await expect(aboutPage.getByTestId('about-privacy-detail')).toHaveCount(0);

    expect(errors).toEqual([]);
  });

  test('Diagnostics tab sends a test system notification via mock bridge and restores button state', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    await page.goto('/?window=settings&tab=diagnostics');
    const card = page.getByTestId('diagnostics-notification-card');
    await expect(card).toBeVisible();
    await expect(card).toContainText('系统通知');
    await expect(card).toContainText(
      '发送一条“系统默认麦克风已切换”系统通知，用来检查通知样式和“打开设置”按钮。',
    );

    const beforeCount = await page.evaluate(() => {
      const raw = window.localStorage.getItem('vd.mock.logs');
      if (!raw) return 0;
      const entries = JSON.parse(raw) as Array<{ target?: string; message?: string }>;
      return entries.filter(
        (entry) =>
          entry.target === 'mock::diagnostics' &&
          entry.message === 'Sent mock microphone switch test notification.',
      ).length;
    });
    expect(beforeCount).toBe(0);

    const button = page.getByTestId('diagnostics-test-notification-btn');
    await expect(button).toBeEnabled();
    await expect(button).toHaveText('发送测试通知');

    await button.click();
    await expect(button).toBeDisabled();

    await expect(button).toBeEnabled();
    await expect(button).toHaveText('发送测试通知');
    await expect(page.getByTestId('diagnostics-notification-result')).toContainText(
      '测试通知已发送',
    );

    const afterCount = await page.evaluate(() => {
      const raw = window.localStorage.getItem('vd.mock.logs');
      if (!raw) return 0;
      const entries = JSON.parse(raw) as Array<{ target?: string; message?: string }>;
      return entries.filter(
        (entry) =>
          entry.target === 'mock::diagnostics' &&
          entry.message === 'Sent mock microphone switch test notification.',
      ).length;
    });
    expect(afterCount).toBe(1);

    await assertNoHorizontalOverflow(page, 'diagnostics:notification');
    expect(errors).toEqual([]);
  });

  test('narrow viewports keep the sidebar usable (640px with labels, 500px icon-only) without overflow', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    if (SCREENSHOT_DIR) {
      mkdirSync(SCREENSHOT_DIR, { recursive: true });
    }

    // 640px: the sidebar shrinks to 132px and keeps its text labels
    await page.setViewportSize({ width: 640, height: 600 });
    await page.goto('/?window=settings&tab=general');
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();

    let sidebarBox = await page.locator('.settings-sidebar').boundingBox();
    expect(sidebarBox, '640px: sidebar box').not.toBeNull();
    expect(sidebarBox?.width).toBeGreaterThanOrEqual(120);
    expect(sidebarBox?.width).toBeLessThanOrEqual(140);
    await expect(page.locator('.settings-nav__label')).toHaveText([
      '常规',
      '快捷键',
      '权限设置',
      '服务配置',
      '诊断',
      '关于',
    ]);
    for (const label of await page.locator('.settings-nav__label').all()) {
      await expect(label).toBeVisible();
    }
    await assertNoHorizontalOverflow(page, 'narrow-640:general');
    if (SCREENSHOT_DIR) {
      await page.screenshot({
        path: join(SCREENSHOT_DIR, 'narrow-640-light-zh-general.png'),
      });
    }

    for (const tab of ALL_TABS) {
      await page.getByTestId(`settings-nav-${tab}`).click();
      await assertCommonPageLayout(page, tab, 'zh');
      await assertNoHorizontalOverflow(page, `narrow-640:${tab}`);
    }

    // 500px: the sidebar collapses to 58px icons; the items stay reachable through their labels
    await page.setViewportSize({ width: 500, height: 600 });
    await page.getByTestId('settings-nav-general').click();
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();

    sidebarBox = await page.locator('.settings-sidebar').boundingBox();
    expect(sidebarBox, '500px: sidebar box').not.toBeNull();
    expect(sidebarBox?.width).toBeGreaterThanOrEqual(50);
    expect(sidebarBox?.width).toBeLessThanOrEqual(66);
    await expect(page.locator('.settings-nav__label').first()).toBeHidden();
    await assertNoHorizontalOverflow(page, 'narrow-500:general');
    if (SCREENSHOT_DIR) {
      await page.screenshot({
        path: join(SCREENSHOT_DIR, 'narrow-500-light-zh-general.png'),
      });
    }

    for (const tab of ALL_TABS) {
      await page.getByTestId(`settings-nav-${tab}`).click();
      await assertCommonPageLayout(page, tab, 'zh');
      await assertNoHorizontalOverflow(page, `narrow-500:${tab}`);
    }

    expect(errors).toEqual([]);
  });

  test('renders all 6 tabs cleanly across light/dark themes and zh/en languages', async ({
    page,
  }) => {
    const errors = attachErrorGuards(page);

    if (SCREENSHOT_DIR) {
      mkdirSync(SCREENSHOT_DIR, { recursive: true });
    }

    const combinations: Array<{ theme: 'light' | 'dark'; lang: 'zh' | 'en' }> = [
      { theme: 'light', lang: 'zh' },
      { theme: 'dark', lang: 'zh' },
      { theme: 'light', lang: 'en' },
      { theme: 'dark', lang: 'en' },
    ];

    await page.goto('/?window=settings&tab=general');
    await expect(page.getByTestId('settings-tab-general')).toBeVisible();

    for (const combo of combinations) {
      // Navigate to general to set theme and language
      await page.getByTestId('settings-nav-general').click();
      await expect(page.getByTestId('settings-tab-general')).toBeVisible();

      await page.getByTestId(`theme-option-${combo.theme}`).click();
      await expect(page.locator('html')).toHaveAttribute('data-theme', combo.theme);

      const langSelect = page.locator('#settings-ui-language');
      await langSelect.selectOption(combo.lang);

      for (const tab of ALL_TABS) {
        await page.getByTestId(`settings-nav-${tab}`).click();

        // Wait briefly for async tab fetches (devices/diagnostics/appInfo) and animations to settle
        await page.waitForTimeout(150);
        await assertCommonPageLayout(page, tab, combo.lang);
        await assertNoHorizontalOverflow(page, `${combo.theme}-${combo.lang}-${tab}`);
        await assertNoBannedBrands(page, `${combo.theme}-${combo.lang}-${tab}`);

        if (SCREENSHOT_DIR) {
          await page.screenshot({
            path: join(SCREENSHOT_DIR, `${combo.theme}-${combo.lang}-${tab}.png`),
          });
        }
      }
    }

    expect(errors).toEqual([]);
  });
});
