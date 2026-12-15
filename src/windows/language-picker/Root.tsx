import { Check, Search } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { closeLanguagePicker, on, selectTargetLanguage } from '../../bridge';
import { useSettings } from '../../hooks/useSettings';
import { useI18n } from '../../i18n';
import {
  TARGET_LANGUAGES,
  findLanguageByCode,
  getCommonLanguages,
  groupLanguagesByPinyin,
  searchLanguages,
  type TargetLanguage,
} from '../../i18n/languages';
import './language-picker.css';

/** Distance between the top of the scroll area and a group jumped to from the index rail. */
const GROUP_JUMP_OFFSET_PX = 8;

function getPrimaryName(item: TargetLanguage): string {
  return item.nativeName || item.zhName;
}

function getSecondaryName(item: TargetLanguage, lang: 'zh' | 'en'): string | null {
  const secondary = lang === 'zh' ? item.zhName : item.enName;
  if (!secondary || secondary.toLowerCase() === getPrimaryName(item).toLowerCase()) {
    return null;
  }
  return secondary;
}

function prefersReducedMotion(): boolean {
  return (
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

export function Root() {
  const { settings } = useSettings();
  const { lang, t } = useI18n();
  const title = t('languagePicker.windowTitle');

  const [query, setQuery] = useState('');
  const [activeLetter, setActiveLetter] = useState('');
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const groupRefs = useRef<Map<string, HTMLElement>>(new Map());
  // Set while the window is open; cleared by our own close so the blur that follows a hide is ignored.
  const openRef = useRef(true);

  const selectedCode = useMemo(() => {
    const raw = settings?.targetLanguage ?? 'en';
    return findLanguageByCode(raw)?.code ?? raw;
  }, [settings?.targetLanguage]);

  const commonLanguages = useMemo(() => getCommonLanguages(), []);
  // Groups follow the Pinyin initial of the Chinese names in both interface languages,
  // so the index rail lists the same letters as the reference design.
  const groups = useMemo(() => groupLanguagesByPinyin(TARGET_LANGUAGES), []);

  const trimmedQuery = query.trim();
  const isSearching = trimmedQuery.length > 0;
  const searchGroups = useMemo(
    () => (isSearching ? groupLanguagesByPinyin(searchLanguages(trimmedQuery)) : []),
    [isSearching, trimmedQuery],
  );

  const visibleGroups = isSearching ? searchGroups : groups;
  const showRail = !isSearching && groups.length > 1;

  useEffect(() => {
    document.title = title;
  }, [title]);

  const focusSearch = useCallback(() => {
    requestAnimationFrame(() => {
      searchInputRef.current?.focus();
    });
  }, []);

  const resetScroll = useCallback(() => {
    setActiveLetter('');
    const container = scrollContainerRef.current;
    if (container) {
      container.scrollTop = 0;
    }
  }, []);

  // The search field takes focus as soon as the window opens
  useEffect(() => {
    searchInputRef.current?.focus();
  }, []);

  // Subscribe to language-picker:open to reset search and refocus input
  useEffect(() => {
    const unlisten = on('language-picker:open', () => {
      openRef.current = true;
      setQuery('');
      resetScroll();
      focusSearch();
    });

    return () => {
      unlisten();
    };
  }, [focusSearch, resetScroll]);

  // Escape and losing window focus both close the picker
  useEffect(() => {
    const close = () => {
      if (!openRef.current) {
        return;
      }
      openRef.current = false;
      void closeLanguagePicker();
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close();
      }
    };

    const handleFocus = () => {
      openRef.current = true;
    };

    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('blur', close);
    window.addEventListener('focus', handleFocus);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('blur', close);
      window.removeEventListener('focus', handleFocus);
    };
  }, []);

  const handleSelect = useCallback((code: string) => {
    void selectTargetLanguage({ code });
  }, []);

  const handleJumpToLetter = useCallback((letter: string) => {
    const target = groupRefs.current.get(letter);
    const container = scrollContainerRef.current;
    if (!target || !container) {
      return;
    }
    setActiveLetter(letter);
    const top =
      target.getBoundingClientRect().top -
      container.getBoundingClientRect().top +
      container.scrollTop -
      GROUP_JUMP_OFFSET_PX;
    const clampedTop = Math.max(0, top);
    if (typeof container.scrollTo === 'function') {
      container.scrollTo({ top: clampedTop, behavior: prefersReducedMotion() ? 'auto' : 'smooth' });
    } else {
      container.scrollTop = clampedTop;
    }
  }, []);

  const registerGroupRef = useCallback((letter: string, node: HTMLElement | null) => {
    if (node) {
      groupRefs.current.set(letter, node);
    } else {
      groupRefs.current.delete(letter);
    }
  }, []);

  const renderOption = (item: TargetLanguage) => {
    const isSelected = item.code === selectedCode;
    const secondary = getSecondaryName(item, lang);
    return (
      <button
        key={item.code}
        type="button"
        role="option"
        aria-selected={isSelected}
        className={isSelected ? 'vd-lang-option vd-lang-option--selected' : 'vd-lang-option'}
        onClick={() => handleSelect(item.code)}
        data-testid={`language-option-${item.code}`}
      >
        <span className="vd-lang-option__copy">
          <strong>{getPrimaryName(item)}</strong>
          {secondary ? <small>{secondary}</small> : null}
        </span>
        {isSelected ? (
          <span className="vd-lang-option__check" aria-hidden="true">
            <Check size={10} strokeWidth={3.5} />
          </span>
        ) : null}
      </button>
    );
  };

  return (
    <main className="vd-window-language-picker" data-window="language-picker">
      <h1 className="vd-sr-only">{title}</h1>
      <section className="vd-lang-panel" aria-label={title}>
        <label className="vd-lang-search">
          <Search className="vd-lang-search__icon" size={16} strokeWidth={1.8} aria-hidden="true" />
          <input
            ref={searchInputRef}
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t('languagePicker.searchPlaceholder')}
            aria-label={t('languagePicker.searchPlaceholder')}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            data-testid="language-picker-search"
          />
        </label>

        <div ref={scrollContainerRef} className="vd-lang-scroll" data-testid="language-picker-scroll">
          {!isSearching ? (
            <section
              className="vd-lang-section vd-lang-section--common"
              data-testid="language-picker-common"
            >
              <h2 className="vd-lang-section__title">{t('languagePicker.commonSection')}</h2>
              <div className="vd-lang-grid" role="listbox" aria-label={t('languagePicker.commonSection')}>
                {commonLanguages.map((item) => renderOption(item))}
              </div>
            </section>
          ) : null}

          <section className="vd-lang-section vd-lang-section--all" data-testid="language-picker-all">
            {!isSearching ? (
              <h2 className="vd-lang-section__title">{t('languagePicker.allSection')}</h2>
            ) : null}
            {visibleGroups.length > 0 ? (
              <div
                className="vd-lang-section__groups"
                data-testid={isSearching ? 'language-picker-search-results' : undefined}
              >
                {visibleGroups.map((group) => (
                  <section
                    key={group.initial}
                    className="vd-lang-group"
                    ref={(node) => registerGroupRef(group.initial, node)}
                    data-group-initial={group.initial}
                  >
                    <h3 className="vd-lang-group__title">{group.initial}</h3>
                    <div className="vd-lang-grid" role="listbox" aria-label={group.initial}>
                      {group.items.map((item) => renderOption(item))}
                    </div>
                  </section>
                ))}
              </div>
            ) : (
              <div className="vd-lang-empty" role="status">
                {t('languagePicker.empty')}
              </div>
            )}
          </section>
        </div>

        {showRail ? (
          <nav
            className="vd-lang-rail"
            aria-label={t('languagePicker.indexLabel')}
            data-testid="language-picker-rail"
          >
            {groups.map((group) => {
              const isActive = activeLetter === group.initial;
              return (
                <button
                  key={group.initial}
                  type="button"
                  className={isActive ? 'vd-lang-rail__btn vd-lang-rail__btn--active' : 'vd-lang-rail__btn'}
                  onClick={() => handleJumpToLetter(group.initial)}
                  aria-label={t('languagePicker.jumpTo', { letter: group.initial })}
                  aria-current={isActive ? 'true' : undefined}
                  data-testid={`language-rail-${group.initial}`}
                >
                  {group.initial}
                </button>
              );
            })}
          </nav>
        ) : null}
      </section>
    </main>
  );
}
