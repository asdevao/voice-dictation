import { HelpCircle, RefreshCw, Volume2, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  hideSettings,
  listInputDevices,
  showMainWindow,
} from '../../../bridge';
import { Select, Switch } from '../../../components';
import { useI18n } from '../../../i18n';
import {
  findLanguageByCode,
  getCommonLanguages,
  TARGET_LANGUAGES,
} from '../../../i18n/languages';
import type {
  InputDevice,
  PunctuationMode,
  ResultDisplayMode,
  Settings,
  ThemeSetting,
  UiLanguageSetting,
} from '../../../types/ipc';
import type { SettingsPatch } from '../types';

export interface GeneralTabProps {
  settings: Settings;
  onPatch: (patch: SettingsPatch) => Promise<void>;
  onOpenMicTest: () => void;
}

const SYSTEM_DEFAULT_VALUE = '__system_default__';
const TOOLTIP_WIDTH = 260;

interface TooltipPosition {
  top: number;
  left: number;
}

export function GeneralTab({
  settings,
  onPatch,
  onOpenMicTest,
}: GeneralTabProps) {
  const { lang, t } = useI18n();
  const [devices, setDevices] = useState<InputDevice[]>([]);
  const [loadingDevices, setLoadingDevices] = useState(false);
  const [devicesError, setDevicesError] = useState(false);

  const [polishHelpOpen, setPolishHelpOpen] = useState(false);
  const [polishHelpPinned, setPolishHelpPinned] = useState(false);
  const [tooltipPos, setTooltipPos] = useState<TooltipPosition | null>(null);
  const helpBtnRef = useRef<HTMLButtonElement | null>(null);
  const tooltipRef = useRef<HTMLDivElement | null>(null);

  const refreshDevices = useCallback(async () => {
    setLoadingDevices(true);
    try {
      const list = await listInputDevices();
      setDevices(list);
      setDevicesError(false);
    } catch {
      setDevicesError(true);
    } finally {
      setLoadingDevices(false);
    }
  }, []);

  useEffect(() => {
    let active = true;
    void listInputDevices()
      .then((list) => {
        if (active) {
          setDevices(list);
          setDevicesError(false);
        }
      })
      .catch(() => {
        if (active) {
          setDevicesError(true);
        }
      });
    return () => {
      active = false;
    };
  }, []);

  const updateTooltipPosition = useCallback(() => {
    const btn = helpBtnRef.current;
    if (!btn) return;
    const rect = btn.getBoundingClientRect();
    const vw = window.innerWidth || 820;
    const vh = window.innerHeight || 600;
    const preferredLeft = rect.left - 24;
    const maxLeft = Math.max(12, vw - TOOLTIP_WIDTH - 12);
    const left = Math.max(12, Math.min(preferredLeft, maxLeft));
    const estimatedHeight = 112;
    const top =
      rect.bottom + 8 + estimatedHeight > vh - 12
        ? Math.max(12, rect.top - estimatedHeight - 8)
        : rect.bottom + 8;
    setTooltipPos({ top, left });
  }, []);

  const openPolishHelp = useCallback(
    (pin: boolean) => {
      updateTooltipPosition();
      setPolishHelpOpen(true);
      if (pin) {
        setPolishHelpPinned(true);
      }
    },
    [updateTooltipPosition],
  );

  const closePolishHelp = useCallback(() => {
    setPolishHelpOpen(false);
    setPolishHelpPinned(false);
  }, []);

  useEffect(() => {
    if (!polishHelpOpen) return;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        closePolishHelp();
      }
    };

    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (
        target &&
        !helpBtnRef.current?.contains(target) &&
        !tooltipRef.current?.contains(target)
      ) {
        closePolishHelp();
      }
    };

    const handleReposition = () => {
      updateTooltipPosition();
    };

    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('mousedown', handlePointerDown);
    window.addEventListener('resize', handleReposition);
    window.addEventListener('scroll', handleReposition, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('mousedown', handlePointerDown);
      window.removeEventListener('resize', handleReposition);
      window.removeEventListener('scroll', handleReposition, true);
    };
  }, [closePolishHelp, polishHelpOpen, updateTooltipPosition]);

  const defaultDevice = useMemo(
    () => devices.find((item) => item.isDefault) ?? null,
    [devices],
  );

  const micOptions = useMemo(() => {
    const defaultLabel = defaultDevice
      ? t('settings.general.microphone.systemDefaultWithName', {
          name: defaultDevice.name,
        })
      : t('settings.general.microphone.systemDefault');
    const items = [{ value: SYSTEM_DEFAULT_VALUE, label: defaultLabel }];
    for (const dev of devices) {
      items.push({ value: dev.id, label: dev.name });
    }
    if (
      settings.inputDeviceId &&
      !devices.some((dev) => dev.id === settings.inputDeviceId)
    ) {
      items.push({
        value: settings.inputDeviceId,
        label: settings.inputDeviceId,
      });
    }
    return items;
  }, [defaultDevice, devices, settings.inputDeviceId, t]);

  const targetLanguageOptions = useMemo(() => {
    const common = getCommonLanguages();
    const seen = new Set<string>();
    const ordered = [];
    for (const item of common) {
      if (!seen.has(item.code)) {
        seen.add(item.code);
        ordered.push(item);
      }
    }
    for (const item of TARGET_LANGUAGES) {
      if (!seen.has(item.code)) {
        seen.add(item.code);
        ordered.push(item);
      }
    }
    const options = ordered.map((item) => ({
      value: item.code,
      label: lang === 'zh' ? item.zhName : item.enName,
    }));

    if (!seen.has(settings.targetLanguage)) {
      const matched = findLanguageByCode(settings.targetLanguage);
      options.unshift({
        value: settings.targetLanguage,
        label: matched
          ? lang === 'zh'
            ? matched.zhName
            : matched.enName
          : settings.targetLanguage,
      });
    }
    return options;
  }, [lang, settings.targetLanguage]);

  const handleReplayOnboarding = async () => {
    await onPatch({ onboardingCompleted: false });
    try {
      await hideSettings();
    } catch {
      // Ignore hide errors in browser preview
    }
    try {
      await showMainWindow({ page: 'home' });
    } catch {
      // Ignore navigation errors in headless preview
    }
  };

  const themeOptions: { value: ThemeSetting; label: string }[] = [
    { value: 'system', label: t('settings.general.theme.system') },
    { value: 'light', label: t('settings.general.theme.light') },
    { value: 'dark', label: t('settings.general.theme.dark') },
  ];

  const resultOptions: {
    value: ResultDisplayMode;
    label: string;
    preview: 'none' | 'dictation' | 'translation';
  }[] = [
    {
      value: 'none',
      label: t('settings.general.resultDisplay.none'),
      preview: 'none',
    },
    {
      value: 'dictation',
      label: t('settings.general.resultDisplay.dictation'),
      preview: 'dictation',
    },
    {
      value: 'translation',
      label: t('settings.general.resultDisplay.translation'),
      preview: 'translation',
    },
  ];

  return (
    <div
      className="settings-page"
      data-settings-page="general"
      data-testid="settings-tab-general"
    >
      <h1 className="settings-page__title">{t('settings.general.title')}</h1>

      <div className="settings-page__scroll">
        {/* Main General Card (11 rows, no section heading) */}
        <section
          className="settings-card settings-card--general"
          aria-label={t('settings.general.cardAriaLabel')}
        >
          {/* 1. Appearance */}
          <div className="settings-row settings-theme-row">
            <strong className="settings-row__title">
              {t('settings.general.theme.label')}
            </strong>
            <div
              className="settings-segmented"
              role="radiogroup"
              aria-label={t('settings.general.theme.label')}
            >
              {themeOptions.map((option) => {
                const active = settings.theme === option.value;
                return (
                  <button
                    key={option.value}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    className={`settings-segmented__btn${active ? ' is-active' : ''}`}
                    data-testid={`theme-option-${option.value}`}
                    onClick={() => {
                      if (!active) {
                        void onPatch({ theme: option.value });
                      }
                    }}
                  >
                    {option.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* 2. Language */}
          <div className="settings-row">
            <label htmlFor="settings-ui-language" className="settings-row__title">
              {t('settings.general.language.label')}
            </label>
            <div className="settings-row__control">
              <Select
                id="settings-ui-language"
                variant="settings"
                value={settings.uiLanguage}
                onChange={(val) => {
                  void onPatch({ uiLanguage: val as UiLanguageSetting });
                }}
                options={[
                  { value: 'zh', label: t('settings.general.language.zh') },
                  { value: 'en', label: t('settings.general.language.en') },
                ]}
              />
            </div>
          </div>

          {/* 3. Smart polishing + ? tooltip */}
          <div className="settings-row">
            <div className="settings-row__title-group">
              <strong className="settings-row__title">
                {t('settings.general.polish.label')}
              </strong>
              <button
                ref={helpBtnRef}
                type="button"
                className="settings-help-btn"
                aria-label={t('settings.general.polish.helpAriaLabel')}
                aria-expanded={polishHelpOpen}
                aria-describedby={polishHelpOpen ? 'settings-polish-tooltip' : undefined}
                data-testid="polish-help-btn"
                onMouseEnter={() => openPolishHelp(false)}
                onMouseLeave={() => {
                  if (!polishHelpPinned) {
                    setPolishHelpOpen(false);
                  }
                }}
                onFocus={() => openPolishHelp(false)}
                onBlur={() => {
                  if (!polishHelpPinned) {
                    setPolishHelpOpen(false);
                  }
                }}
                onClick={() => {
                  if (polishHelpPinned) {
                    closePolishHelp();
                  } else {
                    openPolishHelp(true);
                  }
                }}
              >
                <HelpCircle size={14} strokeWidth={1.75} aria-hidden="true" />
              </button>
            </div>
            <div className="settings-row__control">
              <Switch
                id="settings-polish-enabled"
                ariaLabel={t('settings.general.polish.label')}
                checked={settings.polishEnabled}
                onChange={(checked) => void onPatch({ polishEnabled: checked })}
              />
            </div>
          </div>

          {/* 4. Translation language */}
          <div className="settings-row">
            <label htmlFor="settings-target-language" className="settings-row__title">
              {t('settings.general.targetLanguage.label')}
            </label>
            <div className="settings-row__control">
              {/* `key` carries the UI language: the shared select shows the chosen option through a
                  native <selectedcontent>, which keeps the old text when only the labels change.
                  The punctuation and microphone selects below use the same key pattern. */}
              <Select
                key={`target-language-${lang}`}
                id="settings-target-language"
                variant="settings"
                data-testid="target-language-select"
                value={settings.targetLanguage}
                onChange={(val) => void onPatch({ targetLanguage: val })}
                options={targetLanguageOptions}
              />
            </div>
          </div>

          {/* 5. Auto paste */}
          <div className="settings-row">
            <strong className="settings-row__title">
              {t('settings.general.autoPaste.label')}
            </strong>
            <div className="settings-row__control">
              <Switch
                id="settings-auto-paste"
                ariaLabel={t('settings.general.autoPaste.label')}
                checked={settings.autoPaste}
                onChange={(checked) => void onPatch({ autoPaste: checked })}
              />
            </div>
          </div>

          {/* 6. Punctuation */}
          <div className="settings-row">
            <label htmlFor="settings-punctuation" className="settings-row__title">
              {t('settings.general.punctuation.label')}
            </label>
            <div className="settings-row__control">
              <Select
                key={`punctuation-${lang}`}
                id="settings-punctuation"
                variant="settings"
                className="settings-punctuation-select"
                value={settings.punctuationMode}
                onChange={(val) =>
                  void onPatch({ punctuationMode: val as PunctuationMode })
                }
                options={[
                  { value: 'smart', label: t('settings.general.punctuation.smart') },
                  {
                    value: 'noTrailingPeriod',
                    label: t('settings.general.punctuation.noTrailingPeriod'),
                  },
                ]}
              />
            </div>
          </div>

          {/* 7. Live preview (with 11px gray description) */}
          <div className="settings-row settings-row--with-desc">
            <div className="settings-row__copy">
              <strong>{t('settings.general.liveTranscript.label')}</strong>
              <span>{t('settings.general.liveTranscript.description')}</span>
            </div>
            <div className="settings-row__control">
              <Switch
                id="settings-live-transcript"
                ariaLabel={t('settings.general.liveTranscript.label')}
                checked={settings.showLiveTranscript}
                onChange={(checked) => void onPatch({ showLiveTranscript: checked })}
              />
            </div>
          </div>

          {/* 8. Result display (S-06: inline left title + right 3 thumbnails) */}
          <div className="settings-result-group">
            <strong className="settings-result-group__title">
              {t('settings.general.resultDisplay.label')}
            </strong>
            <div
              className="settings-result-options"
              role="radiogroup"
              aria-label={t('settings.general.resultDisplay.label')}
            >
              {resultOptions.map((item) => {
                const selected = settings.resultDisplay === item.value;
                return (
                  <button
                    key={item.value}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    className={`settings-result-option${selected ? ' is-selected' : ''}`}
                    data-testid={`result-display-${item.value}`}
                    onClick={() => {
                      if (!selected) {
                        void onPatch({ resultDisplay: item.value });
                      }
                    }}
                  >
                    <span className="settings-result-preview" aria-hidden="true">
                      <span className="settings-result-wallpaper" />

                      {item.preview === 'translation' ? (
                        <span className="settings-result-island">
                          <span className="settings-result-island__bars">
                            <span className="is-s" />
                            <span className="is-m" />
                            <span className="is-l" />
                            <span className="is-m" />
                            <span className="is-s" />
                          </span>
                          <span className="settings-result-island__text">EN</span>
                        </span>
                      ) : null}

                      {item.preview !== 'none' ? (
                        <span className="settings-result-panel">
                          <span className="settings-result-panel__head">
                            <span className="settings-result-panel__title">
                              {item.preview === 'dictation'
                                ? t('settings.general.resultDisplay.previewDictationTitle')
                                : t('settings.general.resultDisplay.previewTranslationTitle')}
                            </span>
                            <span className="settings-result-panel__close">
                              <X size={4} strokeWidth={2.4} />
                            </span>
                          </span>
                          <span className="settings-result-panel__lines">
                            <span className="is-long" />
                            <span className="is-mid" />
                            <span className="is-short" />
                          </span>
                        </span>
                      ) : null}
                    </span>
                    <span className="settings-result-option__label">{item.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* 9. Launch at startup */}
          <div className="settings-row">
            <strong className="settings-row__title">
              {t('settings.general.launchAtLogin.label')}
            </strong>
            <div className="settings-row__control">
              <Switch
                id="settings-launch-at-login"
                ariaLabel={t('settings.general.launchAtLogin.label')}
                checked={settings.launchAtLogin}
                onChange={(checked) =>
                  void onPatch(
                    checked
                      ? { launchAtLogin: true }
                      : { launchAtLogin: false, hiddenOnLaunch: false },
                  )
                }
              />
            </div>
          </div>

          {/* 10. Hide main window at startup (with 11px gray description) */}
          <div
            className={`settings-row settings-row--with-desc${
              !settings.launchAtLogin ? ' settings-row--disabled' : ''
            }`}
          >
            <div className="settings-row__copy">
              <strong>{t('settings.general.hiddenOnLaunch.label')}</strong>
              <span>{t('settings.general.hiddenOnLaunch.description')}</span>
            </div>
            <div className="settings-row__control">
              <Switch
                id="settings-hidden-on-launch"
                ariaLabel={t('settings.general.hiddenOnLaunch.label')}
                checked={settings.hiddenOnLaunch}
                disabled={!settings.launchAtLogin}
                onChange={(checked) => void onPatch({ hiddenOnLaunch: checked })}
              />
            </div>
          </div>

          {/* 11. Onboarding (with 11px gray description + solid dark button) */}
          <div className="settings-row settings-row--with-desc">
            <div className="settings-row__copy">
              <strong>{t('settings.general.onboarding.label')}</strong>
              <span>{t('settings.general.onboarding.description')}</span>
            </div>
            <div className="settings-row__control">
              <button
                type="button"
                className="settings-solid-btn"
                data-testid="onboarding-replay-btn"
                onClick={() => void handleReplayOnboarding()}
              >
                {t('settings.general.onboarding.replay')}
              </button>
            </div>
          </div>

          {/* Group heading「音频」+ 28x28 refresh button (last child of the first card) */}
          <div className="settings-section-heading">
            <div className="settings-section-heading__title">
              <Volume2 size={17} strokeWidth={2.1} aria-hidden="true" />
              <h2>{t('settings.general.section.audio')}</h2>
            </div>
            <button
              type="button"
              className={`settings-audio-refresh${loadingDevices ? ' is-loading' : ''}`}
              disabled={loadingDevices}
              aria-label={t('settings.general.microphone.refresh')}
              title={t('settings.general.microphone.refresh')}
              data-testid="audio-devices-refresh-btn"
              onClick={() => void refreshDevices()}
            >
              <RefreshCw
                size={15}
                strokeWidth={1.8}
                className={loadingDevices ? 'settings-spin' : undefined}
                aria-hidden="true"
              />
            </button>
          </div>
        </section>

        {/* Audio Card (3 rows) */}
        <section
          className="settings-card settings-card--audio"
          aria-label={t('settings.general.section.audio')}
        >
          {/* Microphone */}
          <div className="settings-audio-row settings-mic-row">
            <label htmlFor="settings-mic-select" className="settings-mic-row__label">
              {t('settings.general.microphone.label')}
            </label>
            <div className="settings-mic-row__controls">
              <Select
                key={`microphone-${lang}`}
                id="settings-mic-select"
                variant="settings"
                className="settings-audio-device-select"
                value={settings.inputDeviceId ?? SYSTEM_DEFAULT_VALUE}
                onChange={(val) =>
                  void onPatch({
                    inputDeviceId: val === SYSTEM_DEFAULT_VALUE ? null : val,
                  })
                }
                options={micOptions}
              />
              <button
                type="button"
                className="vd-mic-test-trigger"
                data-testid="mic-test-open-btn"
                onClick={onOpenMicTest}
              >
                {t('common.micTest.trigger')}
              </button>
            </div>
            {devicesError ? (
              <p className="settings-mic-row__error" role="alert">
                {t('settings.general.microphone.loadError')}
              </p>
            ) : null}
          </div>

          {/* Interaction sounds */}
          <div className="settings-audio-row">
            <div className="settings-row__copy">
              <strong>{t('settings.general.interactionSounds.label')}</strong>
              <span>{t('settings.general.interactionSounds.description')}</span>
            </div>
            <div className="settings-row__control">
              <Switch
                id="settings-interaction-sounds"
                ariaLabel={t('settings.general.interactionSounds.label')}
                checked={settings.interactionSounds}
                onChange={(checked) => void onPatch({ interactionSounds: checked })}
              />
            </div>
          </div>

          {/* Mute audio while dictating */}
          <div className="settings-audio-row">
            <div className="settings-row__copy">
              <strong>{t('settings.general.muteOtherAudio.label')}</strong>
              <span>{t('settings.general.muteOtherAudio.description')}</span>
            </div>
            <div className="settings-row__control">
              <Switch
                id="settings-mute-other-audio"
                ariaLabel={t('settings.general.muteOtherAudio.label')}
                checked={settings.muteOtherAudio}
                onChange={(checked) => void onPatch({ muteOtherAudio: checked })}
              />
            </div>
          </div>
        </section>
      </div>

      {/* Smart Polish Help Tooltip Popover */}
      {polishHelpOpen && tooltipPos ? (
        <div
          ref={tooltipRef}
          id="settings-polish-tooltip"
          role="tooltip"
          className="settings-polish-tooltip"
          data-testid="polish-help-tooltip"
          style={{ top: `${tooltipPos.top}px`, left: `${tooltipPos.left}px` }}
        >
          <strong>{t('settings.general.polish.helpTitle')}</strong>
          <span>{t('settings.general.polish.helpBody')}</span>
        </div>
      ) : null}
    </div>
  );
}
