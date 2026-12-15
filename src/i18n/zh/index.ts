import { zhCommon } from './common';
import { zhLanguagePicker } from './language-picker';
import { zhMain } from './main';
import { zhRecorder } from './recorder';
import { zhSettings } from './settings';
import { zhToastNotice } from './toast-notice';

export const zh = {
  ...zhCommon,
  ...zhMain,
  ...zhSettings,
  ...zhRecorder,
  ...zhLanguagePicker,
  ...zhToastNotice,
} as const;

export type I18nKey = keyof typeof zh;
export type I18nDictionary = Record<I18nKey, string>;

export {
  zhCommon,
  zhLanguagePicker,
  zhMain,
  zhRecorder,
  zhSettings,
  zhToastNotice,
};
