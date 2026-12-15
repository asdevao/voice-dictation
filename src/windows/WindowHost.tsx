import type { ComponentType } from 'react';
import { Root as LanguagePickerRoot } from './language-picker/Root';
import { Root as MainRoot } from './main/Root';
import { Root as RecorderRoot } from './recorder/Root';
import type { WindowName } from './registry';
import { Root as SettingsRoot } from './settings/Root';
import { Root as ToastNoticeRoot } from './toast-notice/Root';

const WINDOW_ROOTS: Record<WindowName, ComponentType> = {
  main: MainRoot,
  settings: SettingsRoot,
  recorder: RecorderRoot,
  'language-picker': LanguagePickerRoot,
  'toast-notice': ToastNoticeRoot,
};

export interface WindowHostProps {
  windowName: WindowName;
}

export function WindowHost({ windowName }: WindowHostProps) {
  const ActiveRoot = WINDOW_ROOTS[windowName];
  return <ActiveRoot />;
}
