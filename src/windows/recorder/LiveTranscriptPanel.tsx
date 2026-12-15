import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type UIEvent,
} from 'react';
import { useI18n } from '../../i18n';
import type { Mode } from '../../types/ipc';

const LINE_HEIGHT = 20;
const MAX_LINES = 3;
const TYPEWRITER_STEP_MS = 24;
const MAX_CHARS_PER_STEP = 6;
/** Newest characters kept as individual spans so each one can run its ink fade. */
const INK_TAIL = 24;

function motionReduced(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/**
 * Typewriter: reveals `target` a few characters per step instead of all at once.
 * Shortened or rewritten text is shown immediately.
 */
function useTypewriterCount(target: string): number {
  const [count, setCount] = useState(() => target.length);
  const countRef = useRef(target.length);

  useEffect(() => {
    const showAll = () => {
      countRef.current = target.length;
      setCount(target.length);
    };

    const step = () => {
      const remaining = target.length - countRef.current;
      if (remaining <= 0) {
        return;
      }
      const advance = Math.min(
        MAX_CHARS_PER_STEP,
        Math.max(1, Math.ceil(remaining / 4)),
      );
      countRef.current = Math.min(target.length, countRef.current + advance);
      setCount(countRef.current);
    };

    if (
      countRef.current > target.length ||
      motionReduced() ||
      (typeof document !== 'undefined' && document.hidden)
    ) {
      showAll();
      return;
    }

    step();
    if (countRef.current >= target.length) {
      return;
    }

    const timer = setInterval(() => {
      step();
      if (countRef.current >= target.length) {
        clearInterval(timer);
      }
    }, TYPEWRITER_STEP_MS);

    return () => {
      clearInterval(timer);
    };
  }, [target]);

  return Math.min(count, target.length);
}

export interface LiveTranscriptPanelProps {
  mode: Mode;
  transcript: string;
  translatePreview: string;
  /** True during the last-minute countdown; the 3-line preview then keeps extra room. */
  durationWarning?: boolean;
  /** Placed at the top of the preview (the translate target language bar). */
  children?: ReactNode;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
}

export function LiveTranscriptPanel({
  mode,
  transcript,
  translatePreview,
  durationWarning = false,
  children = null,
  onPointerEnter,
  onPointerLeave,
}: LiveTranscriptPanelProps) {
  const { t } = useI18n();
  const text = mode === 'translate' ? translatePreview : transcript;
  const count = useTypewriterCount(text);

  const viewportRef = useRef<HTMLDivElement | null>(null);
  const textRef = useRef<HTMLParagraphElement | null>(null);
  const followRef = useRef(true);
  const [lines, setLines] = useState(1);

  useLayoutEffect(() => {
    const el = textRef.current;
    if (!el) {
      return;
    }

    const measure = () => {
      const next = Math.min(
        MAX_LINES,
        Math.max(1, Math.round(el.getBoundingClientRect().height / LINE_HEIGHT)),
      );
      setLines((prev) => (prev === next ? prev : next));
    };

    measure();

    if (typeof ResizeObserver === 'undefined') {
      return;
    }
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, []);

  // Keep the newest text in view unless the user scrolled up on purpose.
  const handleScroll = (event: UIEvent<HTMLDivElement>) => {
    const el = event.currentTarget;
    followRef.current = el.scrollHeight - el.scrollTop - el.clientHeight <= 16;
  };

  useEffect(() => {
    const el = viewportRef.current;
    if (!el || !followRef.current) {
      return;
    }
    const maxHeight = MAX_LINES * LINE_HEIGHT;
    if (el.scrollHeight <= maxHeight + 2) {
      el.scrollTop = 0;
    } else {
      el.scrollTop = el.scrollHeight;
    }
  }, [count, lines]);

  if (text.length === 0) {
    return null;
  }

  const tailStart = Math.max(0, count - INK_TAIL);
  const tail = text.slice(tailStart, count);

  return (
    <section
      className={[
        'vd-live-panel',
        `vd-live-panel--${mode}`,
        children ? 'vd-live-panel--with-target' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      aria-label={t('recorder.preview.transcriptLabel')}
      data-testid="recorder-live-preview"
      data-mode={mode}
      data-recorder-hit-region=""
      data-transcript-lines={lines}
      data-transcript-expanding="true"
      data-duration-warning={durationWarning ? 'true' : 'false'}
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
    >
      {children}
      <div ref={viewportRef} className="vd-live-panel__viewport" onScroll={handleScroll}>
        <p ref={textRef} className="vd-live-panel__text">
          {text.slice(0, tailStart)}
          {Array.from(tail).map((char, index) => (
            <span key={tailStart + index} className="vd-ink">
              {char}
            </span>
          ))}
        </p>
      </div>
    </section>
  );
}
