import { useCallback, useEffect, useRef, useState } from 'react';
import { Copy, Download } from 'lucide-react';
import type { HeatmapDay, Mode, UsageOverview } from '../../../types/ipc';
import { useI18n } from '../../../i18n';
import { copyTextToClipboard } from '../types';
import {
  buildShareSummaryText,
  renderShareCardToCanvas,
  SHARE_CARD_STYLES,
} from '../shareCardCanvas';

export interface ShareCardModalProps {
  open: boolean;
  onClose: () => void;
  overview: UsageOverview;
  mode: 'all' | Mode;
  heatmapDays?: readonly HeatmapDay[];
  onNotify: (tone: 'success' | 'info' | 'error', text: string) => void;
}

function ShareChevronIcon({ direction }: { direction: 'prev' | 'next' }) {
  return (
    <svg
      width="6"
      height="11"
      viewBox="0 0 6 11"
      fill="none"
      aria-hidden="true"
      className={direction === 'next' ? 'vd-share__chevron is-next' : 'vd-share__chevron'}
    >
      <path
        d="M5.25 1L1 5.5L5.25 10"
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function ShareCardModal({
  open,
  onClose,
  overview,
  mode,
  heatmapDays,
  onNotify,
}: ShareCardModalProps) {
  const { t, lang } = useI18n();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [styleIndex, setStyleIndex] = useState(0);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const activeStyle = SHARE_CARD_STYLES[styleIndex] ?? SHARE_CARD_STYLES[0];

  const handleClose = useCallback(() => {
    setStyleIndex(0);
    onClose();
  }, [onClose]);

  const stepStyle = useCallback((delta: -1 | 1) => {
    setStyleIndex((prev) => (prev + delta + SHARE_CARD_STYLES.length) % SHARE_CARD_STYLES.length);
  }, []);

  // Keyboard shortcuts: Escape to close, Left/Right arrows to switch card styles
  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        handleClose();
      } else if (event.key === 'ArrowLeft') {
        event.preventDefault();
        stepStyle(-1);
      } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        stepStyle(1);
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [open, handleClose, stepStyle]);

  // Render preview image whenever modal is open or style/data/lang changes
  useEffect(() => {
    if (!open) {
      return;
    }
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const painted = renderShareCardToCanvas(canvas, {
      overview,
      mode,
      style: activeStyle,
      lang,
      t,
      heatmapDays,
    });
    if (!painted) {
      setPreviewUrl(null);
      return;
    }
    try {
      const url = canvas.toDataURL('image/png');
      setPreviewUrl(url || null);
    } catch {
      setPreviewUrl(null);
      onNotify('error', t('main.usage.shareRenderFailed'));
    }
  }, [open, overview, mode, activeStyle, lang, t, heatmapDays, onNotify]);

  if (!open) {
    return null;
  }

  const handleDownload = () => {
    const canvas = canvasRef.current;
    if (!canvas || busy) {
      return;
    }
    setBusy(true);
    try {
      renderShareCardToCanvas(canvas, {
        overview,
        mode,
        style: activeStyle,
        lang,
        t,
        heatmapDays,
      });
      const dataUrl = canvas.toDataURL('image/png');
      const link = document.createElement('a');
      link.download = `voicedictation-usage-${activeStyle}.png`;
      link.href = dataUrl;
      document.body.appendChild(link);
      link.click();
      document.body.removeChild(link);
      onNotify('success', t('main.usage.shareSaved'));
    } catch {
      onNotify('error', t('main.usage.shareSaveFailed'));
    } finally {
      setBusy(false);
    }
  };

  const handleCopyImage = async () => {
    const canvas = canvasRef.current;
    if (!canvas || busy) {
      return;
    }
    setBusy(true);

    const copySummaryInstead = async () => {
      const summary = buildShareSummaryText({ overview, mode, lang, t, heatmapDays });
      const copiedText = await copyTextToClipboard(summary);
      if (copiedText) {
        onNotify('info', t('main.usage.shareCopiedText'));
      } else {
        onNotify('error', t('main.usage.shareCopyFailed'));
      }
    };

    try {
      const painted = renderShareCardToCanvas(canvas, {
        overview,
        mode,
        style: activeStyle,
        lang,
        t,
        heatmapDays,
      });
      if (!painted) {
        // No 2D context: export the statistics summary as text instead.
        await copySummaryInstead();
        return;
      }

      const blob = await new Promise<Blob | null>((resolve) => {
        if (typeof canvas.toBlob === 'function') {
          canvas.toBlob((result) => resolve(result), 'image/png');
        } else {
          resolve(null);
        }
      });

      const canWriteImage =
        blob !== null &&
        typeof ClipboardItem !== 'undefined' &&
        typeof navigator !== 'undefined' &&
        typeof navigator.clipboard?.write === 'function';

      if (canWriteImage && blob) {
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
        onNotify('success', t('main.usage.shareCopiedImage'));
        return;
      }

      await copySummaryInstead();
    } catch {
      await copySummaryInstead();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="vd-share-overlay"
      data-testid="share-card-overlay"
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          handleClose();
        }
      }}
    >
      <div
        className="vd-share-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={t('main.usage.shareTitle')}
      >
        <canvas ref={canvasRef} className="vd-share__canvas-hidden" aria-hidden="true" />

        <div className="vd-share__bar">
          <button
            type="button"
            className="vd-share__close"
            data-testid="share-card-close"
            aria-label={t('common.close')}
            title={t('common.close')}
            onClick={handleClose}
          />
        </div>

        <div className="vd-share__stage">
          <button
            type="button"
            className="vd-share__nav vd-share__nav--prev"
            data-testid="share-card-prev"
            aria-label={t('main.usage.sharePrev')}
            title={t('main.usage.sharePrev')}
            onClick={() => stepStyle(-1)}
          >
            <ShareChevronIcon direction="prev" />
          </button>

          {previewUrl ? (
            <img
              src={previewUrl}
              alt={t('main.usage.sharePreviewAlt')}
              className="vd-share__preview"
              data-testid="share-card-preview"
              data-style={activeStyle}
            />
          ) : (
            <div
              className="vd-share__preview vd-share__skeleton"
              data-testid="share-card-preview"
              data-style={activeStyle}
              role="img"
              aria-label={t('main.usage.sharePreviewAlt')}
            />
          )}

          <button
            type="button"
            className="vd-share__nav vd-share__nav--next"
            data-testid="share-card-next"
            aria-label={t('main.usage.shareNext')}
            title={t('main.usage.shareNext')}
            onClick={() => stepStyle(1)}
          >
            <ShareChevronIcon direction="next" />
          </button>
        </div>

        <div className="vd-share__controls">
          <div
            className="vd-share__dots"
            role="tablist"
            aria-label={t('main.usage.shareStyleGroup')}
          >
            {SHARE_CARD_STYLES.map((style, index) => (
              <button
                key={style}
                type="button"
                role="tab"
                aria-selected={index === styleIndex}
                aria-label={t('main.usage.shareStyleDot', { index: index + 1 })}
                title={t('main.usage.shareStyleDot', { index: index + 1 })}
                className={`vd-share__dot${index === styleIndex ? ' is-active' : ''}`}
                data-testid={`share-card-dot-${index}`}
                onClick={() => setStyleIndex(index)}
              />
            ))}
          </div>

          <div className="vd-share__actions">
            <button
              type="button"
              className="vd-share__action-btn"
              disabled={busy}
              data-testid="share-card-download-btn"
              onClick={handleDownload}
            >
              <Download size={16} strokeWidth={1.75} aria-hidden="true" />
              <span>{t('main.usage.shareSaveImage')}</span>
            </button>
            <button
              type="button"
              className="vd-share__action-btn"
              disabled={busy}
              data-testid="share-card-copy-btn"
              onClick={() => void handleCopyImage()}
            >
              <Copy size={16} strokeWidth={1.75} aria-hidden="true" />
              <span>{t('main.usage.shareCopyImage')}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
