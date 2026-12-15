import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  COMMON_LANGUAGE_CODES,
  TARGET_LANGUAGES,
  findLanguageByCode,
  getCommonLanguages,
  getPinyinInitial,
  groupLanguagesByPinyin,
  searchLanguages,
  type TargetLanguage,
} from '../../src/i18n/languages';

interface RawJsonLanguage {
  code: string;
  zhLabel: string;
  nativeLabel: string;
}

describe('target languages dataset and helpers', () => {
  it('contains all 125 entries matching docs/design/i18n/target-languages.json', () => {
    const jsonPath = resolve(process.cwd(), 'docs/design/i18n/target-languages.json');
    const source = JSON.parse(readFileSync(jsonPath, 'utf8')) as RawJsonLanguage[];

    expect(source).toHaveLength(125);
    expect(TARGET_LANGUAGES).toHaveLength(125);

    for (let i = 0; i < source.length; i += 1) {
      expect(TARGET_LANGUAGES[i].code).toBe(source[i].code);
      expect(TARGET_LANGUAGES[i].zhName).toBe(source[i].zhLabel);
      expect(TARGET_LANGUAGES[i].nativeName).toBe(source[i].nativeLabel);
      expect(TARGET_LANGUAGES[i].enName.trim().length).toBeGreaterThan(0);
      expect(TARGET_LANGUAGES[i].pinyinInitial).toMatch(/^[A-Z]$/);
    }
  });

  it('exposes COMMON_LANGUAGE_CODES and resolves common languages in order without duplicates', () => {
    expect(COMMON_LANGUAGE_CODES).toEqual([
      'ko',
      'zh-CHS',
      'zh-Hans',
      'zh',
      'en',
      'ja',
      'es',
      'fr',
    ]);

    const common = getCommonLanguages();
    expect(common.map((l) => l.code)).toEqual(['ko', 'zh-CHS', 'en', 'ja', 'es', 'fr']);
    expect(findLanguageByCode('zh')?.code).toBe('zh-CHS');
    expect(findLanguageByCode('zh-Hans')?.code).toBe('zh-CHS');
  });

  it('maps pinyin initials accurately for a representative sample and falls back to #', () => {
    expect(getPinyinInitial('阿拉伯语')).toBe('A');
    expect(getPinyinInitial('德语')).toBe('D');
    expect(getPinyinInitial('俄语')).toBe('E');
    expect(getPinyinInitial('法语')).toBe('F');
    expect(getPinyinInitial('繁体中文')).toBe('F');
    expect(getPinyinInitial('韩语')).toBe('H');
    expect(getPinyinInitial('日语')).toBe('R');
    expect(getPinyinInitial('西班牙语')).toBe('X');
    expect(getPinyinInitial('英文')).toBe('Y');
    expect(getPinyinInitial('中文')).toBe('Z');
    expect(getPinyinInitial('藏语')).toBe('Z');
    expect(getPinyinInitial('巽他语')).toBe('X');
    expect(getPinyinInitial('鞑靼语')).toBe('D');
    expect(getPinyinInitial('123自定义')).toBe('#');
    expect(getPinyinInitial('')).toBe('#');
  });

  it('groups languages by pinyin initial in A-Z and # order', () => {
    const groups = groupLanguagesByPinyin();
    const total = groups.reduce((sum, g) => sum + g.items.length, 0);
    expect(total).toBe(125);

    const initials = groups.map((g) => g.initial);
    const sortedInitials = [...initials].sort();
    expect(initials).toEqual(sortedInitials);

    const groupZ = groups.find((g) => g.initial === 'Z');
    expect(groupZ?.items.map((l) => l.code)).toEqual(
      expect.arrayContaining(['zh-CHS', 'bo', 'jw']),
    );

    const groupR = groups.find((g) => g.initial === 'R');
    expect(groupR?.items.map((l) => l.code)).toEqual(expect.arrayContaining(['ja', 'sv']));

    const custom: TargetLanguage[] = [
      { code: 'custom-1', zhName: '123测试语', nativeName: '123', enName: 'Numeric', pinyinInitial: '#' },
      ...TARGET_LANGUAGES.slice(0, 3),
    ];
    const withHash = groupLanguagesByPinyin(custom);
    expect(withHash[withHash.length - 1].initial).toBe('#');
    expect(withHash[withHash.length - 1].items[0].code).toBe('custom-1');
  });

  it('searches languages by code, Chinese name, native name, and English name', () => {
    expect(searchLanguages('ja').some((l) => l.code === 'ja')).toBe(true);
    expect(searchLanguages('日语').map((l) => l.code)).toEqual(['ja']);
    expect(searchLanguages('한국어').map((l) => l.code)).toEqual(['ko']);
    expect(searchLanguages('portuguese').map((l) => l.code)).toEqual(['pt']);
    expect(searchLanguages('   ')).toHaveLength(125);
  });
});
