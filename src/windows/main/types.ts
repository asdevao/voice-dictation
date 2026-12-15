import { findLanguageByCode } from '../../i18n/languages';
import type { I18nKey, I18nParams } from '../../i18n';
import type { HistoryRetention, HeatmapDay, MainPage, UiLanguageSetting } from '../../types/ipc';

export type { MainPage };

export type TranslateFn = (key: I18nKey, params?: I18nParams) => string;

export type NotifyTone = 'success' | 'info' | 'error';

export interface FeedbackBannerMessage {
  id: number;
  tone: NotifyTone;
  text: string;
}

export type NotifyFn = (tone: NotifyTone, text: string) => void;

export interface InitialMainRoute {
  page: MainPage;
  forceOnboarding: boolean;
}

const VALID_PAGES: readonly MainPage[] = ['home', 'history', 'usage', 'dictionary'];

export function parseInitialMainRoute(): InitialMainRoute {
  if (typeof window === 'undefined') {
    return { page: 'home', forceOnboarding: false };
  }
  const params = new URLSearchParams(window.location.search);
  const rawPage = params.get('page');
  const page: MainPage =
    rawPage && VALID_PAGES.includes(rawPage as MainPage) ? (rawPage as MainPage) : 'home';
  const onboardingParam = params.get('onboarding');
  const forceOnboarding = onboardingParam === '1' || onboardingParam === 'true';
  return { page, forceOnboarding };
}

export const RETENTION_ORDER: readonly HistoryRetention[] = ['forever', '30', '7', '1', 'never'];

/** True when moving from `current` to `next` keeps fewer records (or stops saving). */
export function isShorteningRetention(
  current: HistoryRetention,
  next: HistoryRetention,
): boolean {
  const currentIdx = RETENTION_ORDER.indexOf(current);
  const nextIdx = RETENTION_ORDER.indexOf(next);
  if (currentIdx === -1 || nextIdx === -1) {
    return false;
  }
  return nextIdx > currentIdx;
}

export function getRetentionLabelKey(value: HistoryRetention): I18nKey {
  switch (value) {
    case 'forever':
      return 'main.history.retentionForever';
    case '30':
      return 'main.history.retention30';
    case '7':
      return 'main.history.retention7';
    case '1':
      return 'main.history.retention1';
    case 'never':
      return 'main.history.retentionNever';
  }
}

export function formatLocalDateKey(timestamp: number): string {
  const date = new Date(timestamp);
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

export function isSameLocalDay(timestamp: number, now: Date = new Date()): boolean {
  const d = new Date(timestamp);
  return (
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate()
  );
}

export function getDateGroupLabel(
  dateKey: string,
  t: TranslateFn,
  now: Date = new Date(),
  lang: 'zh' | 'en' = 'zh',
): string {
  const todayKey = formatLocalDateKey(now.getTime());
  if (dateKey === todayKey) {
    return t('main.time.today');
  }
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (dateKey === formatLocalDateKey(yesterday.getTime())) {
    return t('main.time.yesterday');
  }
  // Older days: 今天 / 昨天 / M月d日 (the year is added when it differs from the current one).
  const [year, month, day] = dateKey.split('-').map(Number);
  if (!year || !month || !day) {
    return dateKey;
  }
  const sameYear = year === now.getFullYear();
  if (lang === 'en') {
    const name = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'][month - 1];
    return sameYear ? `${name} ${day}` : `${name} ${day}, ${year}`;
  }
  return sameYear ? `${month}月${day}日` : `${year}年${month}月${day}日`;
}

export function formatShortTime(timestamp: number, lang: 'zh' | 'en' = 'zh'): string {
  const date = new Date(timestamp);
  const minutes = String(date.getMinutes()).padStart(2, '0');
  if (lang === 'en') {
    const hour = date.getHours() % 12 || 12;
    return `${hour}:${minutes} ${date.getHours() < 12 ? 'AM' : 'PM'}`;
  }
  const hours = String(date.getHours()).padStart(2, '0');
  return `${hours}:${minutes}`;
}

/** Date and time shown in the title of the history detail page. */
export function formatDetailDate(timestamp: number, lang: 'zh' | 'en'): string {
  const date = new Date(timestamp);
  const time = formatShortTime(timestamp, lang);
  if (lang === 'en') {
    const month = date.toLocaleString('en-US', { month: 'short' });
    return `${month} ${date.getDate()}, ${time}`;
  }
  return `${date.getMonth() + 1}月${date.getDate()}日 ${time}`;
}

export function formatDuration(ms: number, t: TranslateFn): string {
  const safeSeconds = Math.max(0, Math.round(ms / 1000));
  if (safeSeconds < 60) {
    return t('main.time.seconds', { count: safeSeconds });
  }
  const totalMinutes = Math.floor(safeSeconds / 60);
  const seconds = safeSeconds % 60;
  if (totalMinutes < 60) {
    return t('main.time.minutesSeconds', { minutes: totalMinutes, seconds });
  }
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return t('main.time.hoursMinutes', { hours, minutes });
}

export function formatCompactDuration(ms: number, t: TranslateFn): string {
  const safeSeconds = Math.max(0, Math.round(ms / 1000));
  if (safeSeconds < 60) {
    return t('main.time.compactSeconds', { count: safeSeconds });
  }
  const totalMinutes = Math.floor(safeSeconds / 60);
  const seconds = safeSeconds % 60;
  return t('main.time.compactMinutesSeconds', { minutes: totalMinutes, seconds });
}

export function formatNumber(value: number, lang: UiLanguageSetting): string {
  return value.toLocaleString(lang === 'zh' ? 'zh-CN' : 'en-US');
}

export function getLanguageDisplayName(code: string | null, lang: UiLanguageSetting): string {
  const match = findLanguageByCode(code ?? 'en');
  if (!match) {
    return (code ?? 'en').toUpperCase();
  }
  return lang === 'zh' ? match.zhName : match.enName;
}

export function getFailureLabel(code: string | null, t: TranslateFn): string {
  switch (code) {
    case 'noSpeech':
      return t('main.failure.noSpeech');
    case 'asrFailed':
      return t('main.failure.asrFailed');
    case 'networkFailed':
      return t('main.failure.networkFailed');
    case 'llmNotConfigured':
      return t('main.failure.llmNotConfigured');
    case 'llmFailed':
      return t('main.failure.llmFailed');
    case 'audioEmpty':
      return t('main.failure.audioEmpty');
    case 'micUnavailable':
      return t('main.failure.micUnavailable');
    case 'notConfigured':
      return t('main.failure.notConfigured');
    case 'cancelled':
      return t('main.failure.cancelled');
    case 'internal':
      return t('main.failure.internal');
    case 'muteRestoreFailed':
      return t('main.failure.internal');
    default:
      return t('main.failure.unknown');
  }
}

export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) {
    return false;
  }
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the legacy textarea copy.
  }

  try {
    const textarea = document.createElement('textarea');
    textarea.value = text;
    textarea.setAttribute('readonly', 'true');
    textarea.style.position = 'fixed';
    textarea.style.opacity = '0';
    textarea.style.pointerEvents = 'none';
    document.body.appendChild(textarea);
    textarea.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(textarea);
    return ok;
  } catch {
    return false;
  }
}

export function getCurrentMonthString(now: Date = new Date()): string {
  const year = now.getFullYear();
  const month = String(now.getMonth() + 1).padStart(2, '0');
  return `${year}-${month}`;
}

export function shiftMonthString(monthStr: string, delta: number): string {
  const [rawYear, rawMonth] = monthStr.split('-').map(Number);
  const now = new Date();
  const year = Number.isFinite(rawYear) ? rawYear : now.getFullYear();
  const month = Number.isFinite(rawMonth) ? rawMonth : now.getMonth() + 1;
  const date = new Date(year, month - 1 + delta, 1);
  return getCurrentMonthString(date);
}

/** Number of calendar days in a `YYYY-MM` month. */
export function daysInMonth(monthStr: string): number {
  const [rawYear, rawMonth] = monthStr.split('-').map(Number);
  return new Date(rawYear, rawMonth, 0).getDate();
}

/** Short month label for the check-in heatmap navigation: "12月" / "Dec". */
export function formatShortMonth(monthStr: string, lang: UiLanguageSetting): string {
  const [rawYear, rawMonth] = monthStr.split('-').map(Number);
  const date = new Date(rawYear, rawMonth - 1, 1);
  return new Intl.DateTimeFormat(lang === 'zh' ? 'zh-CN' : 'en-US', { month: 'short' }).format(
    date,
  );
}

/** Short day label for the heatmap tooltips: "12月13日" / "Dec 13". */
export function formatShortDay(dateStr: string, lang: UiLanguageSetting): string {
  const [rawYear, rawMonth, rawDay] = dateStr.slice(0, 10).split('-').map(Number);
  const date = new Date(rawYear, rawMonth - 1, rawDay);
  if (lang === 'zh') {
    return `${rawMonth}月${rawDay}日`;
  }
  return new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric' }).format(date);
}

/** Day count with the English singular: "1 day" / "2 days"; Chinese has one form ("1 天"). */
export function formatDays(count: number, t: TranslateFn): string {
  return t(count === 1 ? 'main.unit.day' : 'main.unit.days', { count });
}

/** Speaking time in the compact form of the original usage page: "2h 15min", "45min", or "—". */
export function formatUsageTime(ms: number): string {
  if (ms <= 0) {
    return '—';
  }
  const totalMinutes = Math.max(1, Math.round(ms / 60_000));
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours === 0) {
    return `${minutes}min`;
  }
  return minutes === 0 ? `${hours}h` : `${hours}h ${minutes}min`;
}

export interface HeatmapCell {
  date: string;
  chars: number;
  level: 0 | 1 | 2 | 3;
  /** Not a day of the shown range (padding of the first and last week, or a future day). */
  placeholder: boolean;
}

/**
 * Splits consecutive months (oldest first) into calendar weeks that start on Sunday.
 * Days outside the month range and days after `todayKey` become placeholder cells.
 */
export function buildHeatmapWeeks(
  months: readonly string[],
  resolveDay: (date: string) => HeatmapDay | undefined,
  todayKey: string,
): HeatmapCell[][] {
  if (months.length === 0) {
    return [];
  }
  const [firstYear, firstMonth] = months[0].split('-').map(Number);
  const [lastYear, lastMonth] = months[months.length - 1].split('-').map(Number);
  const firstDate = new Date(firstYear, firstMonth - 1, 1);
  const lastDate = new Date(lastYear, lastMonth, 0);
  const cursor = new Date(firstYear, firstMonth - 1, 1 - firstDate.getDay());
  const weeks: HeatmapCell[][] = [];
  while (cursor <= lastDate) {
    const week: HeatmapCell[] = [];
    for (let index = 0; index < 7; index += 1) {
      const date = formatLocalDateKey(cursor.getTime());
      const day =
        cursor >= firstDate && date <= todayKey ? resolveDay(date) : undefined;
      week.push(
        day
          ? { date, chars: day.chars, level: day.level, placeholder: false }
          : { date, chars: 0, level: 0, placeholder: true },
      );
      cursor.setDate(cursor.getDate() + 1);
    }
    weeks.push(week);
  }
  return weeks;
}
