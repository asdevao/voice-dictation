import type { I18nDictionary } from '../zh';
import { enCommon } from './common';
import { enLanguagePicker } from './language-picker';
import { enMain } from './main';
import { enRecorder } from './recorder';
import { enSettings } from './settings';
import { enToastNotice } from './toast-notice';

export const en: I18nDictionary = {
  ...enCommon,
  ...enMain,
  ...enSettings,
  ...enRecorder,
  ...enLanguagePicker,
  ...enToastNotice,
};

export {
  enCommon,
  enLanguagePicker,
  enMain,
  enRecorder,
  enSettings,
  enToastNotice,
};
