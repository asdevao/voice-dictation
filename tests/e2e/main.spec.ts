import { expect, type Download, type Page, test } from '@playwright/test';

/**
 * End-to-end coverage for the main window (`?window=main`).
 *
 * Every test runs against the mock bridge (pure browser preview, no Tauri),
 * which is the only environment where seed data exists by design. Each test
 * runs in all four theme × language variants so that layout regressions and
 * untranslated strings surface in both themes and both languages.
 */

const MAIN_URL = '/?window=main';

type Theme = 'light' | 'dark';
type UiLanguage = 'zh' | 'en';

interface Variant {
  theme: Theme;
  language: UiLanguage;
}

const VARIANTS: readonly Variant[] = [
  { theme: 'light', language: 'zh' },
  { theme: 'dark', language: 'zh' },
  { theme: 'light', language: 'en' },
  { theme: 'dark', language: 'en' },
];

const PAGE_IDS = ['home', 'history', 'usage', 'dictionary'] as const;
type PageId = (typeof PAGE_IDS)[number];

/** Page heading text (h1.vd-pg__title), keyed by UI language. Home has no title, only its intro line. */
const PAGE_HEADINGS: Record<UiLanguage, Record<Exclude<PageId, 'home'>, string>> = {
  zh: { history: '历史', usage: '使用情况', dictionary: '词典' },
  en: { history: 'History', usage: 'Usage', dictionary: 'Dictionary' },
};

const HOME_INTRO: Record<UiLanguage, string> = {
  zh: '马上开口，让键盘歇一歇',
  en: 'to start talking and let your keyboard rest',
};

/** Recording status of an active mode card (`main.home.statusRecording`). */
const STATUS_RECORDING: Record<UiLanguage, string> = { zh: '正在录音', en: 'Recording' };

/** Idle label of the workbench record button (`main.home.recordAction`). */
const RECORD_ACTION: Record<UiLanguage, string> = { zh: '语音输入', en: 'Voice input' };

/** Navigation labels, keyed by UI language (used to assert no forbidden entries). */
const NAV_LABELS: Record<UiLanguage, string[]> = {
  zh: ['首页', '历史', '使用情况', '词典'],
  en: ['Home', 'History', 'Usage', 'Dictionary'],
};

/** Strings the flows assert on, keyed by UI language (must match src/i18n/{zh,en}/main.ts). */
const COPY = {
  zh: {
    continueLocked: '试音后继续',
    continue: '继续',
    sampleText: '我可以帮你自由说话',
    translatePrompt: '这是产品信息',
    hintIdle: /再按一下结束$/,
    hintRecording: /^录音中/,
    skip: '跳过教程',
    cancel: '取消',
    historyEmpty: '还没有会话记录',
    modeTranslate: '翻译内容',
    historyEmptySearch: '没有匹配的历史记录',
    exportSuccess: '已导出 Word 文档',
  },
  en: {
    continueLocked: 'Test the mic to continue',
    continue: 'Continue',
    sampleText: 'I help you speak freely',
    translatePrompt: 'This is product information',
    hintIdle: /tap again to stop$/i,
    hintRecording: /^Recording/i,
    skip: 'Skip the guide',
    cancel: 'Cancel',
    historyEmpty: 'No sessions yet',
    modeTranslate: 'Translation',
    historyEmptySearch: 'No matching history',
    exportSuccess: 'Exported Word document',
  },
} as const;

/** Retention options ordered from the longest to the shortest keeping period. */
const RETENTION_ORDER: readonly string[] = ['forever', '30', '7', '1', 'never'];

async function seedMockSettings(page: Page, variant: Variant, extra: Record<string, unknown> = {}) {
  await page.addInitScript(
    ({ theme, language, extraSettings }) => {
      // Init scripts run again on every navigation; only seed a fresh profile so
      // settings persisted by the app itself survive reloads.
      if (window.localStorage.getItem('vd.mock.settings') !== null) {
        return;
      }
      window.localStorage.setItem(
        'vd.mock.settings',
        JSON.stringify({ theme, uiLanguage: language, onboardingCompleted: true, ...extraSettings }),
      );
    },
    { theme: variant.theme, language: variant.language, extraSettings: extra },
  );
}

function collectErrors(page: Page) {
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

async function gotoMain(page: Page, query = '') {
  await page.goto(`${MAIN_URL}${query}`, { waitUntil: 'networkidle' });
  await expect(page.getByTestId('main-window')).toBeVisible();
}

async function expectNoConsoleErrors(errors: { consoleErrors: string[]; pageErrors: string[] }) {
  expect(errors.consoleErrors).toEqual([]);
  expect(errors.pageErrors).toEqual([]);
}

async function readMockSettings(page: Page): Promise<Record<string, unknown>> {
  return page.evaluate(() => {
    const raw = window.localStorage.getItem('vd.mock.settings');
    return raw ? (JSON.parse(raw) as Record<string, unknown>) : {};
  });
}

/** Opens the main window on the History page and waits for the seeded rows. */
async function openHistory(page: Page) {
  await gotoMain(page, '&page=history');
  await expect(page.getByTestId('page-history')).toBeVisible();
  await expect(page.getByTestId('history-item-mock-hist-1')).toBeVisible();
  await expect(page.getByTestId('history-item-mock-hist-2')).toBeVisible();
}

/**
 * Calls a function of the bridge module the app itself loaded, in the page. The dev server may add
 * a `?t=` query to the module URL after a live reload, so the already loaded URL is reused.
 */
function callBridge<R>(page: Page, name: string, ...args: unknown[]): Promise<R> {
  return (
    page.evaluate(
      async ({ fn, fnArgs }) => {
        const scriptUrl = performance
          .getEntriesByType('resource')
          .map((item) => item.name)
          .find((url) => /\/src\/bridge\/index\.ts(\?|$)/.test(url));
        const mod = (await import(scriptUrl || '/src/bridge/index.ts')) as Record<
          string,
          (...a: unknown[]) => unknown
        >;
        return mod[fn](...fnArgs);
      },
      { fn: name, fnArgs: args },
    ) as Promise<R>
  );
}

/** Starts a session the way the global hotkey does; the Home workbench then opens by itself. */
async function startFromHotkey(page: Page, mode: 'dictate' | 'translate') {
  await callBridge(page, 'startDictation', { mode, source: 'hotkey' });
}

/**
 * Runs the microphone test of onboarding step 1 until a voice was heard, which is
 * what unlocks the "Continue" button. Stopping the mock test reports a voice, as a
 * real short test would.
 */
async function passMicTest(page: Page): Promise<void> {
  await page.getByTestId('mic-test-start-btn').click();
  await page.getByTestId('mic-test-stop-btn').click();
  await expect(page.getByTestId('onboarding-next-btn')).toBeEnabled();
}

/**
 * Verifies that the onboarding pagination dots and action buttons are completely
 * inside the visible stage card and viewport, and not overlapped by the step body.
 */
async function expectOnboardingDotsWithinStage(page: Page): Promise<void> {
  const stage = page.locator('.vd-onboarding__stage');
  const body = page.locator('.vd-onboarding__body');
  const dots = page.locator('.vd-onboarding__dots');
  const actions = page.locator('.vd-onboarding__actions');

  await expect(stage).toBeVisible();
  await expect(dots).toBeVisible();
  await expect(actions).toBeVisible();

  const viewport = page.viewportSize();
  expect(viewport).not.toBeNull();
  const stageBox = await stage.boundingBox();
  const bodyBox = await body.boundingBox();
  const dotsBox = await dots.boundingBox();
  const actionsBox = await actions.boundingBox();

  expect(stageBox).not.toBeNull();
  expect(bodyBox).not.toBeNull();
  expect(dotsBox).not.toBeNull();
  expect(actionsBox).not.toBeNull();

  if (!viewport || !stageBox || !bodyBox || !dotsBox || !actionsBox) {
    return;
  }

  expect(dotsBox.width).toBeGreaterThan(0);
  expect(dotsBox.height).toBeGreaterThan(0);

  // Dots container fully inside stage box and viewport.
  expect(dotsBox.x).toBeGreaterThanOrEqual(stageBox.x);
  expect(dotsBox.y).toBeGreaterThanOrEqual(stageBox.y);
  expect(dotsBox.x + dotsBox.width).toBeLessThanOrEqual(stageBox.x + stageBox.width);
  expect(dotsBox.y + dotsBox.height).toBeLessThanOrEqual(stageBox.y + stageBox.height);
  expect(dotsBox.y).toBeGreaterThanOrEqual(0);
  expect(dotsBox.y + dotsBox.height).toBeLessThanOrEqual(viewport.height);

  // Dots sit below the scrollable step body and above the bottom actions.
  expect(dotsBox.y).toBeGreaterThanOrEqual(bodyBox.y + bodyBox.height - 0.5);
  expect(dotsBox.y + dotsBox.height).toBeLessThanOrEqual(actionsBox.y + 0.5);

  // Action buttons also stay completely inside the stage box.
  expect(actionsBox.y + actionsBox.height).toBeLessThanOrEqual(stageBox.y + stageBox.height);
}

for (const variant of VARIANTS) {
  const tag = `${variant.theme}-${variant.language}`;
  const copy = COPY[variant.language];

  test(`main shell renders every page in ${tag} without console errors`, async ({ page }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await gotoMain(page);

    // Frameless custom title bar with exactly one h1 (accessibility anchor).
    const root = page.locator('main[data-window="main"]');
    await expect(root.locator('h1')).toHaveCount(1);
    await expect(root.locator('h1')).toHaveText(variant.language === 'zh' ? '语音听写' : 'VoiceDictation');
    // The brand line under the logo carries the product name (the sidebar has no separate title).
    await expect(page.locator('.vd-main-brand__name')).toHaveText(
      variant.language === 'zh' ? '语音听写' : 'VoiceDictation',
    );
    // The seeded theme reaches the document root.
    await expect(page.locator('html')).toHaveAttribute('data-theme', variant.theme);

    const navLabels = await page.locator('.vd-main-nav__label').allTextContents();
    expect(navLabels).toEqual(NAV_LABELS[variant.language]);

    // Brand-free shell: no login / account / membership / mobile-download entries.
    const sidebarText = await page.locator('.vd-main-sidebar').innerText();
    const forbidden =
      variant.language === 'zh'
        ? ['登录', '登陆', '账号', '会员', 'VIP', '手机版', '下载', '桌面宠物', '网易', '有道', '叭哥']
        : ['Login', 'Sign in', 'Account', 'Member', 'VIP', 'Download', 'Pet', 'Youdao', 'NetEase', 'Bage'];
    for (const word of forbidden) {
      expect(sidebarText, `sidebar must not contain "${word}"`).not.toContain(word);
    }

    // Quick settings entry exists and does not break the window.
    await expect(page.getByTestId('sidebar-settings-btn')).toBeVisible();

    // The weekly summary widget navigates to the Usage page.
    await page.getByTestId('sidebar-weekly-card').click();
    await expect(page.getByTestId('page-usage')).toBeVisible();

    for (const pageId of PAGE_IDS) {
      await page.getByTestId(`nav-${pageId}`).click();
      await expect(page.getByTestId(`page-${pageId}`)).toBeVisible();
      await expect(page.getByTestId(`nav-${pageId}`)).toHaveAttribute('aria-current', 'page');

      // Only the active page is mounted.
      for (const other of PAGE_IDS) {
        if (other !== pageId) {
          await expect(page.getByTestId(`page-${other}`)).toHaveCount(0);
        }
      }

      if (pageId === 'home') {
        // The home page has no title of its own: an intro line and the two mode cards.
        await expect(page.locator('.vd-home-intro__title')).toContainText(HOME_INTRO[variant.language]);
        await expect(page.getByTestId('home-start-dictate-btn')).toBeVisible();
        await expect(page.getByTestId('home-start-translate-btn')).toBeVisible();
        await expect(
          page.getByTestId('home-start-dictate-btn').locator('.vd-keycap-group'),
        ).toBeVisible();
      } else {
        // History, Usage and Dictionary start with their page title.
        const heading = page
          .getByTestId(`page-${pageId}`)
          .locator('h1.vd-pg__title, h2.vd-page__heading')
          .first();
        await expect(heading).toHaveText(PAGE_HEADINGS[variant.language][pageId as Exclude<PageId, 'home'>]);
      }
    }

    expectNoConsoleErrors(errors);
  });

  test(`shell follows the saved UI language in ${tag}`, async ({ page }) => {
    const errors = collectErrors(page);
    const other: UiLanguage = variant.language === 'zh' ? 'en' : 'zh';
    // The original has no language switch in its sidebar: the shell follows the saved language.
    await seedMockSettings(page, variant, { uiLanguage: other });
    await gotoMain(page);

    await expect(page.locator('html')).toHaveAttribute('lang', other === 'zh' ? 'zh-CN' : 'en');
    const navLabels = await page.locator('.vd-main-nav__label').allTextContents();
    expect(navLabels).toEqual(NAV_LABELS[other]);
    await expect(page.locator('main[data-window="main"] h1')).toHaveText(
      other === 'zh' ? '语音听写' : 'VoiceDictation',
    );
    await expect(page.locator('.vd-main-brand__name')).toHaveText(other === 'zh' ? '语音听写' : 'VoiceDictation');
    await expect(page.locator('.vd-home-intro__title')).toContainText(HOME_INTRO[other]);

    expectNoConsoleErrors(errors);
  });

  test(`deep links open the requested page and onboarding in ${tag}`, async ({ page }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);

    await gotoMain(page, '&page=dictionary');
    await expect(page.getByTestId('page-dictionary')).toBeVisible();
    await expect(page.getByTestId('nav-dictionary')).toHaveAttribute('aria-current', 'page');

    // "Watch demo" replays the three-step onboarding even after it was completed.
    await page.getByTestId('nav-home').click();
    await page.getByTestId('home-watch-demo-btn').click();
    await expect(page.getByTestId('onboarding-overlay')).toBeVisible();
    await expect(page.getByTestId('onboarding-step-1')).toBeVisible();

    // Step 1 is the microphone test: the main button is locked until a voice was heard,
    // and the skip button only exists from step 2 onwards.
    await expect(page.getByTestId('onboarding-next-btn')).toBeDisabled();
    await expect(page.getByTestId('onboarding-next-btn')).toHaveText(copy.continueLocked);
    await expect(page.getByTestId('onboarding-skip-btn')).toHaveCount(0);
    await passMicTest(page);
    await expect(page.getByTestId('onboarding-next-btn')).toHaveText(copy.continue);
    await page.getByTestId('onboarding-next-btn').click();
    await expect(page.getByTestId('onboarding-step-2')).toBeVisible();

    // Skip closes the overlay and keeps the onboarding flag untouched.
    await expect(page.getByTestId('onboarding-skip-btn')).toHaveText(copy.skip);
    await page.getByTestId('onboarding-skip-btn').click();
    await expect(page.getByTestId('onboarding-overlay')).toBeHidden();
    await expect(page.getByTestId('page-home')).toBeVisible();
    expect(await readMockSettings(page)).toMatchObject({ onboardingCompleted: true });

    // ?onboarding=1 forces the overlay open.
    await gotoMain(page, '&page=usage&onboarding=1');
    await expect(page.getByTestId('page-usage')).toBeVisible();
    await expect(page.getByTestId('onboarding-overlay')).toBeVisible();
    await passMicTest(page);
    await page.getByTestId('onboarding-next-btn').click();
    await page.getByTestId('onboarding-skip-btn').click();
    await expect(page.getByTestId('onboarding-overlay')).toBeHidden();

    expectNoConsoleErrors(errors);
  });

  test(`first-run onboarding completes microphone check and live practice in ${tag}`, async ({
    page,
  }) => {
    const errors = collectErrors(page);
    await page.setViewportSize({ width: 1040, height: 720 });
    await seedMockSettings(page, variant, { onboardingCompleted: false });
    await gotoMain(page);

    // First run: the overlay opens on top of the Home page, on the microphone test.
    await expect(page.getByTestId('onboarding-overlay')).toBeVisible();
    await expect(page.getByTestId('onboarding-step-1')).toBeVisible();
    await expect(page.getByTestId('onboarding-step-2')).toBeHidden();
    await expect(page.getByTestId('onboarding-step-3')).toBeHidden();
    await expectOnboardingDotsWithinStage(page);

    // Step 1 — microphone test: the main button stays locked until a voice was heard.
    const nextButton = page.getByTestId('onboarding-next-btn');
    await expect(nextButton).toBeDisabled();
    await expect(nextButton).toHaveText(copy.continueLocked);
    await expect(page.getByTestId('onboarding-skip-btn')).toHaveCount(0);
    await passMicTest(page);
    await expect(nextButton).toHaveText(copy.continue);
    await expectOnboardingDotsWithinStage(page);
    await nextButton.click();

    // Step 2 — dictate practice with the real shortcut. The card shows the sample
    // sentence, the keycap is the practice button and the hint names the tap-tap rule.
    await expect(page.getByTestId('onboarding-step-2')).toBeVisible();
    await expectOnboardingDotsWithinStage(page);
    const dictateButton = page.getByTestId('onboarding-dictate-btn');
    const dictateKeycap = dictateButton.locator('[data-pressed]');
    const dictateOutput = page.getByTestId('onboarding-dictate-output');
    await expect(dictateOutput).toContainText(copy.sampleText);
    await expect(page.getByTestId('onboarding-hint')).toHaveText(copy.hintIdle);
    await expect(dictateKeycap).toHaveAttribute('data-pressed', 'false');
    await dictateButton.click();
    // Recording: the keycap is pressed, the hint changes and live text replaces the sample.
    await expect(dictateKeycap).toHaveAttribute('data-pressed', 'true');
    await expect(page.getByTestId('onboarding-hint')).toHaveText(copy.hintRecording);
    await expect(dictateOutput).not.toContainText(copy.sampleText);
    await dictateButton.click();
    // Processing keeps the keycap pressed; done releases it and keeps the result in the card.
    await expect(dictateKeycap).toHaveAttribute('data-pressed', 'false');
    await expect(page.getByTestId('onboarding-hint')).toHaveText(copy.hintIdle);
    await expect(dictateOutput).not.toContainText(copy.sampleText);
    await nextButton.click();

    // Step 3 — translate practice follows the same loop and ends with the result card.
    await expect(page.getByTestId('onboarding-step-3')).toBeVisible();
    await expectOnboardingDotsWithinStage(page);
    const translateButton = page.getByTestId('onboarding-translate-btn');
    const translateKeycap = translateButton.locator('[data-pressed]');
    const step3 = page.getByTestId('onboarding-step-3');
    // Before any practice the card shows the sample sentence of the original guide.
    await expect(step3).toContainText(copy.translatePrompt);
    await expect(translateKeycap).toHaveAttribute('data-pressed', 'false');
    await translateButton.click();
    // Recording: the result card takes the place of the prompt.
    await expect(translateKeycap).toHaveAttribute('data-pressed', 'true');
    await expect(step3).not.toContainText(copy.translatePrompt);
    await translateButton.click();
    // Done: the card shows the source text and the translation.
    await expect(translateKeycap).toHaveAttribute('data-pressed', 'false');
    await expect(page.getByTestId('onboarding-translate-output')).toBeVisible();
    await expect(step3).not.toContainText(copy.translatePrompt);
    await expectOnboardingDotsWithinStage(page);
    await expect(page.getByTestId('onboarding-finish-btn')).toBeEnabled();

    // Finish persists the flag and closes the overlay onto the Home page.
    await page.getByTestId('onboarding-finish-btn').click();
    await expect(page.getByTestId('onboarding-overlay')).toBeHidden();
    await expect(page.getByTestId('page-home')).toBeVisible();
    expect(await readMockSettings(page)).toMatchObject({ onboardingCompleted: true });

    // A reload no longer shows the onboarding.
    await page.reload({ waitUntil: 'networkidle' });
    await expect(page.getByTestId('page-home')).toBeVisible();
    await expect(page.getByTestId('onboarding-overlay')).toBeHidden();

    expectNoConsoleErrors(errors);
  });

  test(`home mode cards start and stop a session and the workbench sends context in ${tag}`, async ({
    page,
  }) => {
    test.setTimeout(90_000);
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await gotoMain(page);

    // Each mode card is one button that shows its hotkey as keycaps inside the card.
    const dictateCard = page.getByTestId('home-start-dictate-btn');
    const translateCard = page.getByTestId('home-start-translate-btn');
    await expect(dictateCard).toHaveClass(/vd-mode-card--dictate/);
    await expect(translateCard).toHaveClass(/vd-mode-card--translate/);
    await expect(dictateCard.locator('.vd-keycap-group')).toBeVisible();
    await expect(dictateCard.locator('kbd.vd-keycap__pill').first()).toBeVisible();
    await expect(translateCard.locator('.vd-keycap-group')).toBeVisible();
    // The old bottom shortcut links are gone: the card itself is the control.
    await expect(page.getByTestId('home-dictate-shortcut-link')).toHaveCount(0);
    await expect(page.getByTestId('home-translate-shortcut-link')).toHaveCount(0);
    // The workbench is closed until a session needs it.
    await expect(page.getByTestId('home-workbench')).toHaveCount(0);

    // One tap of the hotkey starts: the card turns active and reports the recording status.
    await dictateCard.click();
    await expect(dictateCard).toHaveClass(/is-active/);
    await expect(page.getByTestId('home-dictation-status')).toContainText(STATUS_RECORDING[variant.language], {
      timeout: 5_000,
    });
    // While dictating, the translate card cannot start a second session.
    await expect(translateCard).toBeDisabled();
    // A session started from a card keeps the workbench closed (the original collapses it then).
    await expect(page.getByTestId('home-workbench')).toHaveCount(0);

    // The second tap ends the session and the card returns to its idle state.
    await dictateCard.click();
    await expect(dictateCard).not.toHaveClass(/is-active/, { timeout: 8_000 });
    await expect(page.getByTestId('home-dictation-status')).toHaveCount(0);
    await expect(translateCard).toBeEnabled();

    // The finished session appears in today's records.
    const todayList = page.getByTestId('home-today-list');
    await expect(todayList.locator('[data-testid^="today-record-"]').first()).toBeVisible();

    // A session started by the hotkey opens the workbench with the target language and context input.
    await startFromHotkey(page, 'translate');
    const workbench = page.getByTestId('home-workbench');
    await expect(workbench).toBeVisible({ timeout: 5_000 });
    await expect(page.getByTestId('home-change-language-btn')).toBeVisible();
    await expect(page.getByTestId('home-context-input')).toBeVisible();
    await expect(page.getByTestId('home-dictation-status')).toContainText(STATUS_RECORDING[variant.language], {
      timeout: 5_000,
    });
    await expect(translateCard).toHaveClass(/is-active/);

    // Stop from the workbench: it stays open so the context can be edited for the next session.
    const recordBtn = page.getByTestId('home-workbench-record');
    await recordBtn.click();
    await expect(recordBtn).toContainText(RECORD_ACTION[variant.language], { timeout: 8_000 });
    await expect(workbench).toBeVisible();
    await expect(page.getByTestId('home-latest-output')).toHaveText(/.{6,}/);
    await expect(page.getByTestId('home-copy-latest-btn')).toBeVisible();

    // Optional context travels with the next start command: the record keeps it.
    const context = 'Quarterly roadmap review';
    await page.getByTestId('home-context-input').fill(context);
    await recordBtn.click();
    await expect(page.getByTestId('home-dictation-status')).toContainText(STATUS_RECORDING[variant.language], {
      timeout: 5_000,
    });
    await recordBtn.click();
    await expect(recordBtn).toContainText(RECORD_ACTION[variant.language], { timeout: 8_000 });
    const newest = await callBridge<{ items: Array<{ contextText: string | null }> }>(page, 'listHistory', {
      mode: 'all',
      query: '',
      cursor: null,
      limit: 1,
    });
    expect(newest.items[0]?.contextText).toBe(context);

    expectNoConsoleErrors(errors);
  });

  test(`history page filters, searches, opens details and manages retention in ${tag}`, async ({
    page,
  }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await openHistory(page);
    await expect(page.locator('h1.vd-pg__title')).toHaveText(PAGE_HEADINGS[variant.language].history);

    // Mode filter tabs narrow the timeline.
    await page.getByTestId('history-filter-translate').click();
    await expect(page.getByTestId('history-item-mock-hist-2')).toBeVisible();
    await expect(page.getByTestId('history-item-mock-hist-1')).toHaveCount(0);
    await page.getByTestId('history-filter-all').click();
    await expect(page.getByTestId('history-item-mock-hist-1')).toBeVisible();

    // The search box is collapsed behind its icon until the icon is clicked.
    await expect(page.getByTestId('history-search-input')).toHaveCount(0);
    await page.getByTestId('history-search-btn').click();
    const search = page.getByTestId('history-search-input');

    // Debounced search: no match → dedicated empty state; clearing restores the rows.
    await search.fill('zzzz-no-such-record');
    await expect(page.getByTestId('history-timeline')).toContainText(copy.historyEmptySearch);
    await search.fill('');
    await expect(page.getByTestId('history-item-mock-hist-1')).toBeVisible();

    // Clicking a row opens the record page (a full page, not a side panel).
    await page.getByTestId('history-open-mock-hist-2').click();
    const detail = page.getByTestId('page-history');
    await expect(detail).toHaveAttribute('data-history-detail', 'true');
    await expect(page.locator('#history-detail-title')).toContainText(copy.modeTranslate);
    const detailBody = page.getByTestId('history-detail-body');
    await expect(detailBody).toContainText('请确认录音条在浅色和深色主题下都保持清晰可读。');
    await expect(detailBody).toContainText(
      'Please confirm that the recorder bar remains clear and readable in both light and dark themes.',
    );
    await expect(page.getByTestId('history-detail-copy')).toBeVisible();
    await page.getByTestId('history-detail-close').click();
    await expect(detail).not.toHaveAttribute('data-history-detail', 'true');
    await expect(page.locator('h1.vd-pg__title')).toHaveText(PAGE_HEADINGS[variant.language].history);

    // Retention: choosing a shorter period asks for confirmation first.
    const retention = page.locator('.vd-history-retention-select select');
    const current = await retention.inputValue();
    const currentIdx = RETENTION_ORDER.indexOf(current);
    expect(currentIdx, `unknown retention value "${current}"`).toBeGreaterThanOrEqual(0);
    if (currentIdx < RETENTION_ORDER.length - 1) {
      const shorter: string = RETENTION_ORDER[currentIdx + 1] ?? 'never';
      await retention.selectOption(shorter);
      await expect(page.getByTestId('retention-confirm-btn')).toBeVisible();
      // Cancelling keeps the previous period.
      await page.getByRole('dialog').getByRole('button', { name: copy.cancel, exact: true }).click();
      await expect(page.getByTestId('retention-confirm-btn')).toBeHidden();
      await expect(retention).toHaveValue(current);

      await retention.selectOption(shorter);
      await page.getByTestId('retention-confirm-btn').click();
      await expect(page.getByTestId('retention-confirm-btn')).toBeHidden();
      await expect(retention).toHaveValue(shorter);

      // Restoring a longer period applies directly without a dialog.
      await retention.selectOption(RETENTION_ORDER[0]);
      await expect(page.getByTestId('retention-confirm-btn')).toBeHidden();
      await expect(retention).toHaveValue(RETENTION_ORDER[0]);
    }

    expectNoConsoleErrors(errors);
  });

  test(`history batch mode exports, deletes and clears records in ${tag}`, async ({ page }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await openHistory(page);
    await expect(page.locator('h1.vd-pg__title')).toHaveText(PAGE_HEADINGS[variant.language].history);

    // Batch selection and clear history live in the page-level "more" menu.
    await page.getByTestId('history-more-btn').click();
    await page.getByTestId('history-batch-toggle').click();
    await expect(page.getByTestId('history-batch-bar')).toBeVisible();
    await expect(page.getByTestId('history-export-docx-btn')).toBeDisabled();

    await page.getByTestId('history-checkbox-mock-hist-1').check();
    await expect(page.getByTestId('history-export-docx-btn')).toBeEnabled();

    // Export to Word reports the returned path.
    await page.getByTestId('history-export-docx-btn').click();
    await expect(page.getByTestId('main-feedback-toast')).toContainText(copy.exportSuccess);
    await expect(page.getByTestId('main-feedback-toast')).toContainText('VoiceDictation-history.docx');

    // Select all visible, then delete only one record through the confirmation dialog.
    await page.getByTestId('history-select-all').check();
    await expect(page.getByTestId('history-checkbox-mock-hist-2')).toBeChecked();
    await page.getByTestId('history-checkbox-mock-hist-2').uncheck();
    await page.getByTestId('history-checkbox-mock-hist-3').uncheck();
    await page.getByTestId('history-batch-delete-btn').click();
    await expect(page.getByTestId('history-delete-confirm-btn')).toBeVisible();
    await page.getByTestId('history-delete-confirm-btn').click();
    await expect(page.getByTestId('history-item-mock-hist-1')).toHaveCount(0);
    await expect(page.getByTestId('history-item-mock-hist-2')).toBeVisible();

    // Deleting the selection ends batch mode.
    await expect(page.getByTestId('history-batch-bar')).toBeHidden();

    // Clear history asks for confirmation and empties the timeline.
    await page.getByTestId('history-more-btn').click();
    await page.getByTestId('history-clear-btn').click();
    await expect(page.getByTestId('history-clear-confirm-btn')).toBeVisible();
    await page.getByTestId('history-clear-confirm-btn').click();
    await expect(page.getByTestId('history-clear-confirm-btn')).toBeHidden();
    await expect(page.getByTestId('history-timeline')).toContainText(copy.historyEmpty);
    await page.getByTestId('history-more-btn').click();
    await expect(page.getByTestId('history-clear-btn')).toBeDisabled();

    expectNoConsoleErrors(errors);
  });

  test(`history rows reveal hover actions and a per-row menu in ${tag}`, async ({ page }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await openHistory(page);

    // Hovering a row reveals its selection checkbox, the copy button and the "more" button
    // (they are kept in the DOM with opacity 0 and become opaque on hover).
    const failedRow = page.getByTestId('history-item-mock-hist-3');
    const failedActions = page.getByTestId('history-copy-mock-hist-3').locator('xpath=..');
    await expect(page.getByTestId('history-checkbox-mock-hist-3')).toHaveCSS('opacity', '0');
    await expect(failedActions).toHaveCSS('opacity', '0');
    await failedRow.hover();
    await expect(page.getByTestId('history-checkbox-mock-hist-3')).toHaveCSS('opacity', '1');
    await expect(failedActions).toHaveCSS('opacity', '1');
    await page.getByTestId('history-more-mock-hist-3').click();
    await expect(page.getByTestId('history-retry-mock-hist-3')).toBeVisible();
    await expect(page.getByTestId('history-delete-mock-hist-3')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('history-retry-mock-hist-3')).toHaveCount(0);

    // Checking the hover checkbox of a row starts batch selection with that row selected.
    await page.getByTestId('history-item-mock-hist-1').hover();
    await page.getByTestId('history-checkbox-mock-hist-1').click();
    await expect(page.getByTestId('history-batch-bar')).toBeVisible();
    await expect(page.getByTestId('history-checkbox-mock-hist-1')).toBeChecked();
    await expect(page.getByTestId('history-export-docx-btn')).toBeEnabled();
    await page.getByTestId('history-batch-cancel').click();
    await expect(page.getByTestId('history-batch-bar')).toBeHidden();

    expectNoConsoleErrors(errors);
  });

  test(`usage page filters, navigates the heatmap and shares a card in ${tag}`, async ({ page }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await gotoMain(page, '&page=usage');
    await expect(page.locator('h1.vd-pg__title')).toHaveText(PAGE_HEADINGS[variant.language].usage);
    await expect(page.locator('html')).toHaveAttribute('lang', variant.language === 'zh' ? 'zh-CN' : 'en');

    await expect(page.getByTestId('usage-weekly-card')).toBeVisible();
    for (const metric of ['duration', 'boost', 'sessions', 'speed', 'chars', 'longestStreak']) {
      await expect(page.getByTestId(`usage-metric-${metric}`)).toBeVisible();
    }

    // Mode filter drives the dashboard.
    await page.getByTestId('usage-filter-translate').click();
    await expect(page.getByTestId('usage-filter-translate')).toHaveAttribute('aria-selected', 'true');
    await page.getByTestId('usage-filter-all').click();

    // 4-month heatmap navigation.
    const monthLabel = page.getByTestId('heatmap-month-label');
    // Text is read as one line: `toHaveText` compares with whitespace normalised.
    const firstMonths = (await monthLabel.allTextContents()).join('|');
    await page.getByTestId('heatmap-prev-month').click();
    await expect(monthLabel).not.toHaveText(firstMonths);
    await page.getByTestId('heatmap-next-month').click();
    await expect(monthLabel).toHaveText(firstMonths);
    await expect(
      page.getByTestId('usage-heatmap-grid').locator('.vd-usage-heat__cell:not(.is-blank)').first(),
    ).toBeVisible();

    // Share card overlay: 4-style carousel, PNG download, close.
    await page.getByTestId('usage-share-btn').click();
    const preview = page.getByTestId('share-card-preview');
    await expect(preview).toBeVisible();
    await expect(preview).toHaveAttribute('data-style', 'speed');
    await page.getByTestId('share-card-next').click();
    await expect(preview).toHaveAttribute('data-style', 'streak');
    await page.getByTestId('share-card-dot-2').click();
    await expect(preview).toHaveAttribute('data-style', 'companion');

    const downloadPromise = page.waitForEvent('download');
    await page.getByTestId('share-card-download-btn').click();
    const download: Download = await downloadPromise;
    expect(download.suggestedFilename()).toBe('voicedictation-usage-companion.png');
    await page.keyboard.press('Escape');
    await expect(preview).toBeHidden();

    expectNoConsoleErrors(errors);
  });

  test(`dictionary page filters, searches, edits, deletes and imports hot words in ${tag}`, async ({ page }) => {
    const errors = collectErrors(page);
    await seedMockSettings(page, variant);
    await gotoMain(page, '&page=dictionary');
    await expect(page.locator('h1.vd-pg__title')).toHaveText(
      PAGE_HEADINGS[variant.language].dictionary,
    );
    const wordList = page.getByTestId('dictionary-word-list');
    await expect(wordList).toBeVisible();
    await expect(page.getByTestId('dictionary-word-mock-hw-2')).toContainText('TypeScript');

    // Entries are cards without a source badge. Edit and delete appear when the card is hovered.
    await expect(wordList.locator('[data-testid="dictionary-source-badge"]')).toHaveCount(0);
    const firstCard = page.getByTestId('dictionary-word-mock-hw-1');
    const firstActions = firstCard.locator('.vd-dict__actions');
    await expect(firstActions).toHaveCSS('width', '0px');
    await firstCard.hover();
    await expect(firstActions).toHaveCSS('width', '52px');
    await page.mouse.move(20, 400);

    // The info bubble next to the title is closed until the button is used; Escape closes it.
    const infoBubble = page.getByTestId('dictionary-info-popover');
    await expect(infoBubble).toHaveCSS('opacity', '0');
    await page.getByTestId('dictionary-info-btn').click();
    await expect(page.getByTestId('dictionary-info')).toHaveClass(/is-open/);
    await expect(infoBubble).toHaveCSS('opacity', '1');
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('dictionary-info')).not.toHaveClass(/is-open/);

    // Source filter: manual also lists imported words, auto lists automatic words only.
    await page.getByTestId('dictionary-filter-manual').click();
    await expect(page.getByTestId('dictionary-word-mock-hw-1')).toBeVisible();
    await expect(page.getByTestId('dictionary-word-mock-hw-3')).toHaveCount(0);
    await page.getByTestId('dictionary-filter-auto').click();
    await expect(page.getByTestId('dictionary-word-mock-hw-3')).toBeVisible();
    await expect(page.getByTestId('dictionary-word-mock-hw-1')).toHaveCount(0);
    await page.getByTestId('dictionary-filter-all').click();
    await expect(page.getByTestId('dictionary-word-mock-hw-1')).toBeVisible();

    // Search: the box folds out from the magnifier, the match is coloured, the cross clears it.
    await expect(page.getByTestId('dictionary-search-input')).toHaveCount(0);
    await page.getByTestId('dictionary-search-btn').click();
    const searchInput = page.getByTestId('dictionary-search-input');
    await searchInput.fill('Type');
    await expect(page.getByTestId('dictionary-word-mock-hw-2')).toBeVisible();
    await expect(page.getByTestId('dictionary-word-mock-hw-2').locator('mark')).toHaveText('Type');
    await expect(page.getByTestId('dictionary-word-mock-hw-1')).toHaveCount(0);
    await page.getByTestId('dictionary-search-clear').click();
    await expect(page.getByTestId('dictionary-word-mock-hw-1')).toBeVisible();
    await expect(page.getByTestId('dictionary-word-mock-hw-2').locator('mark')).toHaveCount(0);

    // Add a hot word: Enter turns the line into a token, the dialog button submits the list.
    await page.getByTestId('dictionary-add-btn').click();
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    await page.getByTestId('dictionary-add-input').fill('声学模型');
    await page.getByTestId('dictionary-add-input').press('Enter');
    await expect(dialog).toContainText('1 / 100');
    await page.getByTestId('dictionary-add-submit').click();
    await expect(dialog).toBeHidden();
    const addedCard = wordList.locator('[role="listitem"]', { hasText: '声学模型' });
    await expect(addedCard).toBeVisible();

    // Edit in the dialog.
    await addedCard.hover();
    await addedCard.locator('[data-testid^="dictionary-edit-"]').click();
    const editInput = page.getByTestId('dictionary-edit-input');
    await expect(editInput).toHaveValue('声学模型');
    await editInput.fill('声学模型V2');
    await page.getByTestId('dictionary-edit-save').click();
    await expect(dialog).toBeHidden();
    const editedCard = wordList.locator('[role="listitem"]', { hasText: '声学模型V2' });
    await expect(editedCard).toBeVisible();

    // Single delete with confirmation.
    await editedCard.hover();
    await editedCard.locator('[data-testid^="dictionary-delete-"]').click();
    await expect(page.getByTestId('dictionary-delete-confirm')).toBeVisible();
    await page.getByTestId('dictionary-delete-confirm').click();
    await expect(
      wordList.locator('[role="listitem"]', { hasText: '声学模型V2' }),
    ).toHaveCount(0);

    // Batch delete starts from the three-dot menu and ends after the confirmation.
    await page.getByTestId('dictionary-more-btn').click();
    await expect(page.getByTestId('dictionary-more-menu')).toBeVisible();
    await page.getByTestId('dictionary-batch-toggle').click();
    const batchBar = page.getByTestId('dictionary-batch-bar');
    await expect(batchBar).toBeVisible();
    await expect(page.getByTestId('dictionary-edit-mock-hw-1')).toHaveCount(0);
    await page.getByTestId('dictionary-checkbox-mock-hw-2').click();
    await expect(page.getByTestId('dictionary-checkbox-mock-hw-2')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    await page.getByTestId('dictionary-batch-delete-btn').click();
    await expect(page.getByTestId('dictionary-delete-confirm')).toBeVisible();
    await page.getByTestId('dictionary-delete-confirm').click();
    await expect(page.getByTestId('dictionary-word-mock-hw-2')).toHaveCount(0);
    await expect(batchBar).toBeHidden();

    // TXT import: menu, drop zone, summary with the count of added words.
    await page.getByTestId('dictionary-more-btn').click();
    await page.getByTestId('dictionary-import-btn').click();
    const pickZone = page.getByTestId('dictionary-import-pick');
    await expect(pickZone).toBeVisible();
    await pickZone.click();
    const summary = page.getByTestId('dictionary-import-summary');
    await expect(summary).toBeVisible();
    await page.getByTestId('dictionary-import-close').click();
    await expect(summary).toBeHidden();
    await expect(wordList).toContainText('WebView2');
    // The imported word is a card like the others, without a badge.
    await expect(
      wordList.locator('[role="listitem"]', { hasText: 'WebView2' }).locator('.vd-badge'),
    ).toHaveCount(0);

    expectNoConsoleErrors(errors);
  });
}
