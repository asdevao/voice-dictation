import type { HotkeyBinding, HotkeyConfig, HotkeyKey } from '../../types/ipc';

export type HotkeyAction = 'dictate' | 'translate';

export const MAX_BINDINGS_PER_ACTION = 3;
export const MAX_KEYS_PER_BINDING = 3;

export const DEFAULT_HOTKEYS: HotkeyConfig = {
  dictate: [['RightAlt']],
  translate: [['RightAlt', 'RightShift']],
};

export type HotkeyValidationErrorCode =
  | 'invalidHotkey'
  | 'tooManyKeys'
  | 'duplicateBinding'
  | 'duplicateHotkey'
  | 'reservedSystemHotkey'
  | 'forbiddenMouseButton'
  | 'noModifierRequired';

const ALLOWED_SINGLE_KEYS = new Set<string>([
  'RightAlt',
  'RightCtrl',
  'RightShift',
  'LeftCtrl',
  'LeftShift',
  'MouseMiddle',
  'MouseSide1',
  'MouseSide2',
  'CapsLock',
  'Pause',
  'ScrollLock',
  'Insert',
  'ContextMenu',
  ...Array.from({ length: 24 }, (_, idx) => `F${idx + 1}`),
]);

const MODIFIER_KEYS = new Set<string>([
  'LeftCtrl',
  'RightCtrl',
  'Ctrl',
  'LeftAlt',
  'RightAlt',
  'Alt',
  'LeftShift',
  'RightShift',
  'Shift',
  'LeftWin',
  'RightWin',
  'Win',
]);

const MOUSE_KEYS = new Set<string>(['MouseMiddle', 'MouseSide1', 'MouseSide2']);

const FORBIDDEN_MOUSE_KEYS = new Set<string>(['MouseLeft', 'MouseRight']);

const RESERVED_CTRL_KEYS = new Set<string>([
  'C',
  'V',
  'X',
  'A',
  'S',
  'Z',
  'Y',
  'NumpadAdd',
  'NumpadSubtract',
]);

const RESERVED_ALT_KEYS = new Set<string>(['Tab', 'F4', 'PrintScreen', 'Space']);

const RESERVED_CTRL_SHIFT_KEYS = new Set<string>(['Tab', 'N', 'T', 'Delete', 'R']);

function keySortBucket(key: string): number {
  if (key === 'LeftCtrl' || key === 'RightCtrl' || key === 'Ctrl') return 0;
  if (key === 'LeftAlt' || key === 'RightAlt' || key === 'Alt') return 1;
  if (key === 'LeftShift' || key === 'RightShift' || key === 'Shift') return 2;
  if (key === 'LeftWin' || key === 'RightWin' || key === 'Win') return 3;
  if (key.startsWith('Mouse')) return 4;
  return 5;
}

export function normalizeBinding(raw: readonly HotkeyKey[]): HotkeyBinding {
  const unique = Array.from(
    new Set(raw.map((item) => item.trim()).filter((item) => item.length > 0)),
  );
  unique.sort((a, b) => {
    const bucketDiff = keySortBucket(a) - keySortBucket(b);
    if (bucketDiff !== 0) {
      return bucketDiff;
    }
    return a.localeCompare(b);
  });
  return unique;
}

export function bindingSignature(binding: readonly HotkeyKey[]): string {
  return normalizeBinding(binding).join('+');
}

function isCtrlKey(key: string): boolean {
  return key === 'LeftCtrl' || key === 'RightCtrl' || key === 'Ctrl';
}

function isAltKey(key: string): boolean {
  return key === 'LeftAlt' || key === 'RightAlt' || key === 'Alt';
}

function isShiftKey(key: string): boolean {
  return key === 'LeftShift' || key === 'RightShift' || key === 'Shift';
}

function isWinKey(key: string): boolean {
  return key === 'LeftWin' || key === 'RightWin' || key === 'Win';
}

function isReservedCombination(binding: readonly HotkeyKey[]): boolean {
  if (binding.some(isWinKey)) {
    return true;
  }
  const hasCtrl = binding.some(isCtrlKey);
  const hasAlt = binding.some(isAltKey);
  const hasShift = binding.some(isShiftKey);
  const others = binding.filter((key) => !MODIFIER_KEYS.has(key));

  // Alt + Shift switches Windows keyboard layout (except explicit RightAlt + RightShift)
  if (binding.length === 2 && hasAlt && hasShift && others.length === 0) {
    const isRightPair = binding.includes('RightAlt') && binding.includes('RightShift');
    if (!isRightPair) {
      return true;
    }
  }

  if (binding.length === 2 && hasCtrl && !hasAlt && !hasShift && others.length === 1) {
    if (RESERVED_CTRL_KEYS.has(others[0])) {
      return true;
    }
  }

  if (binding.length === 2 && hasAlt && !hasCtrl && !hasShift && others.length === 1) {
    if (RESERVED_ALT_KEYS.has(others[0])) {
      return true;
    }
  }

  if (binding.length === 3 && hasCtrl && hasShift && !hasAlt && others.length === 1) {
    if (RESERVED_CTRL_SHIFT_KEYS.has(others[0])) {
      return true;
    }
  }

  if (binding.length === 3 && hasCtrl && hasAlt && others.length === 1 && others[0] === 'Delete') {
    return true;
  }

  return false;
}

export function validateSingleBinding(
  rawKeys: readonly HotkeyKey[],
): { ok: true; normalized: HotkeyBinding } | { ok: false; code: HotkeyValidationErrorCode } {
  const normalized = normalizeBinding(rawKeys);

  if (normalized.length === 0) {
    return { ok: false, code: 'invalidHotkey' };
  }

  if (normalized.length > MAX_KEYS_PER_BINDING) {
    return { ok: false, code: 'tooManyKeys' };
  }

  if (normalized.some((key) => FORBIDDEN_MOUSE_KEYS.has(key))) {
    return { ok: false, code: 'forbiddenMouseButton' };
  }

  if (normalized.some((key) => key === 'Fn' || key === 'Escape')) {
    return { ok: false, code: 'invalidHotkey' };
  }

  if (isReservedCombination(normalized)) {
    return { ok: false, code: 'reservedSystemHotkey' };
  }

  if (normalized.length === 1) {
    const only = normalized[0];
    if (only === 'LeftAlt' || only === 'Alt' || only === 'Ctrl' || only === 'Shift') {
      return { ok: false, code: 'invalidHotkey' };
    }
    if (!ALLOWED_SINGLE_KEYS.has(only)) {
      return { ok: false, code: 'noModifierRequired' };
    }
    return { ok: true, normalized };
  }

  const hasModifierOrMouse = normalized.some(
    (key) => MODIFIER_KEYS.has(key) || MOUSE_KEYS.has(key),
  );
  if (!hasModifierOrMouse) {
    return { ok: false, code: 'noModifierRequired' };
  }

  return { ok: true, normalized };
}

export function validateHotkeyCandidate(
  current: HotkeyConfig,
  action: HotkeyAction,
  slotIndex: number,
  rawKeys: readonly HotkeyKey[],
):
  | { ok: true; next: HotkeyConfig; normalized: HotkeyBinding }
  | { ok: false; code: HotkeyValidationErrorCode; conflictAction?: HotkeyAction } {
  const single = validateSingleBinding(rawKeys);
  if (!single.ok) {
    return single;
  }

  const normalized = single.normalized;
  const sig = bindingSignature(normalized);
  const currentList = current[action];
  const otherAction: HotkeyAction = action === 'dictate' ? 'translate' : 'dictate';
  const otherList = current[otherAction];

  const isDuplicateWithinSame = currentList.some(
    (item, idx) => idx !== slotIndex && bindingSignature(item) === sig,
  );
  if (isDuplicateWithinSame) {
    return { ok: false, code: 'duplicateBinding' };
  }

  const isDuplicateInOther = otherList.some((item) => bindingSignature(item) === sig);
  if (isDuplicateInOther) {
    return { ok: false, code: 'duplicateHotkey', conflictAction: otherAction };
  }

  const nextList = [...currentList];
  if (slotIndex >= 0 && slotIndex < nextList.length) {
    nextList[slotIndex] = normalized;
  } else {
    if (nextList.length >= MAX_BINDINGS_PER_ACTION) {
      return { ok: false, code: 'invalidHotkey' };
    }
    nextList.push(normalized);
  }

  return {
    ok: true,
    normalized,
    next: {
      ...current,
      [action]: nextList,
    },
  };
}

const KEY_CODE_MAP: Record<string, HotkeyKey> = {
  AltRight: 'RightAlt',
  AltLeft: 'LeftAlt',
  ControlLeft: 'LeftCtrl',
  ControlRight: 'RightCtrl',
  ShiftLeft: 'LeftShift',
  ShiftRight: 'RightShift',
  MetaLeft: 'LeftWin',
  MetaRight: 'RightWin',
  Space: 'Space',
  Tab: 'Tab',
  CapsLock: 'CapsLock',
  Insert: 'Insert',
  Delete: 'Delete',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  Pause: 'Pause',
  ScrollLock: 'ScrollLock',
  ContextMenu: 'ContextMenu',
  PrintScreen: 'PrintScreen',
  Backquote: 'Backquote',
  Minus: 'Minus',
  Equal: 'Equal',
  BracketLeft: 'BracketLeft',
  BracketRight: 'BracketRight',
  Backslash: 'Backslash',
  Semicolon: 'Semicolon',
  Quote: 'Quote',
  Comma: 'Comma',
  Period: 'Period',
  Slash: 'Slash',
  Enter: 'Enter',
  Backspace: 'Backspace',
  ArrowUp: 'ArrowUp',
  ArrowDown: 'ArrowDown',
  ArrowLeft: 'ArrowLeft',
  ArrowRight: 'ArrowRight',
  NumpadAdd: 'NumpadAdd',
  NumpadSubtract: 'NumpadSubtract',
  NumpadMultiply: 'NumpadMultiply',
  NumpadDivide: 'NumpadDivide',
  NumpadDecimal: 'NumpadDecimal',
};

export function mapBrowserKeyCode(code: string): HotkeyKey | null {
  if (code in KEY_CODE_MAP) {
    return KEY_CODE_MAP[code];
  }
  if (/^Key[A-Z]$/.test(code)) {
    return code.slice(3);
  }
  if (/^Digit[0-9]$/.test(code)) {
    return code.slice(5);
  }
  if (/^Numpad[0-9]$/.test(code)) {
    return code;
  }
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
    return code;
  }
  return null;
}

export function mapBrowserMouseButton(button: number): HotkeyKey | null {
  if (button === 1) return 'MouseMiddle';
  if (button === 3) return 'MouseSide1';
  if (button === 4) return 'MouseSide2';
  return null;
}
