import { Settings } from 'lucide-react';
import { AppLogo } from '../../../components';
import { useI18n } from '../../../i18n';
import type { DictationState, MainPage, UsageOverview } from '../../../types/ipc';
import { formatNumber } from '../types';
import { NavIcon, type NavIconName } from './NavIcon';

export interface SidebarProps {
  activePage: MainPage;
  onSelectPage: (page: MainPage) => void;
  weeklyOverview: UsageOverview | null;
  dictationState: DictationState;
  onOpenSettings: () => void;
}

const NAV_ITEMS: readonly {
  id: MainPage;
  icon: NavIconName;
  labelKey: 'main.nav.home' | 'main.nav.history' | 'main.nav.usage' | 'main.nav.dictionary';
}[] = [
  { id: 'home', icon: 'home', labelKey: 'main.nav.home' },
  { id: 'history', icon: 'history', labelKey: 'main.nav.history' },
  { id: 'usage', icon: 'usage', labelKey: 'main.nav.usage' },
  { id: 'dictionary', icon: 'dictionary', labelKey: 'main.nav.dictionary' },
];

export function Sidebar({ activePage, onSelectPage, weeklyOverview, dictationState, onOpenSettings }: SidebarProps) {
  const { lang, t } = useI18n();

  const hasWeekData = weeklyOverview !== null;
  const weekChars = weeklyOverview?.week.asrChars ?? 0;

  const isActiveRecording =
    dictationState.phase === 'recording' ||
    dictationState.phase === 'connecting' ||
    dictationState.phase === 'reconnecting' ||
    dictationState.phase === 'processing';

  return (
    <aside className="vd-main-sidebar" aria-label={t('main.windowTitle')}>
      <div className="vd-main-brand">
        <AppLogo size={30} variant="accent" />
        <span className="vd-main-brand__name">{t('main.windowTitle')}</span>
      </div>

      {isActiveRecording ? (
        <div className="vd-main-sidebar__live" role="status">
          <span className="vd-main-sidebar__live-dot" aria-hidden="true" />
          <span>
            {dictationState.mode === 'translate'
              ? t('main.sidebar.activeTranslateStatus')
              : t('main.sidebar.activeStatus')}
          </span>
        </div>
      ) : null}

      <nav className="vd-main-nav" aria-label={t('main.nav.label')}>
        {NAV_ITEMS.map(({ id, icon, labelKey }) => {
          const isCurrent = activePage === id;
          return (
            <button
              key={id}
              type="button"
              className={`vd-main-nav__item ${isCurrent ? 'is-active' : ''}`}
              aria-current={isCurrent ? 'page' : undefined}
              data-testid={`nav-${id}`}
              onClick={() => onSelectPage(id)}
            >
              <span className="vd-main-nav__icon">
                <NavIcon name={icon} active={isCurrent} />
              </span>
              <span className="vd-main-nav__label">{t(labelKey)}</span>
            </button>
          );
        })}
      </nav>

      <div className="vd-main-sidebar__footer">
        <div className="vd-usage-card">
          <button
            type="button"
            className="vd-usage-card__stats"
            onClick={() => onSelectPage('usage')}
            data-testid="sidebar-weekly-card"
          >
            <span className="vd-usage-card__label">{t('main.sidebar.weeklyLabel')}</span>
            <span className="vd-usage-card__count">
              {/* Without data the original shows a dash instead of a number. */}
              <span className="vd-usage-card__value">{hasWeekData ? formatNumber(weekChars, lang) : '—'}</span>
              {hasWeekData ? <span className="vd-usage-card__unit">{t('main.sidebar.weeklyUnit')}</span> : null}
            </span>
          </button>
          <div className="vd-usage-card__divider" aria-hidden="true" />
          <div className="vd-usage-card__identity">
            <button
              type="button"
              className="vd-usage-card__settings"
              aria-label={t('main.nav.settings')}
              title={t('main.nav.settings')}
              data-testid="sidebar-settings-btn"
              onClick={onOpenSettings}
            >
              <Settings size={20} strokeWidth={1.6} aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>
    </aside>
  );
}
