import type { zhToastNotice } from '../zh/toast-notice';

export const enToastNotice: Record<keyof typeof zhToastNotice, string> = {
  'toastNotice.windowTitle': 'Quick Notice',
  'toastNotice.typingHint': 'Try pressing {{hotkey}} for voice input',
  'toastNotice.typingHintPrefix': 'Press',
  'toastNotice.typingHintSuffix': 'to start speaking',
  'toastNotice.hotWordAdded': 'Auto-added hot words: {{words}}',
  'toastNotice.hotWordSingle': '“{{word}}” added to dictionary',
  'toastNotice.hotWordMultiple': '{{count}} terms recognized and added to dictionary',
  'toastNotice.hotWordItem': '“{{word}}”',
  'toastNotice.undo': 'Undo',
  'toastNotice.undoWord': 'Undo “{{word}}”',
  'toastNotice.dismiss': 'Close',
  'toastNotice.dismissTip': 'Dismiss tip',
};
