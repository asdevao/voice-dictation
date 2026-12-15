import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import type { HeatmapDay, Mode, UsageOverview } from '../../../types/ipc';
import { getUsageHeatmap, getUsageOverview } from '../../../bridge';
import { useI18n } from '../../../i18n';
import {
  buildHeatmapWeeks,
  formatDays,
  formatLocalDateKey,
  formatNumber,
  formatShortDay,
  formatShortMonth,
  formatUsageTime,
  getCurrentMonthString,
  shiftMonthString,
} from '../types';
import { ShareCardModal } from '../components/ShareCardModal';

export interface UsagePageProps {
  refreshVersion: number;
  onNotify: (tone: 'success' | 'info' | 'error', text: string) => void;
}

const MAX_BACK_MONTHS = 24;
const GAUGE_SWEEP = 270;
const GAUGE_GAP = 16;

function ShareArrowIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
      <path
        d="M9.6 3.1a.6.6 0 0 1 1.02-.43l3.65 3.65a.6.6 0 0 1 0 .85l-3.65 3.65A.6.6 0 0 1 9.6 10.4V8.55c-2.62 0-4.66.74-6.28 2.86a.48.48 0 0 1-.86-.35c.46-3.77 2.83-5.94 7.14-6.08V3.1Z"
        fill="currentColor"
      />
    </svg>
  );
}

function DurationClockIcon() {
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
      <circle cx="10" cy="10" r="8.25" stroke="currentColor" strokeWidth="1.7" />
      <path
        d="M10 5.6V10l2.9 1.9"
        stroke="currentColor"
        strokeWidth="1.7"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function SpeedBoltIcon() {
  return (
    <svg width="11" height="14" viewBox="0 0 11 14" fill="none" aria-hidden="true">
      <path
        d="M6.45.8 1.2 7.55h4.15L4.55 13.2 9.8 6.45H5.65L6.45.8Z"
        fill="currentColor"
        stroke="currentColor"
        strokeWidth="0.6"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function UsesMicIcon() {
  return (
    <svg width="11" height="15" viewBox="0 0 11 15" fill="none" aria-hidden="true">
      <rect x="3.1" y="1" width="4.8" height="7.6" rx="2.4" fill="currentColor" />
      <path
        d="M1.4 6.6a4.1 4.1 0 0 0 8.2 0M5.5 10.7v2.9M3.5 13.6h4"
        stroke="currentColor"
        strokeWidth="1.45"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function weeklyNumberFontSize(formatted: string): number {
  const digits = formatted.replace(/[^\d]/g, '').length;
  if (digits <= 5) return 24;
  if (digits <= 7) return 22;
  if (digits <= 9) return 20;
  return 18;
}

export function UsagePage({ refreshVersion, onNotify }: UsagePageProps) {
  const { t, lang } = useI18n();
  const [mode, setMode] = useState<'all' | Mode>('all');
  const [overview, setOverview] = useState<UsageOverview | null>(null);
  const [endMonth, setEndMonth] = useState<string>(() => getCurrentMonthString());
  const [heatmapByMonth, setHeatmapByMonth] = useState<Record<string, HeatmapDay[]>>({});
  const [shareOpen, setShareOpen] = useState(false);
  // Stable identity: the share modal re-runs its focus handling whenever `onClose` changes.
  const closeShare = useCallback(() => setShareOpen(false), []);

  const heatmapCacheRef = useRef<Map<string, HeatmapDay[]>>(new Map());
  const prevRefreshRef = useRef<number>(refreshVersion);

  const [todayKey] = useState(() => formatLocalDateKey(Date.now()));
  const currentMonth = getCurrentMonthString();
  const minEndMonth = useMemo(
    () => shiftMonthString(currentMonth, -MAX_BACK_MONTHS),
    [currentMonth],
  );

  const windowMonths = useMemo(
    () => [
      shiftMonthString(endMonth, -3),
      shiftMonthString(endMonth, -2),
      shiftMonthString(endMonth, -1),
      endMonth,
    ],
    [endMonth],
  );

  // Load overview when filter mode or refreshVersion changes
  useEffect(() => {
    let cancelled = false;
    void getUsageOverview({ mode })
      .then((data) => {
        if (!cancelled) {
          setOverview(data);
        }
      })
      .catch(() => {
        if (!cancelled) {
          onNotify('error', t('main.feedback.actionFailed'));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [mode, refreshVersion, onNotify, t]);

  // Load the 4-month heatmap window, caching fetched months until refreshVersion changes
  useEffect(() => {
    if (prevRefreshRef.current !== refreshVersion) {
      prevRefreshRef.current = refreshVersion;
      heatmapCacheRef.current.clear();
    }

    let cancelled = false;
    const missing = windowMonths.filter((m) => !heatmapCacheRef.current.has(m));

    const syncWindowState = () => {
      const next: Record<string, HeatmapDay[]> = {};
      for (const m of windowMonths) {
        next[m] = heatmapCacheRef.current.get(m) ?? [];
      }
      setHeatmapByMonth(next);
    };

    if (missing.length === 0) {
      syncWindowState();
      return undefined;
    }

    void Promise.all(
      missing.map(async (month) => {
        try {
          const days = await getUsageHeatmap({ month });
          return { month, days };
        } catch {
          return { month, days: [] as HeatmapDay[] };
        }
      }),
    ).then((results) => {
      if (cancelled) {
        return;
      }
      for (const { month, days } of results) {
        heatmapCacheRef.current.set(month, days);
      }
      syncWindowState();
    });

    return () => {
      cancelled = true;
    };
  }, [windowMonths, refreshVersion]);

  // Build day lookup and Sunday-first calendar weeks for the 4-month window
  const { weeks, windowActiveDays } = useMemo(() => {
    const dayMap = new Map<string, HeatmapDay>();
    for (const m of windowMonths) {
      for (const entry of heatmapByMonth[m] ?? []) {
        dayMap.set(entry.date, entry);
      }
    }
    const builtWeeks = buildHeatmapWeeks(windowMonths, (date) => dayMap.get(date), todayKey);
    let activeCount = 0;
    for (const week of builtWeeks) {
      for (const cell of week) {
        if (!cell.placeholder && cell.chars > 0) {
          activeCount += 1;
        }
      }
    }
    return { weeks: builtWeeks, windowActiveDays: activeCount };
  }, [windowMonths, heatmapByMonth, todayKey]);

  // Gauge arc geometry and mode mix
  const gaugeData = useMemo(() => {
    const weekChars = overview?.week.asrChars ?? 0;
    const dictateRaw = overview?.week.byMode.dictate ?? 0;
    const translateRaw = overview?.week.byMode.translate ?? 0;
    const mixSum = dictateRaw + translateRaw;

    if (mixSum <= 0 && weekChars <= 0) {
      return {
        dictateArc: 0,
        translateArc: 0,
        translateOffset: 0,
        dictatePercent: 0,
        translatePercent: 0,
        hasMix: false,
      };
    }

    if (dictateRaw > 0 && translateRaw > 0) {
      const usable = GAUGE_SWEEP - GAUGE_GAP;
      const dictateArc = Math.max(8, Math.min(usable - 8, (dictateRaw / mixSum) * usable));
      const translateArc = usable - dictateArc;
      const dictatePercent = Math.round((dictateRaw / mixSum) * 100);
      return {
        dictateArc,
        translateArc,
        translateOffset: -(dictateArc + GAUGE_GAP),
        dictatePercent,
        translatePercent: 100 - dictatePercent,
        hasMix: true,
      };
    }

    const isDictateOnly = dictateRaw > 0 || (mixSum === 0 && mode !== 'translate');
    return {
      dictateArc: isDictateOnly ? GAUGE_SWEEP : 0,
      translateArc: isDictateOnly ? 0 : GAUGE_SWEEP,
      translateOffset: 0,
      dictatePercent: isDictateOnly ? 100 : 0,
      translatePercent: isDictateOnly ? 0 : 100,
      hasMix: true,
    };
  }, [overview, mode]);

  const weeklyFormatted = overview ? formatNumber(overview.week.asrChars, lang) : '—';
  const weeklyFontSize = weeklyNumberFontSize(weeklyFormatted);

  const durationText = overview ? formatUsageTime(overview.totals.speechDurationMs) : '—';
  const boostText =
    overview && overview.totals.speedImprovementPercent > 0
      ? `${overview.totals.speedImprovementPercent}%`
      : '—';
  const usesText =
    overview && overview.totals.completedCount > 0
      ? formatNumber(overview.totals.completedCount, lang)
      : '—';

  const hasSpeed = Boolean(overview && overview.totals.averageSpeedCpm > 0);
  const speedLabel =
    mode === 'dictate'
      ? t('main.usage.avgSpeedDictate')
      : mode === 'translate'
        ? t('main.usage.avgSpeedTranslate')
        : t('main.usage.avgSpeedAll');

  const totalCharsLabel =
    mode === 'dictate'
      ? t('main.usage.totalCharsDictate')
      : mode === 'translate'
        ? t('main.usage.totalCharsTranslate')
        : t('main.usage.totalCharsAll');

  const checkinHeading =
    windowActiveDays > 0
      ? t(windowActiveDays === 1 ? 'main.usage.checkinDay' : 'main.usage.checkinDays', {
          count: windowActiveDays,
        })
      : `${t('main.usage.heatmapTitle')} —`;

  const canGoPrev = endMonth > minEndMonth;
  const canGoNext = endMonth < currentMonth;

  const weekdayLabels = [
    t('main.usage.weekdaySun'),
    t('main.usage.weekdayMon'),
    t('main.usage.weekdayTue'),
    t('main.usage.weekdayWed'),
    t('main.usage.weekdayThu'),
    t('main.usage.weekdayFri'),
    t('main.usage.weekdaySat'),
  ];

  const currentMonthDays = heatmapByMonth[currentMonth] ?? heatmapByMonth[endMonth];

  return (
    <section
      className="vd-pg vd-usage"
      aria-labelledby="usage-page-title"
      data-testid="page-usage"
    >
      <header className="vd-pg__head">
        <div className="vd-pg__title-row">
          <h1 id="usage-page-title" className="vd-pg__title">
            {t('main.usage.title')}
          </h1>
        </div>

        <div className="vd-pg__toolbar">
          <div className="vd-seg" role="tablist" aria-label={t('main.usage.filtersLabel')}>
            {(
              [
                ['all', t('main.usage.filterAll')],
                ['dictate', t('main.usage.filterDictate')],
                ['translate', t('main.usage.filterTranslate')],
              ] as const
            ).map(([value, label]) => (
              <button
                key={value}
                type="button"
                role="tab"
                aria-selected={mode === value}
                className={`vd-seg__btn${mode === value ? ' is-active' : ''}`}
                data-testid={`usage-filter-${value}`}
                onClick={() => setMode(value)}
              >
                {label}
              </button>
            ))}
          </div>

          <button
            type="button"
            className="vd-usage-share"
            data-testid="usage-share-btn"
            disabled={!overview}
            onClick={() => setShareOpen(true)}
          >
            <ShareArrowIcon />
            <span>{t('main.usage.shareButton')}</span>
          </button>
        </div>
      </header>

      <div className="vd-usage-stats" data-page-scroll="true">
        <div className="vd-usage-overview">
          {/* Left: Efficiency Card (270-degree gauge + 3 metric rows) */}
          <article className="vd-usage-eff" data-testid="usage-weekly-card">
            <div className="vd-usage-weekly">
              <div className="vd-usage-gauge">
                <svg
                  className="vd-usage-gauge__arcs"
                  viewBox="0 0 121 121"
                  aria-hidden="true"
                >
                  <g transform="rotate(135 60.5 60.5)">
                    <circle
                      className="vd-usage-gauge__arc is-track"
                      cx="60.5"
                      cy="60.5"
                      r="53"
                      pathLength={360}
                      strokeDasharray="270 90"
                    />
                    <circle
                      className="vd-usage-gauge__arc is-dictate"
                      cx="60.5"
                      cy="60.5"
                      r="53"
                      pathLength={360}
                      strokeDasharray={`${gaugeData.dictateArc} ${360 - gaugeData.dictateArc}`}
                      strokeDashoffset={0}
                      style={{ opacity: gaugeData.dictateArc > 0 ? 1 : 0 }}
                    />
                    <circle
                      className="vd-usage-gauge__arc is-translate"
                      cx="60.5"
                      cy="60.5"
                      r="53"
                      pathLength={360}
                      strokeDasharray={`${gaugeData.translateArc} ${360 - gaugeData.translateArc}`}
                      strokeDashoffset={gaugeData.translateOffset}
                      style={{ opacity: gaugeData.translateArc > 0 ? 1 : 0 }}
                    />
                  </g>
                </svg>
                <strong
                  className="vd-usage-num vd-usage-gauge__val"
                  style={{ fontSize: `${weeklyFontSize}px` }}
                >
                  {weeklyFormatted}
                </strong>
                <span className="vd-usage-gauge__label">{t('main.usage.weeklyCharsLabel')}</span>
              </div>

              <div className="vd-usage-mix" data-testid="usage-weekly-mix">
                {!gaugeData.hasMix ? (
                  <span>—</span>
                ) : mode === 'dictate' ? (
                  <span>{t('main.usage.mixDictate', { percent: gaugeData.dictatePercent })}</span>
                ) : mode === 'translate' ? (
                  <span>
                    {t('main.usage.mixTranslate', { percent: gaugeData.translatePercent })}
                  </span>
                ) : (
                  <>
                    <span>{t('main.usage.mixDictate', { percent: gaugeData.dictatePercent })}</span>
                    <span>
                      {t('main.usage.mixTranslate', { percent: gaugeData.translatePercent })}
                    </span>
                  </>
                )}
              </div>
            </div>

            <div className="vd-usage-details">
              <div className="vd-usage-row" data-testid="usage-metric-duration">
                <i className="vd-usage-row__icon">
                  <DurationClockIcon />
                </i>
                <div className="vd-usage-row__text">
                  <strong className="vd-usage-num">{durationText}</strong>
                  <small>{t('main.usage.durationLabel')}</small>
                </div>
              </div>

              <div className="vd-usage-row" data-testid="usage-metric-boost">
                <i className="vd-usage-row__icon">
                  <SpeedBoltIcon />
                </i>
                <div className="vd-usage-row__text">
                  <strong className="vd-usage-num">{boostText}</strong>
                  <small>{t('main.usage.speedBoostLabel')}</small>
                </div>
              </div>

              <div className="vd-usage-row" data-testid="usage-metric-sessions">
                <i className="vd-usage-row__icon">
                  <UsesMicIcon />
                </i>
                <div className="vd-usage-row__text">
                  <strong className="vd-usage-num">{usesText}</strong>
                  <small>{t('main.usage.usesLabel')}</small>
                </div>
              </div>
            </div>
          </article>

          {/* Right: 2 Core Metric Cards */}
          <div className="vd-usage-core" data-testid="usage-metrics-grid">
            <article className="vd-usage-core-card" data-testid="usage-metric-speed">
              <strong className="vd-usage-num">
                {hasSpeed && overview ? formatNumber(overview.totals.averageSpeedCpm, lang) : '—'}
                {hasSpeed ? <small>{t('main.usage.speedUnit')}</small> : null}
              </strong>
              <span>{speedLabel}</span>
            </article>

            <article className="vd-usage-core-card" data-testid="usage-metric-chars">
              <strong className="vd-usage-num">
                {overview ? formatNumber(overview.totals.asrChars, lang) : '—'}
              </strong>
              <span>{totalCharsLabel}</span>
            </article>
          </div>
        </div>

        {/* Bottom: 4-Month Check-in Heatmap */}
        <article className="vd-usage-heat" data-testid="usage-heatmap-card">
          <div className="vd-usage-heat__head">
            <strong data-testid="usage-checkin-days">{checkinHeading}</strong>
            <span>{t('main.usage.longestStreakLabel')}</span>
            <b className="vd-usage-num" data-testid="usage-metric-longestStreak">
              {overview ? formatDays(overview.streaks.longestDays, t) : '—'}
            </b>
          </div>

          <div className="vd-usage-heat__body">
            <div className="vd-usage-heat__days" aria-hidden="true">
              {weekdayLabels.map((label) => (
                <span key={label}>{label}</span>
              ))}
            </div>

            <div
              className="vd-usage-heat__weeks"
              role="grid"
              data-testid="usage-heatmap-grid"
              style={{ '--usage-heatmap-week-count': String(weeks.length || 16) } as CSSProperties}
            >
              {weeks.map((week, weekIdx) => {
                const edgeClass =
                  weekIdx === 0
                    ? ' is-first-col'
                    : weekIdx === weeks.length - 1
                      ? ' is-last-col'
                      : '';
                return (
                  <div key={week[0]?.date ?? weekIdx} className="vd-usage-heat__week" role="row">
                    {week.map((cell) => {
                      if (cell.placeholder) {
                        return (
                          <span
                            key={cell.date}
                            role="gridcell"
                            className="vd-usage-heat__cell is-blank"
                            aria-hidden="true"
                            tabIndex={-1}
                          />
                        );
                      }
                      const tooltip = t(
                        cell.chars === 1
                          ? 'main.usage.heatmapTooltipOne'
                          : 'main.usage.heatmapTooltip',
                        {
                          date: formatShortDay(cell.date, lang),
                          chars: formatNumber(cell.chars, lang),
                        },
                      );
                      return (
                        <span
                          key={cell.date}
                          role="gridcell"
                          className={`vd-usage-heat__cell is-l${cell.level}${edgeClass}`}
                          data-date={cell.date}
                          data-tooltip={tooltip}
                          aria-label={tooltip}
                          tabIndex={cell.chars > 0 ? 0 : -1}
                        />
                      );
                    })}
                  </div>
                );
              })}
            </div>
          </div>

          <div className="vd-usage-heat__nav">
            <button
              type="button"
              className="vd-usage-heat__nav-btn"
              data-testid="heatmap-prev-month"
              disabled={!canGoPrev}
              title={t('main.usage.heatmapPrevMonths')}
              aria-label={t('main.usage.heatmapPrevMonths')}
              onClick={() => setEndMonth((prev) => shiftMonthString(prev, -1))}
            >
              <ChevronLeft size={13} strokeWidth={1.8} aria-hidden="true" />
            </button>

            <div className="vd-usage-heat__months" data-testid="heatmap-month-label">
              {windowMonths.map((month) => (
                <span key={month}>{formatShortMonth(month, lang)}</span>
              ))}
            </div>

            <button
              type="button"
              className="vd-usage-heat__nav-btn"
              data-testid="heatmap-next-month"
              disabled={!canGoNext}
              title={t('main.usage.heatmapNextMonths')}
              aria-label={t('main.usage.heatmapNextMonths')}
              onClick={() => setEndMonth((prev) => shiftMonthString(prev, 1))}
            >
              <ChevronRight size={13} strokeWidth={1.8} aria-hidden="true" />
            </button>
          </div>

          <div className="vd-usage-heat__legend">
            <span>{t('main.usage.heatmapLess')}</span>
            <i className="vd-usage-heat__dot is-l1" aria-hidden="true" />
            <i className="vd-usage-heat__dot is-l2" aria-hidden="true" />
            <i className="vd-usage-heat__dot is-l3" aria-hidden="true" />
            <span>{t('main.usage.heatmapMore')}</span>
          </div>
        </article>
      </div>

      {overview ? (
        <ShareCardModal
          open={shareOpen}
          onClose={closeShare}
          overview={overview}
          mode={mode}
          heatmapDays={currentMonthDays}
          onNotify={onNotify}
        />
      ) : null}
    </section>
  );
}
