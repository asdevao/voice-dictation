import type {
  GetUsageHeatmapRequest,
  GetUsageOverviewRequest,
  HeatmapDay,
  UsageOverview,
} from '../../types/ipc';
import type { MockStore } from './store';

function formatLocalDate(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

function getHeatmapLevel(chars: number): 0 | 1 | 2 | 3 {
  if (chars <= 0) return 0;
  if (chars < 50) return 1;
  if (chars < 200) return 2;
  return 3;
}

export function createMockUsageDomain(store: MockStore) {
  return {
    async getUsageOverview(req: GetUsageOverviewRequest): Promise<UsageOverview> {
      const settings = store.getSettings();
      const completed = store
        .getHistoryList()
        .filter((item) => item.status === 'success' && (req.mode === 'all' || item.mode === req.mode));

      const today = new Date();
      today.setHours(0, 0, 0, 0);

      const weekDays: { date: string; chars: number }[] = [];
      const weekDateSet = new Set<string>();
      for (let offset = 6; offset >= 0; offset -= 1) {
        const d = new Date(today.getTime() - offset * 86_400_000);
        const key = formatLocalDate(d);
        weekDays.push({ date: key, chars: 0 });
        weekDateSet.add(key);
      }

      const dayCharsMap = new Map<string, number>();
      let weekChars = 0;
      let weekDictate = 0;
      let weekTranslate = 0;
      let totalDurationMs = 0;
      let totalChars = 0;

      for (const item of completed) {
        const dateKey = formatLocalDate(new Date(item.createdAt));
        dayCharsMap.set(dateKey, (dayCharsMap.get(dateKey) ?? 0) + item.charCount);
        totalDurationMs += item.durationMs;
        totalChars += item.charCount;

        if (weekDateSet.has(dateKey)) {
          weekChars += item.charCount;
          if (item.mode === 'dictate') {
            weekDictate += item.charCount;
          } else {
            weekTranslate += item.charCount;
          }
        }
      }

      for (const dayEntry of weekDays) {
        dayEntry.chars = dayCharsMap.get(dayEntry.date) ?? 0;
      }

      const minutes = totalDurationMs / 60_000;
      const averageSpeedCpm = minutes > 0 ? Math.round(totalChars / minutes) : 0;
      const baselineCpm = Math.max(1, settings.typingBaselineCpm);
      const speedImprovementPercent =
        averageSpeedCpm > 0
          ? Math.max(0, Math.round(((averageSpeedCpm - baselineCpm) / baselineCpm) * 100))
          : 0;
      const typingTimeMs = (totalChars / baselineCpm) * 60_000;
      const timeSavedMs = Math.max(0, Math.round(typingTimeMs - totalDurationMs));

      const sortedActiveDates = [...dayCharsMap.keys()].sort();
      let longestDays = 0;
      let run = 0;
      let prevTime: number | null = null;
      for (const dateStr of sortedActiveDates) {
        const current = new Date(`${dateStr}T00:00:00`).getTime();
        if (prevTime !== null && current - prevTime === 86_400_000) {
          run += 1;
        } else {
          run = 1;
        }
        longestDays = Math.max(longestDays, run);
        prevTime = current;
      }

      let currentDays = 0;
      for (let offset = 0; offset < 365; offset += 1) {
        const key = formatLocalDate(new Date(today.getTime() - offset * 86_400_000));
        if (dayCharsMap.has(key)) {
          currentDays += 1;
        } else {
          break;
        }
      }

      return {
        week: {
          asrChars: weekChars,
          byMode: { dictate: weekDictate, translate: weekTranslate },
          days: weekDays,
        },
        totals: {
          speechDurationMs: totalDurationMs,
          speedImprovementPercent,
          completedCount: completed.length,
          timeSavedMs,
          asrChars: totalChars,
          averageSpeedCpm,
        },
        streaks: {
          currentDays,
          longestDays,
          activeDays: sortedActiveDates.length,
        },
      };
    },

    async getUsageHeatmap(req: GetUsageHeatmapRequest): Promise<HeatmapDay[]> {
      const match = /^(\d{4})-(\d{2})$/.exec(req.month);
      const year = match ? Number(match[1]) : new Date().getFullYear();
      const monthIndex = match ? Number(match[2]) - 1 : new Date().getMonth();
      const daysInMonth = new Date(year, monthIndex + 1, 0).getDate();

      const charsByDate = new Map<string, number>();
      for (const item of store.getHistoryList()) {
        if (item.status !== 'success') continue;
        const key = formatLocalDate(new Date(item.createdAt));
        charsByDate.set(key, (charsByDate.get(key) ?? 0) + item.charCount);
      }

      const result: HeatmapDay[] = [];
      for (let day = 1; day <= daysInMonth; day += 1) {
        const dateKey = `${String(year).padStart(4, '0')}-${String(monthIndex + 1).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
        const chars = charsByDate.get(dateKey) ?? 0;
        result.push({
          date: dateKey,
          chars,
          level: getHeatmapLevel(chars),
        });
      }
      return result;
    },
  };
}
