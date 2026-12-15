import type { I18nKey } from '../../i18n';
import { findLanguageByCode } from '../../i18n/languages';
import type { DictationFeedback, DictationPaste } from '../../types/ipc';

export const MAX_RECORDING_SECONDS = 600;
export const WARNING_START_SECONDS = 540;

const FEEDBACK_KEY_MAP: Record<string, I18nKey> = {
  noSpeech: 'recorder.feedback.noSpeech',
  asrFailed: 'recorder.feedback.asrFailed',
  networkFailed: 'recorder.feedback.networkFailed',
  networkError: 'recorder.feedback.networkError',
  reconnectFailed: 'recorder.feedback.reconnectFailed',
  llmNotConfigured: 'recorder.feedback.llmNotConfigured',
  notConfigured: 'recorder.feedback.notConfigured',
  llmFailed: 'recorder.feedback.llmFailed',
  audioEmpty: 'recorder.feedback.audioEmpty',
  micUnavailable: 'recorder.feedback.micUnavailable',
  cancelled: 'recorder.feedback.cancelled',
  muteRestoreFailed: 'recorder.feedback.muteRestoreFailed',
  maxDuration: 'recorder.feedback.maxDuration',
  pasteFallback: 'recorder.feedback.pasteFallback',
  finishTip: 'recorder.feedback.finishTip',
  internal: 'recorder.feedback.internal',
};

const PASTE_KEY_MAP: Record<string, I18nKey> = {
  pasted: 'recorder.paste.ok',
  ok: 'recorder.paste.ok',
  copiedOnly: 'recorder.paste.copiedOnly',
  notInserted: 'recorder.paste.notInserted',
  skipped: 'recorder.paste.skipped',
  copyFailed: 'recorder.paste.copyFailed',
  failed: 'recorder.paste.failed',
  clipboardChanged: 'recorder.paste.clipboardChanged',
  blockedElevated: 'recorder.paste.blockedElevated',
};

/** Feedback codes that come with a shortcut button. */
export const ACTION_FEEDBACK_CODES = new Set([
  'notConfigured',
  'llmNotConfigured',
  'micUnavailable',
]);

export function feedbackHasAction(feedback: DictationFeedback | null | undefined): boolean {
  return Boolean(feedback && ACTION_FEEDBACK_CODES.has(feedback.code));
}

export function resolveFeedbackKey(feedback: DictationFeedback | null | undefined): I18nKey {
  if (!feedback) {
    return 'recorder.feedback.internal';
  }
  return FEEDBACK_KEY_MAP[feedback.code] ?? 'recorder.feedback.internal';
}

/** Message shown in the notice strip while a result is on screen. */
export function resolvePasteKey(paste: DictationPaste | null | undefined): I18nKey {
  if (!paste) {
    return 'recorder.paste.notInserted';
  }
  return PASTE_KEY_MAP[paste.code] ?? PASTE_KEY_MAP[paste.status] ?? 'recorder.paste.notInserted';
}

/** Seconds left before the single-recording limit cuts the recording. */
export function getRemainingSeconds(elapsedSec: number): number {
  if (elapsedSec >= WARNING_START_SECONDS) {
    return Math.max(0, MAX_RECORDING_SECONDS - elapsedSec);
  }
  return Math.max(0, 60 - Math.max(0, elapsedSec - 50));
}

/** Splits a formatted hotkey label such as `Ctrl + 右 Alt` into its key names. */
export function splitHotkeyLabel(label: string): string[] {
  return label
    .split(/\s*\+\s*/)
    .map((part) => part.trim())
    .filter(Boolean);
}

export function getLanguageLabel(code: string, lang: 'zh' | 'en'): string {
  const entry = findLanguageByCode(code);
  if (!entry) {
    return code;
  }
  return lang === 'zh' ? entry.zhName : entry.enName;
}
