import { Pause, Play, RotateCcw, Square, Volume2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ChangeEvent } from 'react';
import {
  on,
  openWindowsMicrophoneSettings,
  readMicTestAudio,
  startMicTest,
  stopMicTest,
} from '../bridge';
import { useI18n } from '../i18n';
import type { MicTestUpdatePayload } from '../types/ipc';
import { computePlaybackGain } from './micTestPlayback';
import './MicTestPanel.css';

export type MicTestPanelVariant = 'dialog' | 'onboarding';

export interface MicTestPanelProps {
  deviceId: string | null;
  onResult?: (passed: boolean) => void;
  variant?: MicTestPanelVariant;
  className?: string;
  'data-testid'?: string;
}

type MicTestPhase = 'idle' | 'starting' | 'recording' | 'done' | 'noSignal' | 'error';

const WAVEFORM_BAR_COUNT = 32;
const MAX_DURATION_MS = 10_000;
const NO_VOICE_TIMEOUT_MS = 5_000;
const RING_RADIUS = 26;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

interface WindowWithWebkitAudioContext extends Window {
  webkitAudioContext?: typeof AudioContext;
}

function getAudioContextCtor(): typeof AudioContext | null {
  if (typeof window === 'undefined') {
    return null;
  }
  if (typeof window.AudioContext === 'function') {
    return window.AudioContext;
  }
  const webkit = (window as WindowWithWebkitAudioContext).webkitAudioContext;
  return typeof webkit === 'function' ? webkit : null;
}

function createInitialWaveform(): number[] {
  return Array.from({ length: WAVEFORM_BAR_COUNT }, () => 0.08);
}

function clampUnit(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.min(1, value));
}

function formatMicTestTime(ms: number): string {
  const clampedSec = Math.max(0, Math.floor(ms / 1000));
  const mins = Math.floor(clampedSec / 60);
  const secs = clampedSec % 60;
  return `${mins}:${String(secs).padStart(2, '0')}`;
}

export function MicTestPanel({
  deviceId,
  onResult,
  variant = 'dialog',
  className,
  'data-testid': dataTestId = 'mic-test-panel',
}: MicTestPanelProps) {
  const { t } = useI18n();

  const [phase, setPhase] = useState<MicTestPhase>('idle');
  const [level, setLevel] = useState(0);
  const [waveform, setWaveform] = useState<number[]>(createInitialWaveform);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [hasDetectedVoice, setHasDetectedVoice] = useState(false);
  const [noVoiceWarning, setNoVoiceWarning] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  // Playback state
  const [audioPath, setAudioPath] = useState<string | null>(null);
  const [audioLoading, setAudioLoading] = useState(false);
  const [audioError, setAudioError] = useState<string | null>(null);
  const [playbackSupported, setPlaybackSupported] = useState(true);
  const [playbackReady, setPlaybackReady] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [durationSec, setDurationSec] = useState(0);
  const [currentTimeSec, setCurrentTimeSec] = useState(0);

  // Mutable runtime refs (only mutated inside effects & event callbacks)
  const mountedRef = useRef(true);
  const isRecordingRef = useRef(false);
  const stoppingRef = useRef(false);
  const everHadVoiceRef = useRef(false);
  const reportedPassRef = useRef(false);
  const noVoiceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onResultRef = useRef(onResult);

  const audioCtxRef = useRef<AudioContext | null>(null);
  const audioBufferRef = useRef<AudioBuffer | null>(null);
  const sourceNodeRef = useRef<AudioBufferSourceNode | null>(null);
  const gainNodeRef = useRef<GainNode | null>(null);
  const playbackTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const playbackOffsetRef = useRef(0);
  const playbackStartCtxTimeRef = useRef(0);
  const audioLoadSeqRef = useRef(0);

  useEffect(() => {
    onResultRef.current = onResult;
  }, [onResult]);

  const clearNoVoiceTimer = useCallback(() => {
    if (noVoiceTimerRef.current !== null) {
      clearTimeout(noVoiceTimerRef.current);
      noVoiceTimerRef.current = null;
    }
  }, []);

  const stopPlaybackLoop = useCallback(() => {
    if (playbackTimerRef.current !== null) {
      clearInterval(playbackTimerRef.current);
      playbackTimerRef.current = null;
    }
  }, []);

  const stopActiveSource = useCallback(() => {
    stopPlaybackLoop();
    const node = sourceNodeRef.current;
    sourceNodeRef.current = null;
    const gain = gainNodeRef.current;
    gainNodeRef.current = null;
    if (node) {
      node.onended = null;
      try {
        node.stop();
      } catch {
        // Ignore InvalidStateError if already stopped.
      }
      try {
        node.disconnect();
      } catch {
        // Ignore disconnect errors during teardown.
      }
    }
    if (gain) {
      try {
        gain.disconnect();
      } catch {
        // Ignore disconnect errors during teardown.
      }
    }
  }, [stopPlaybackLoop]);

  const resetPlayback = useCallback(() => {
    audioLoadSeqRef.current += 1;
    stopActiveSource();
    audioBufferRef.current = null;
    playbackOffsetRef.current = 0;
    setAudioPath(null);
    setAudioLoading(false);
    setAudioError(null);
    setPlaybackReady(false);
    setPlaying(false);
    setDurationSec(0);
    setCurrentTimeSec(0);
  }, [stopActiveSource]);

  const loadAudioForPlayback = useCallback(
    async (path: string) => {
      const seq = audioLoadSeqRef.current + 1;
      audioLoadSeqRef.current = seq;
      stopActiveSource();
      audioBufferRef.current = null;
      playbackOffsetRef.current = 0;
      setAudioPath(path);
      setAudioError(null);
      setPlaybackReady(false);
      setPlaying(false);
      setCurrentTimeSec(0);
      setDurationSec(0);

      const AudioCtx = getAudioContextCtor();
      if (!AudioCtx) {
        setPlaybackSupported(false);
        setAudioLoading(false);
        return;
      }

      setPlaybackSupported(true);
      setAudioLoading(true);

      try {
        const result = await readMicTestAudio({ path });
        if (!mountedRef.current || audioLoadSeqRef.current !== seq) {
          return;
        }

        let ctx = audioCtxRef.current;
        if (!ctx || ctx.state === 'closed') {
          ctx = new AudioCtx();
          audioCtxRef.current = ctx;
        }

        const wavBuffer = Uint8Array.from(result.bytes).buffer;
        const decoded = await ctx.decodeAudioData(wavBuffer);
        if (!mountedRef.current || audioLoadSeqRef.current !== seq) {
          return;
        }

        audioBufferRef.current = decoded;
        setDurationSec(decoded.duration);
        setCurrentTimeSec(0);
        setPlaybackReady(true);
        setAudioLoading(false);
      } catch {
        if (!mountedRef.current || audioLoadSeqRef.current !== seq) {
          return;
        }
        setAudioLoading(false);
        setPlaybackReady(false);
        setAudioError(t('common.micTest.errorAudio'));
      }
    },
    [stopActiveSource, t],
  );

  // Subscribe to mic-test:update IPC events
  useEffect(() => {
    const handleUpdate = (payload: MicTestUpdatePayload) => {
      if (!mountedRef.current) {
        return;
      }

      if (payload.hasVoice) {
        everHadVoiceRef.current = true;
        clearNoVoiceTimer();
        setHasDetectedVoice(true);
        setNoVoiceWarning(false);
        if (!reportedPassRef.current) {
          reportedPassRef.current = true;
          onResultRef.current?.(true);
        }
      }

      if (payload.state === 'recording') {
        isRecordingRef.current = true;
        const clampedLevel = clampUnit(payload.level);
        const clampedElapsed = Math.min(MAX_DURATION_MS, Math.max(0, payload.elapsedMs));
        setPhase('recording');
        setLevel(clampedLevel);
        setElapsedMs(clampedElapsed);
        setWaveform((prev) => [...prev.slice(1), Math.max(0.08, clampedLevel)]);

        if (!everHadVoiceRef.current && clampedElapsed >= NO_VOICE_TIMEOUT_MS) {
          setNoVoiceWarning(true);
        }

        if (clampedElapsed >= MAX_DURATION_MS && !stoppingRef.current) {
          stoppingRef.current = true;
          void stopMicTest().catch(() => {});
        }
        return;
      }

      clearNoVoiceTimer();
      isRecordingRef.current = false;
      stoppingRef.current = false;
      setLevel(0);

      if (payload.state === 'done') {
        setElapsedMs(Math.min(MAX_DURATION_MS, Math.max(0, payload.elapsedMs)));
        setPhase('done');
        if (!everHadVoiceRef.current && !payload.hasVoice) {
          setNoVoiceWarning(true);
        }
        if (payload.audioPath) {
          void loadAudioForPlayback(payload.audioPath);
        }
        return;
      }

      if (payload.state === 'noSignal') {
        setElapsedMs(Math.min(MAX_DURATION_MS, Math.max(0, payload.elapsedMs)));
        setPhase('noSignal');
        setNoVoiceWarning(true);
        if (!reportedPassRef.current) {
          onResultRef.current?.(false);
        }
        return;
      }

      if (payload.state === 'error') {
        setPhase('error');
        setErrorMessage(t('common.micTest.errorStart'));
        if (!reportedPassRef.current) {
          onResultRef.current?.(false);
        }
      }
    };

    const unlisten = on('mic-test:update', handleUpdate);
    return () => {
      unlisten();
    };
  }, [clearNoVoiceTimer, loadAudioForPlayback, t]);

  // Abort active mic test when window loses focus (spec §6.9)
  useEffect(() => {
    const handleWindowBlur = () => {
      if (isRecordingRef.current && !stoppingRef.current) {
        stoppingRef.current = true;
        void stopMicTest().catch(() => {});
      }
    };
    window.addEventListener('blur', handleWindowBlur);
    return () => {
      window.removeEventListener('blur', handleWindowBlur);
    };
  }, []);

  // Stop any running capture or playback if deviceId changes
  const prevDeviceIdRef = useRef<string | null>(deviceId);
  useEffect(() => {
    if (prevDeviceIdRef.current === deviceId) {
      return;
    }
    prevDeviceIdRef.current = deviceId;
    clearNoVoiceTimer();
    stopActiveSource();
    if (isRecordingRef.current) {
      isRecordingRef.current = false;
      stoppingRef.current = false;
      void stopMicTest().catch(() => {});
    }
    audioBufferRef.current = null;
    playbackOffsetRef.current = 0;
  }, [deviceId, clearNoVoiceTimer, stopActiveSource]);

  // Full cleanup on unmount
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      clearNoVoiceTimer();
      stopActiveSource();
      if (audioCtxRef.current) {
        const ctx = audioCtxRef.current;
        audioCtxRef.current = null;
        if (typeof ctx.close === 'function' && ctx.state !== 'closed') {
          void ctx.close().catch(() => {});
        }
      }
      if (isRecordingRef.current) {
        isRecordingRef.current = false;
        void stopMicTest().catch(() => {});
      }
    };
  }, [clearNoVoiceTimer, stopActiveSource]);

  const handleStart = async () => {
    clearNoVoiceTimer();
    resetPlayback();
    setErrorMessage(null);
    setNoVoiceWarning(false);
    setHasDetectedVoice(false);
    setElapsedMs(0);
    setLevel(0);
    setWaveform(createInitialWaveform());
    everHadVoiceRef.current = false;
    stoppingRef.current = false;
    isRecordingRef.current = true;
    setPhase('starting');

    noVoiceTimerRef.current = setTimeout(() => {
      if (mountedRef.current && isRecordingRef.current && !everHadVoiceRef.current) {
        setNoVoiceWarning(true);
      }
    }, NO_VOICE_TIMEOUT_MS);

    try {
      await startMicTest({ deviceId });
      if (mountedRef.current && isRecordingRef.current) {
        setPhase((prev) => (prev === 'starting' ? 'recording' : prev));
      }
    } catch {
      clearNoVoiceTimer();
      isRecordingRef.current = false;
      if (mountedRef.current) {
        setPhase('error');
        setErrorMessage(t('common.micTest.errorStart'));
      }
    }
  };

  const handleStop = () => {
    if (!isRecordingRef.current || stoppingRef.current) {
      return;
    }
    stoppingRef.current = true;
    void stopMicTest().catch(() => {
      if (mountedRef.current) {
        stoppingRef.current = false;
        isRecordingRef.current = false;
        setPhase('error');
        setErrorMessage(t('common.micTest.errorStart'));
      }
    });
  };

  const startPlaybackFrom = useCallback(
    async (offsetSec: number) => {
      const ctx = audioCtxRef.current;
      const buffer = audioBufferRef.current;
      if (!ctx || !buffer) {
        return;
      }

      stopActiveSource();

      if (ctx.state === 'suspended' && typeof ctx.resume === 'function') {
        try {
          await ctx.resume();
        } catch {
          // Proceed even if resume rejects in a restricted test context.
        }
      }

      if (!mountedRef.current) {
        return;
      }

      const safeDuration = Math.max(0, buffer.duration);
      const startOffset =
        offsetSec >= safeDuration - 0.01 ? 0 : Math.max(0, Math.min(offsetSec, safeDuration));

      const source = ctx.createBufferSource();
      source.buffer = buffer;
      const gain = ctx.createGain();
      gain.gain.value = computePlaybackGain(buffer);
      source.connect(gain);
      gain.connect(ctx.destination);
      sourceNodeRef.current = source;
      gainNodeRef.current = gain;
      playbackOffsetRef.current = startOffset;
      playbackStartCtxTimeRef.current = ctx.currentTime;

      source.onended = () => {
        if (sourceNodeRef.current !== source) {
          return;
        }
        sourceNodeRef.current = null;
        stopPlaybackLoop();
        playbackOffsetRef.current = 0;
        if (mountedRef.current) {
          setPlaying(false);
          setCurrentTimeSec(0);
        }
      };

      setCurrentTimeSec(startOffset);
      setPlaying(true);
      source.start(0, startOffset);

      playbackTimerRef.current = setInterval(() => {
        const activeCtx = audioCtxRef.current;
        const activeBuf = audioBufferRef.current;
        if (!activeCtx || !activeBuf || !mountedRef.current) {
          return;
        }
        const elapsed = activeCtx.currentTime - playbackStartCtxTimeRef.current;
        const nextPos = Math.min(activeBuf.duration, playbackOffsetRef.current + Math.max(0, elapsed));
        setCurrentTimeSec(nextPos);
      }, 50);
    },
    [stopActiveSource, stopPlaybackLoop],
  );

  const pausePlayback = useCallback(() => {
    const ctx = audioCtxRef.current;
    const buffer = audioBufferRef.current;
    if (ctx && buffer) {
      const elapsed = Math.max(0, ctx.currentTime - playbackStartCtxTimeRef.current);
      const nextPos = Math.min(buffer.duration, playbackOffsetRef.current + elapsed);
      playbackOffsetRef.current = nextPos;
      setCurrentTimeSec(nextPos);
    }
    stopActiveSource();
    setPlaying(false);
  }, [stopActiveSource]);

  const handleTogglePlay = () => {
    if (!playbackSupported || !playbackReady) {
      return;
    }
    if (playing) {
      pausePlayback();
    } else {
      void startPlaybackFrom(playbackOffsetRef.current);
    }
  };

  const handleSeek = (event: ChangeEvent<HTMLInputElement>) => {
    const nextValue = Number(event.target.value);
    if (!Number.isFinite(nextValue)) {
      return;
    }
    const clamped = Math.max(0, Math.min(durationSec, nextValue));
    playbackOffsetRef.current = clamped;
    setCurrentTimeSec(clamped);
    if (playing) {
      void startPlaybackFrom(clamped);
    }
  };

  const handleOpenSystemSettings = () => {
    void openWindowsMicrophoneSettings().catch(() => {});
  };

  const isCapturing = phase === 'starting' || phase === 'recording';
  const progressFraction = Math.min(1, Math.max(0, elapsedMs / MAX_DURATION_MS));
  const ringOffset = RING_CIRCUMFERENCE * (1 - progressFraction);
  const volumePercent = Math.round(clampUnit(level) * 100);
  const seekPercent = durationSec > 0 ? Math.min(100, (currentTimeSec / durationSec) * 100) : 0;

  const headingText = (() => {
    if (phase === 'starting') {
      return t('common.micTest.titleConnecting');
    }
    if (phase === 'recording') {
      return t('common.micTest.titleRecording');
    }
    if (phase === 'done') {
      return variant === 'onboarding' && hasDetectedVoice
        ? t('common.micTest.titleDoneOnboarding')
        : t('common.micTest.titleDone');
    }
    return t('common.micTest.titleIdle');
  })();

  const classes = ['vd-mic-test', `vd-mic-test--${variant}`, className].filter(Boolean).join(' ');

  return (
    <div className={classes} data-phase={phase} data-testid={dataTestId}>
      <div className="vd-mic-test__intro">
        <h3 className="vd-mic-test__title">{headingText}</h3>
      </div>

      {/* Live waveform visualization driven by level */}
      <div
        className="vd-mic-test__wave"
        role="img"
        aria-label={t('common.micTest.waveformLabel')}
        data-testid="mic-test-waveform"
      >
        {waveform.map((sample, idx) => (
          <span
            key={idx}
            className={`vd-mic-test__bar${isCapturing && sample > 0.1 ? ' is-active' : ''}`}
            style={{ height: `${Math.round(Math.max(8, Math.min(100, sample * 100)))}%` }}
          />
        ))}
      </div>

      {/* Volume meter & elapsed time row */}
      <div className="vd-mic-test__status-row">
        <div
          className="vd-mic-test__meter"
          role="meter"
          aria-label={t('common.micTest.volumeLabel')}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={volumePercent}
          data-testid="mic-test-volume-bar"
        >
          <Volume2 size={13} className="vd-mic-test__meter-icon" aria-hidden="true" />
          <div className="vd-mic-test__meter-track">
            <div
              className="vd-mic-test__meter-fill"
              style={{ width: `${volumePercent}%` }}
            />
          </div>
        </div>
        <span className="vd-mic-test__timing" data-testid="mic-test-elapsed">
          {formatMicTestTime(elapsedMs)}
        </span>
      </div>

      {/* Primary start / circular stop control with 10s progress ring */}
      <div className="vd-mic-test__action-zone">
        {isCapturing ? (
          <div className="vd-mic-test__stop-wrap">
            <svg
              className="vd-mic-test__progress-ring"
              width="56"
              height="56"
              viewBox="0 0 56 56"
              aria-hidden="true"
            >
              <circle
                className="vd-mic-test__ring-track"
                cx="28"
                cy="28"
                r={RING_RADIUS}
                fill="none"
                strokeWidth="1.5"
              />
              <circle
                className="vd-mic-test__ring-fill"
                cx="28"
                cy="28"
                r={RING_RADIUS}
                fill="none"
                strokeWidth="1.5"
                strokeLinecap="round"
                strokeDasharray={RING_CIRCUMFERENCE}
                strokeDashoffset={ringOffset}
              />
            </svg>
            <button
              type="button"
              className="vd-mic-test__stop-btn"
              onClick={handleStop}
              aria-label={t('common.micTest.stop')}
              title={t('common.micTest.stop')}
              data-testid="mic-test-stop-btn"
            >
              <Square size={14} fill="currentColor" strokeWidth={0} aria-hidden="true" />
            </button>
          </div>
        ) : (
          <button
            type="button"
            className="vd-mic-test__start-btn"
            onClick={() => void handleStart()}
            data-testid="mic-test-start-btn"
          >
            {phase === 'done' || phase === 'noSignal' ? (
              <>
                <RotateCcw size={13} aria-hidden="true" />
                <span>{t('common.micTest.retest')}</span>
              </>
            ) : (
              <span>{t('common.micTest.start')}</span>
            )}
          </button>
        )}
      </div>

      {/* Playback row after done with audioPath */}
      {phase === 'done' && audioPath ? (
        <div className="vd-mic-test__player" data-testid="mic-test-player">
          <button
            type="button"
            className="vd-mic-test__play-btn"
            onClick={handleTogglePlay}
            disabled={!playbackSupported || !playbackReady || audioLoading}
            aria-label={playing ? t('common.micTest.pause') : t('common.micTest.play')}
            title={
              !playbackSupported
                ? t('common.micTest.playbackUnsupported')
                : playing
                  ? t('common.micTest.pause')
                  : t('common.micTest.play')
            }
            data-testid="mic-test-play-btn"
          >
            {playing ? (
              <Pause size={15} fill="currentColor" strokeWidth={0} aria-hidden="true" />
            ) : (
              <Play size={15} fill="currentColor" strokeWidth={0} aria-hidden="true" />
            )}
          </button>

          <input
            type="range"
            className="vd-mic-test__slider"
            min={0}
            max={durationSec > 0 ? durationSec : 1}
            step={0.01}
            value={Math.min(currentTimeSec, durationSec > 0 ? durationSec : 1)}
            disabled={!playbackSupported || !playbackReady || audioLoading}
            onChange={handleSeek}
            aria-label={t('common.micTest.seek')}
            title={!playbackSupported ? t('common.micTest.playbackUnsupported') : undefined}
            style={{
              background: `linear-gradient(to right, var(--mic-accent) ${seekPercent}%, var(--app-border-strong) ${seekPercent}%)`,
            }}
            data-testid="mic-test-seek-slider"
          />

          <span className="vd-mic-test__timing" data-testid="mic-test-playback-time">
            {audioLoading
              ? '...'
              : formatMicTestTime(
                  playing || currentTimeSec > 0
                    ? currentTimeSec * 1000
                    : durationSec > 0 && durationSec < 1
                      ? 1000
                      : durationSec * 1000,
                )}
          </span>
        </div>
      ) : null}

      {/* No-voice warning after 5 s silence */}
      {noVoiceWarning ? (
        <div className="vd-mic-test__warning" role="status" data-testid="mic-test-no-voice">
          {t('common.micTest.noVoice')}
        </div>
      ) : null}

      {/* Audio decode or mic capture error */}
      {errorMessage || audioError ? (
        <div className="vd-mic-test__error" role="alert" data-testid="mic-test-error">
          <span>{errorMessage ?? audioError}</span>
          {errorMessage ? (
            <button
              type="button"
              className="vd-mic-test__settings-link"
              onClick={handleOpenSystemSettings}
              data-testid="mic-test-open-settings-btn"
            >
              {t('common.micTest.openSystemSettings')}
            </button>
          ) : null}
        </div>
      ) : null}

      {phase === 'idle' && !errorMessage ? (
        <p className="vd-mic-test__hint">{t('common.micTest.hint')}</p>
      ) : null}
    </div>
  );
}
