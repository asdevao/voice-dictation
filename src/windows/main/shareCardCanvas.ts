import type { HeatmapDay, Mode, UiLanguageSetting, UsageOverview } from '../../types/ipc';
import { formatNumber, formatUsageTime, type TranslateFn } from './types';

export type ShareCardStyle = 'speed' | 'streak' | 'companion' | 'highlights';

export const SHARE_CARD_STYLES: readonly ShareCardStyle[] = [
  'speed',
  'streak',
  'companion',
  'highlights',
];

export const SHARE_CARD_LOGICAL_WIDTH = 468;
export const SHARE_CARD_LOGICAL_HEIGHT = 325;
export const SHARE_CARD_SCALE = 2;

export interface ShareCardRenderOptions {
  overview: UsageOverview;
  mode: 'all' | Mode;
  style: ShareCardStyle;
  lang: UiLanguageSetting;
  t: TranslateFn;
  heatmapDays?: readonly HeatmapDay[];
}

const CARD_FONT = '"PingFang SC", "Microsoft YaHei", Arial, sans-serif';
const NUM_FONT = 'Gilroy, Inter, "SF Pro Display", "PingFang SC", "Microsoft YaHei", sans-serif';
const TEXT_PRIMARY = '#17181a';
const TEXT_SECONDARY = '#939599';
const DIVIDER = '#e4e7f3';
const ACCENT = '#ffb82e';
const ACCENT_ALT = '#ffc12f';

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  const radius = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.arcTo(x + w, y, x + w, y + h, radius);
  ctx.arcTo(x + w, y + h, x, y + h, radius);
  ctx.arcTo(x, y + h, x, y, radius);
  ctx.arcTo(x, y, x + w, y, radius);
  ctx.closePath();
}

function getScopeLabel(mode: 'all' | Mode, t: TranslateFn): string {
  if (mode === 'dictate') return t('main.usage.shareCardScopeDictate');
  if (mode === 'translate') return t('main.usage.shareCardScopeTranslate');
  return t('main.usage.shareCardScopeAll');
}

function getSpeedLabel(mode: 'all' | Mode, t: TranslateFn): string {
  if (mode === 'dictate') return t('main.usage.avgSpeedDictate');
  if (mode === 'translate') return t('main.usage.avgSpeedTranslate');
  return t('main.usage.avgSpeedAll');
}

function getTotalCharsLabel(mode: 'all' | Mode, t: TranslateFn): string {
  if (mode === 'dictate') return t('main.usage.totalCharsDictate');
  if (mode === 'translate') return t('main.usage.totalCharsTranslate');
  return t('main.usage.totalCharsAll');
}

function drawBrandMark(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  brandName: string,
  dark: boolean,
) {
  // Small circular badge with simple geometric microphone mark
  drawRoundedRect(ctx, x, y, 22, 22, 7);
  ctx.fillStyle = dark ? 'rgba(255, 184, 46, 0.18)' : '#fff3db';
  ctx.fill();

  ctx.strokeStyle = dark ? ACCENT : '#d97805';
  ctx.lineWidth = 1.6;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  // Mic capsule
  drawRoundedRect(ctx, x + 8.5, y + 4.5, 5, 8.2, 2.5);
  ctx.stroke();
  // Arc + stem
  ctx.beginPath();
  ctx.arc(x + 11, y + 10.5, 4.8, 0.15 * Math.PI, 0.85 * Math.PI);
  ctx.stroke();
  ctx.beginPath();
  ctx.moveTo(x + 11, y + 15.3);
  ctx.lineTo(x + 11, y + 17.8);
  ctx.stroke();

  ctx.fillStyle = dark ? '#f5f6f7' : TEXT_PRIMARY;
  ctx.font = `600 12px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillText(brandName, x + 28, y + 11.5);
}

function drawPill(
  ctx: CanvasRenderingContext2D,
  rightX: number,
  y: number,
  text: string,
  bg: string,
  fg: string,
) {
  ctx.font = `500 10px ${CARD_FONT}`;
  const textWidth = ctx.measureText(text).width;
  const w = textWidth + 16;
  const h = 20;
  drawRoundedRect(ctx, rightX - w, y, w, h, 10);
  ctx.fillStyle = bg;
  ctx.fill();
  ctx.fillStyle = fg;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(text, rightX - w / 2, y + h / 2 + 0.5);
}

function drawSpeedCard(ctx: CanvasRenderingContext2D, opts: ShareCardRenderOptions) {
  const { overview, mode, lang, t } = opts;
  const W = SHARE_CARD_LOGICAL_WIDTH;
  const H = SHARE_CARD_LOGICAL_HEIGHT;

  // Background with warm amber wash
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, W, H);
  const wash = ctx.createLinearGradient(0, 0, W * 0.72, 0);
  wash.addColorStop(0, 'rgba(253, 201, 136, 0.22)');
  wash.addColorStop(1, 'rgba(253, 201, 136, 0)');
  ctx.fillStyle = wash;
  ctx.fillRect(0, 0, W, H);

  drawBrandMark(ctx, 26, 22, t('main.windowTitle'), false);
  drawPill(ctx, W - 26, 23, getScopeLabel(mode, t), '#f5f6f7', '#6f7278');

  // Left: 270-degree gauge
  const cx = 122;
  const cy = 152;
  const r = 56;
  const startAngle = (135 * Math.PI) / 180;
  const sweepTotal = (270 * Math.PI) / 180;

  ctx.lineWidth = 8.5;
  ctx.lineCap = 'round';

  // Track
  ctx.beginPath();
  ctx.arc(cx, cy, r, startAngle, startAngle + sweepTotal);
  ctx.strokeStyle = '#f2f3f5';
  ctx.stroke();

  const dictateChars = overview.week.byMode.dictate;
  const translateChars = overview.week.byMode.translate;
  const totalMix = dictateChars + translateChars;
  const totalWeek = overview.week.asrChars;

  if (totalMix > 0) {
    if (dictateChars > 0 && translateChars > 0) {
      const gapRad = (16 * Math.PI) / 180;
      const usable = sweepTotal - gapRad;
      const dictateRad = Math.max(0.14, Math.min(usable - 0.14, (dictateChars / totalMix) * usable));
      const translateRad = usable - dictateRad;

      ctx.beginPath();
      ctx.arc(cx, cy, r, startAngle, startAngle + dictateRad);
      ctx.strokeStyle = ACCENT;
      ctx.stroke();

      ctx.beginPath();
      ctx.arc(cx, cy, r, startAngle + dictateRad + gapRad, startAngle + dictateRad + gapRad + translateRad);
      ctx.strokeStyle = TEXT_PRIMARY;
      ctx.stroke();
    } else {
      ctx.beginPath();
      ctx.arc(cx, cy, r, startAngle, startAngle + sweepTotal);
      ctx.strokeStyle = dictateChars > 0 ? ACCENT : TEXT_PRIMARY;
      ctx.stroke();
    }
  } else if (totalWeek > 0) {
    ctx.beginPath();
    ctx.arc(cx, cy, r, startAngle, startAngle + sweepTotal);
    ctx.strokeStyle = ACCENT;
    ctx.stroke();
  }

  // Gauge center text
  ctx.fillStyle = TEXT_PRIMARY;
  const weekStr = formatNumber(totalWeek, lang);
  const weekSize = weekStr.length > 7 ? 20 : 25;
  ctx.font = `600 ${weekSize}px ${NUM_FONT}`;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(weekStr, cx, cy - 2);

  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 10px ${CARD_FONT}`;
  ctx.fillText(t('main.usage.weeklyCharsLabel'), cx, cy + 20);

  // Mix line under gauge
  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `400 11px ${CARD_FONT}`;
  if (totalMix > 0) {
    const dPct = Math.round((dictateChars / totalMix) * 100);
    const tPct = 100 - dPct;
    const mixText =
      mode === 'dictate'
        ? t('main.usage.mixDictate', { percent: 100 })
        : mode === 'translate'
          ? t('main.usage.mixTranslate', { percent: 100 })
          : `${t('main.usage.mixDictate', { percent: dPct })}   ${t('main.usage.mixTranslate', { percent: tPct })}`;
    ctx.fillText(mixText, cx, cy + 66);
  } else {
    ctx.fillText('—', cx, cy + 66);
  }

  // Right: 3 metric rows
  const rows = [
    {
      label: t('main.usage.durationLabel'),
      value: formatUsageTime(overview.totals.speechDurationMs),
    },
    {
      label: t('main.usage.speedBoostLabel'),
      value:
        overview.totals.speedImprovementPercent > 0
          ? `${overview.totals.speedImprovementPercent}%`
          : '—',
    },
    {
      label: t('main.usage.usesLabel'),
      value:
        overview.totals.completedCount > 0
          ? formatNumber(overview.totals.completedCount, lang)
          : '—',
    },
  ];

  rows.forEach((row, index) => {
    const ry = 82 + index * 52;
    drawRoundedRect(ctx, 232, ry, 210, 42, 12);
    ctx.fillStyle = 'rgba(255, 255, 255, 0.85)';
    ctx.fill();
    ctx.strokeStyle = DIVIDER;
    ctx.lineWidth = 0.8;
    ctx.stroke();

    ctx.fillStyle = TEXT_SECONDARY;
    ctx.font = `400 11px ${CARD_FONT}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'middle';
    ctx.fillText(row.label, 246, ry + 21);

    ctx.fillStyle = TEXT_PRIMARY;
    ctx.font = `600 15px ${NUM_FONT}`;
    ctx.textAlign = 'right';
    ctx.fillText(row.value, 428, ry + 21);
  });

  // Footer
  ctx.beginPath();
  ctx.moveTo(26, 268);
  ctx.lineTo(W - 26, 268);
  ctx.strokeStyle = DIVIDER;
  ctx.lineWidth = 0.8;
  ctx.stroke();

  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillText(t('main.usage.shareCardTagSpeed'), 26, 294);

  const avgText =
    overview.totals.averageSpeedCpm > 0
      ? `${formatNumber(overview.totals.averageSpeedCpm, lang)} ${t('main.usage.speedUnit')}`
      : '—';
  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `600 12px ${NUM_FONT}`;
  ctx.textAlign = 'right';
  ctx.fillText(avgText, W - 26, 294);
}

function drawStreakCard(ctx: CanvasRenderingContext2D, opts: ShareCardRenderOptions) {
  const { overview, mode, lang, t, heatmapDays } = opts;
  const W = SHARE_CARD_LOGICAL_WIDTH;
  const H = SHARE_CARD_LOGICAL_HEIGHT;

  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, W, H);
  const topGrad = ctx.createLinearGradient(0, 0, 0, 140);
  topGrad.addColorStop(0, 'rgba(255, 193, 47, 0.14)');
  topGrad.addColorStop(1, 'rgba(255, 193, 47, 0)');
  ctx.fillStyle = topGrad;
  ctx.fillRect(0, 0, W, 140);

  drawBrandMark(ctx, 26, 22, t('main.windowTitle'), false);
  drawPill(ctx, W - 26, 23, t('main.usage.shareCardThisMonth'), '#fff4d9', '#b86a00');

  // Active days hero
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'top';
  ctx.fillText(t('main.usage.shareCardActiveDaysLabel'), 26, 62);

  const activeDays = overview.streaks.activeDays;
  const activeStr = formatNumber(activeDays, lang);
  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `700 32px ${NUM_FONT}`;
  ctx.textBaseline = 'alphabetic';
  ctx.fillText(activeStr, 26, 112);

  const activeWidth = ctx.measureText(activeStr).width;
  const daysUnit =
    activeDays === 1
      ? t('main.usage.shareCardDaysUnitOne')
      : t('main.usage.shareCardDaysUnit');
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `500 13px ${CARD_FONT}`;
  ctx.fillText(daysUnit, 26 + activeWidth + 6, 110);

  // Longest streak pill on the right
  const longest = overview.streaks.longestDays;
  const streakLabel =
    longest === 1
      ? t('main.usage.shareCardStreakOne', { count: longest })
      : t('main.usage.shareCardStreak', { count: longest });
  drawPill(ctx, W - 26, 86, streakLabel, '#f5f6f7', '#2a2b2e');

  // Activity dot panel
  drawRoundedRect(ctx, 26, 130, W - 52, 122, 16);
  ctx.fillStyle = '#fafbfc';
  ctx.fill();
  ctx.strokeStyle = '#eeeff0';
  ctx.lineWidth = 1;
  ctx.stroke();

  const levels: (0 | 1 | 2 | 3)[] = [];
  if (heatmapDays && heatmapDays.length > 0) {
    for (const day of heatmapDays.slice(-35)) {
      levels.push(day.level);
    }
  } else {
    for (const d of overview.week.days) {
      levels.push(d.chars <= 0 ? 0 : d.chars < 50 ? 1 : d.chars < 200 ? 2 : 3);
    }
  }
  while (levels.length < 35) {
    levels.unshift(0);
  }

  const levelFills = ['#ecedf0', 'rgba(255, 184, 46, 0.36)', 'rgba(255, 184, 46, 0.66)', ACCENT];
  const cols = 7;
  const rows = 5;
  const gridW = W - 52 - 56;
  const colStep = gridW / (cols - 1);
  const startX = 26 + 28;
  const startY = 148;
  const rowStep = 16;

  for (let i = 0; i < cols * rows; i += 1) {
    const col = i % cols;
    const row = Math.floor(i / cols);
    const lvl = levels[i] ?? 0;
    ctx.beginPath();
    ctx.arc(startX + col * colStep, startY + row * rowStep, 5.5, 0, Math.PI * 2);
    ctx.fillStyle = levelFills[lvl];
    ctx.fill();
  }

  // Mini legend inside dot panel
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 9px ${CARD_FONT}`;
  ctx.textAlign = 'right';
  ctx.textBaseline = 'middle';
  ctx.fillText(t('main.usage.heatmapMore'), W - 44, 236);
  [3, 2, 1].forEach((lvl, idx) => {
    ctx.beginPath();
    ctx.arc(W - 72 - idx * 12, 236, 3.8, 0, Math.PI * 2);
    ctx.fillStyle = levelFills[lvl];
    ctx.fill();
  });
  ctx.fillText(t('main.usage.heatmapLess'), W - 108, 236);

  // Footer
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillText(t('main.usage.shareCardTagStreak'), 26, 290);

  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `600 11px ${CARD_FONT}`;
  ctx.textAlign = 'right';
  ctx.fillText(
    `${formatNumber(overview.totals.asrChars, lang)} · ${getTotalCharsLabel(mode, t)}`,
    W - 26,
    290,
  );
}

function drawCompanionCard(ctx: CanvasRenderingContext2D, opts: ShareCardRenderOptions) {
  const { overview, mode, lang, t } = opts;
  const W = SHARE_CARD_LOGICAL_WIDTH;
  const H = SHARE_CARD_LOGICAL_HEIGHT;

  // Deep charcoal card with warm amber spotlight
  const bg = ctx.createLinearGradient(0, 0, W, H);
  bg.addColorStop(0, '#181a1e');
  bg.addColorStop(1, '#23262c');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);

  const glow = ctx.createRadialGradient(W - 70, 52, 8, W - 70, 52, 190);
  glow.addColorStop(0, 'rgba(255, 184, 46, 0.24)');
  glow.addColorStop(1, 'rgba(255, 184, 46, 0)');
  ctx.fillStyle = glow;
  ctx.fillRect(0, 0, W, H);

  drawBrandMark(ctx, 26, 22, t('main.windowTitle'), true);
  drawPill(
    ctx,
    W - 26,
    23,
    t('main.usage.shareCardCompanionBadge'),
    'rgba(255, 184, 46, 0.16)',
    ACCENT_ALT,
  );

  // Hero total chars
  ctx.fillStyle = '#a7a9ae';
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'top';
  ctx.fillText(getTotalCharsLabel(mode, t), 26, 72);

  ctx.fillStyle = '#ffffff';
  ctx.font = `700 40px ${NUM_FONT}`;
  ctx.textBaseline = 'top';
  ctx.fillText(formatNumber(overview.totals.asrChars, lang), 26, 92);

  // Accent bar
  drawRoundedRect(ctx, 26, 148, 38, 3, 1.5);
  ctx.fillStyle = ACCENT;
  ctx.fill();

  // Two dark stat tiles
  const tiles = [
    {
      label: t('main.usage.shareCardTotalUses'),
      value:
        overview.totals.completedCount > 0
          ? formatNumber(overview.totals.completedCount, lang)
          : '—',
    },
    {
      label: getSpeedLabel(mode, t),
      value:
        overview.totals.averageSpeedCpm > 0
          ? `${formatNumber(overview.totals.averageSpeedCpm, lang)} ${t('main.usage.speedUnit')}`
          : '—',
    },
  ];

  tiles.forEach((tile, idx) => {
    const tx = 26 + idx * 214;
    const ty = 172;
    drawRoundedRect(ctx, tx, ty, 202, 74, 14);
    ctx.fillStyle = 'rgba(255, 255, 255, 0.06)';
    ctx.fill();
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.1)';
    ctx.lineWidth = 0.8;
    ctx.stroke();

    ctx.fillStyle = '#a7a9ae';
    ctx.font = `400 11px ${CARD_FONT}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillText(tile.label, tx + 14, ty + 14);

    ctx.fillStyle = '#ffffff';
    ctx.font = `600 18px ${NUM_FONT}`;
    ctx.fillText(tile.value, tx + 14, ty + 38);
  });

  // Footer
  ctx.fillStyle = '#939599';
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillText(t('main.usage.shareCardTagCompanion'), 26, 286);

  ctx.fillStyle = ACCENT_ALT;
  ctx.font = `600 11px ${NUM_FONT}`;
  ctx.textAlign = 'right';
  ctx.fillText(formatUsageTime(overview.totals.speechDurationMs), W - 26, 286);
}

function drawHighlightsCard(ctx: CanvasRenderingContext2D, opts: ShareCardRenderOptions) {
  const { overview, mode, lang, t } = opts;
  const W = SHARE_CARD_LOGICAL_WIDTH;
  const H = SHARE_CARD_LOGICAL_HEIGHT;

  const bg = ctx.createLinearGradient(0, 0, 0, H);
  bg.addColorStop(0, '#fffcf5');
  bg.addColorStop(1, '#ffffff');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);

  drawBrandMark(ctx, 26, 22, t('main.windowTitle'), false);
  drawPill(ctx, W - 26, 23, getScopeLabel(mode, t), '#fff3db', '#b86a00');

  // Speed hero left + speed boost right
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'top';
  ctx.fillText(getSpeedLabel(mode, t), 26, 60);

  const speedVal =
    overview.totals.averageSpeedCpm > 0
      ? formatNumber(overview.totals.averageSpeedCpm, lang)
      : '—';
  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `700 32px ${NUM_FONT}`;
  ctx.textBaseline = 'alphabetic';
  ctx.fillText(speedVal, 26, 110);

  if (overview.totals.averageSpeedCpm > 0) {
    const sw = ctx.measureText(speedVal).width;
    ctx.fillStyle = TEXT_SECONDARY;
    ctx.font = `600 12px ${CARD_FONT}`;
    ctx.fillText(t('main.usage.speedUnit'), 26 + sw + 6, 108);
  }

  // Right KPI pair
  ctx.textAlign = 'right';
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 10px ${CARD_FONT}`;
  ctx.fillText(t('main.usage.speedBoostLabel'), W - 26, 72);
  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `700 18px ${NUM_FONT}`;
  ctx.fillText(
    overview.totals.speedImprovementPercent > 0
      ? `+${overview.totals.speedImprovementPercent}%`
      : '—',
    W - 26,
    98,
  );

  // 7-day rounded column chart
  drawRoundedRect(ctx, 26, 128, W - 52, 126, 16);
  ctx.fillStyle = '#ffffff';
  ctx.fill();
  ctx.strokeStyle = DIVIDER;
  ctx.lineWidth = 0.8;
  ctx.stroke();

  const days = overview.week.days.slice(-7);
  const maxChars = Math.max(1, ...days.map((d) => d.chars));
  const chartLeft = 50;
  const chartWidth = W - 100;
  const barWidth = 24;
  const step = days.length > 1 ? (chartWidth - barWidth) / (days.length - 1) : 0;
  const baseY = 224;
  const maxBarH = 66;

  days.forEach((day, idx) => {
    const bx = chartLeft + idx * step;
    const ratio = day.chars > 0 ? Math.max(0.14, day.chars / maxChars) : 0;
    const bh = ratio > 0 ? Math.round(ratio * maxBarH) : 6;
    drawRoundedRect(ctx, bx, baseY - bh, barWidth, bh, 6);
    ctx.fillStyle = day.chars > 0 ? ACCENT : '#f2f3f5';
    ctx.fill();

    ctx.fillStyle = TEXT_SECONDARY;
    ctx.font = `500 9px ${NUM_FONT}`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    ctx.fillText(day.date.slice(5), bx + barWidth / 2, baseY + 7);
  });

  // Footer
  ctx.fillStyle = TEXT_SECONDARY;
  ctx.font = `400 11px ${CARD_FONT}`;
  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillText(t('main.usage.shareCardTagHighlights'), 26, 290);

  ctx.fillStyle = TEXT_PRIMARY;
  ctx.font = `600 11px ${NUM_FONT}`;
  ctx.textAlign = 'right';
  ctx.fillText(
    `${formatNumber(overview.week.asrChars, lang)} · ${t('main.usage.weeklyCharsLabel')}`,
    W - 26,
    290,
  );
}

/**
 * Renders one of the 4 usage share card styles onto a 2x HiDPI 468x325 canvas.
 * Returns false if 2D context is unavailable (for example in a headless test DOM).
 */
export function renderShareCardToCanvas(
  canvas: HTMLCanvasElement,
  opts: ShareCardRenderOptions,
): boolean {
  canvas.width = SHARE_CARD_LOGICAL_WIDTH * SHARE_CARD_SCALE;
  canvas.height = SHARE_CARD_LOGICAL_HEIGHT * SHARE_CARD_SCALE;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return false;
  }

  ctx.save();
  ctx.scale(SHARE_CARD_SCALE, SHARE_CARD_SCALE);

  // Outer clip with 18px radius so exported PNG has clean rounded corners
  drawRoundedRect(ctx, 0, 0, SHARE_CARD_LOGICAL_WIDTH, SHARE_CARD_LOGICAL_HEIGHT, 18);
  ctx.clip();

  switch (opts.style) {
    case 'speed':
      drawSpeedCard(ctx, opts);
      break;
    case 'streak':
      drawStreakCard(ctx, opts);
      break;
    case 'companion':
      drawCompanionCard(ctx, opts);
      break;
    case 'highlights':
      drawHighlightsCard(ctx, opts);
      break;
  }

  ctx.restore();
  return true;
}

/**
 * Builds a plain-text usage summary for clipboard fallback when image copy is unavailable.
 */
export function buildShareSummaryText(opts: Omit<ShareCardRenderOptions, 'style'>): string {
  const { overview, mode, lang, t } = opts;
  const scopeLabel = getScopeLabel(mode, t);
  const lines = [
    `${t('main.windowTitle')} · ${scopeLabel}`,
    `${t('main.usage.weeklyCharsLabel')}: ${formatNumber(overview.week.asrChars, lang)}`,
    `${getTotalCharsLabel(mode, t)}: ${formatNumber(overview.totals.asrChars, lang)}`,
    `${getSpeedLabel(mode, t)}: ${
      overview.totals.averageSpeedCpm > 0
        ? `${formatNumber(overview.totals.averageSpeedCpm, lang)} ${t('main.usage.speedUnit')}`
        : '—'
    }`,
    `${t('main.usage.durationLabel')}: ${formatUsageTime(overview.totals.speechDurationMs)}`,
    `${t('main.usage.usesLabel')}: ${formatNumber(overview.totals.completedCount, lang)}`,
  ];
  return lines.join('\n');
}
