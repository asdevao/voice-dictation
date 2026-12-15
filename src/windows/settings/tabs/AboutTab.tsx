import { AlertCircle, ChevronRight } from 'lucide-react';
import { useEffect, useState } from 'react';
import { getAppInfo, openLogDir, openPath } from '../../../bridge';
import { AppLogo } from '../../../components';
import { useI18n } from '../../../i18n';
import type { AppInfo } from '../../../types/ipc';
import { formatSettingsError } from '../types';

type AboutSection = 'privacy' | 'license' | null;

/**
 * About page (spec §4.9): a product card (icon, name, version row) followed by
 * one link card with 66 px rows. Privacy notes and license notes expand in
 * place; the two folder rows open the local data and log directories.
 */
export function AboutTab() {
  const { t } = useI18n();
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [openSection, setOpenSection] = useState<AboutSection>(null);
  const [inlineError, setInlineError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void getAppInfo()
      .then((info) => {
        if (active) {
          setAppInfo(info);
        }
      })
      .catch((err: unknown) => {
        if (active) {
          setInlineError(formatSettingsError(err, t));
        }
      });
    return () => {
      active = false;
    };
  }, [t]);

  const runAction = async (action: () => Promise<void>) => {
    try {
      await action();
      setInlineError(null);
    } catch (err: unknown) {
      setInlineError(formatSettingsError(err, t));
    }
  };

  const handleToggleSection = (section: Exclude<AboutSection, null>) => {
    setInlineError(null);
    setOpenSection((current) => (current === section ? null : section));
  };

  const handleOpenDataDir = () => {
    if (!appInfo?.dataDir) return;
    void runAction(() => openPath({ path: appInfo.dataDir }));
  };

  const handleOpenLogDir = () => {
    void runAction(() => openLogDir());
  };

  const dataDir = appInfo?.dataDir ?? '…';
  const logDir = appInfo?.logDir ?? '…';
  const openDataDirLabel = t('settings.about.paths.openDataDir');
  const openLogDirLabel = t('settings.about.paths.openLogDir');

  return (
    <div
      className="settings-page"
      data-settings-page="about"
      data-testid="settings-tab-about"
    >
      <h1 className="settings-page__title">{t('settings.about.title')}</h1>

      <div className="settings-page__scroll">
        <section
          className="settings-card settings-card--about-product"
          aria-label={t('settings.about.productCardAriaLabel')}
          data-testid="about-product-card"
        >
          <div className="settings-about-product">
            <AppLogo size={42} variant="accent" />
            <h2 className="settings-about-product__name">{t('appName')}</h2>
          </div>
          <div className="settings-about-row">
            <span className="settings-about-row__label">{t('settings.about.versionLabel')}</span>
            <span className="settings-about-version" data-testid="about-version-badge">
              {appInfo?.version ?? '…'}
            </span>
          </div>
        </section>

        <section
          className="settings-card settings-card--about-links"
          aria-label={t('settings.about.linksCardAriaLabel')}
          data-testid="about-links-card"
        >
          <button
            type="button"
            className="settings-about-link"
            aria-expanded={openSection === 'privacy'}
            data-testid="about-privacy-link"
            onClick={() => handleToggleSection('privacy')}
          >
            <span className="settings-about-link__copy">
              <span className="settings-about-link__title">{t('settings.about.privacy.title')}</span>
              <span className="settings-about-link__desc">
                {t('settings.about.privacy.description')}
              </span>
            </span>
            <ChevronRight size={16} className="settings-about-link__chevron" aria-hidden="true" />
          </button>

          <button
            type="button"
            className="settings-about-link"
            aria-expanded={openSection === 'license'}
            data-testid="about-license-link"
            onClick={() => handleToggleSection('license')}
          >
            <span className="settings-about-link__copy">
              <span className="settings-about-link__title">{t('settings.about.license.title')}</span>
              <span className="settings-about-link__desc">
                {t('settings.about.license.description')}
              </span>
            </span>
            <ChevronRight size={16} className="settings-about-link__chevron" aria-hidden="true" />
          </button>

          <button
            type="button"
            className="settings-about-link"
            aria-label={openDataDirLabel}
            title={appInfo?.dataDir ?? ''}
            disabled={!appInfo?.dataDir}
            data-testid="about-open-data-dir-btn"
            onClick={handleOpenDataDir}
          >
            <span className="settings-about-link__copy">
              <span className="settings-about-link__title">{t('settings.about.paths.dataDir')}</span>
              <span className="settings-about-link__desc settings-about-link__desc--path" data-testid="about-data-dir">
                {dataDir}
              </span>
            </span>
            <ChevronRight size={16} className="settings-about-link__chevron" aria-hidden="true" />
          </button>

          <button
            type="button"
            className="settings-about-link"
            aria-label={openLogDirLabel}
            title={appInfo?.logDir ?? ''}
            data-testid="about-open-log-dir-btn"
            onClick={handleOpenLogDir}
          >
            <span className="settings-about-link__copy">
              <span className="settings-about-link__title">{t('settings.about.paths.logDir')}</span>
              <span className="settings-about-link__desc settings-about-link__desc--path" data-testid="about-log-dir">
                {logDir}
              </span>
            </span>
            <ChevronRight size={16} className="settings-about-link__chevron" aria-hidden="true" />
          </button>
        </section>

        {openSection === 'privacy' ? (
          <div
            className="settings-card settings-about-detail"
            aria-label={t('settings.about.privacy.title')}
            data-testid="about-privacy-detail"
          >
            <p>{t('settings.about.privacy.body1')}</p>
            <p>{t('settings.about.privacy.body2')}</p>
          </div>
        ) : null}

        {openSection === 'license' ? (
          <div
            className="settings-card settings-about-detail"
            aria-label={t('settings.about.license.title')}
            data-testid="about-license-detail"
          >
            <p>{t('settings.about.license.body')}</p>
          </div>
        ) : null}

        {inlineError ? (
          <p className="settings-about-error" role="alert" data-testid="about-open-error">
            <AlertCircle size={15} aria-hidden="true" />
            <span>{inlineError}</span>
          </p>
        ) : null}
      </div>
    </div>
  );
}
