export interface TargetLanguage {
  code: string;
  zhName: string;
  nativeName: string;
  enName: string;
  pinyinInitial: string;
}

export interface LanguageGroup {
  initial: string;
  items: TargetLanguage[];
}

export const COMMON_LANGUAGE_CODES = [
  'ko',
  'zh-CHS',
  'zh-Hans',
  'zh',
  'en',
  'ja',
  'es',
  'fr',
] as const;

export const PINYIN_INDEX_LETTERS = [
  'A', 'B', 'C', 'D', 'E', 'F', 'G',
  'H', 'I', 'J', 'K', 'L', 'M', 'N',
  'O', 'P', 'Q', 'R', 'S', 'T', 'U',
  'V', 'W', 'X', 'Y', 'Z', '#',
] as const;

/**
 * First-character Pinyin initial lookup table covering every Chinese language
 * name in TARGET_LANGUAGES (125 entries), including polyphonic characters
 * disambiguated for language names (e.g. 藏语 -> Z).
 */
const FIRST_CHAR_PINYIN_INITIAL: Readonly<Record<string, string>> = {
  阿: 'A',
  爱: 'A',
  奥: 'A',
  巴: 'B',
  白: 'B',
  保: 'B',
  冰: 'B',
  波: 'B',
  达: 'D',
  鞑: 'D',
  丹: 'D',
  德: 'D',
  迪: 'D',
  俄: 'E',
  法: 'F',
  繁: 'F',
  菲: 'F',
  斐: 'F',
  芬: 'F',
  弗: 'F',
  高: 'G',
  格: 'G',
  古: 'G',
  哈: 'H',
  海: 'H',
  韩: 'H',
  豪: 'H',
  荷: 'H',
  加: 'J',
  捷: 'J',
  卡: 'K',
  柯: 'K',
  科: 'K',
  克: 'K',
  库: 'K',
  拉: 'L',
  老: 'L',
  立: 'L',
  卢: 'L',
  罗: 'L',
  马: 'M',
  毛: 'M',
  蒙: 'M',
  孟: 'M',
  缅: 'M',
  苗: 'M',
  南: 'N',
  尼: 'N',
  挪: 'N',
  旁: 'P',
  葡: 'P',
  普: 'P',
  齐: 'Q',
  日: 'R',
  瑞: 'R',
  萨: 'S',
  塞: 'S',
  僧: 'S',
  世: 'S',
  斯: 'S',
  苏: 'S',
  宿: 'S',
  索: 'S',
  塔: 'T',
  泰: 'T',
  汤: 'T',
  提: 'T',
  土: 'T',
  威: 'W',
  维: 'W',
  乌: 'W',
  西: 'X',
  希: 'X',
  夏: 'X',
  信: 'X',
  匈: 'X',
  修: 'X',
  巽: 'X',
  亚: 'Y',
  伊: 'Y',
  意: 'Y',
  因: 'Y',
  印: 'Y',
  英: 'Y',
  尤: 'Y',
  约: 'Y',
  越: 'Y',
  粤: 'Y',
  藏: 'Z',
  爪: 'Z',
  中: 'Z',
};

export function getPinyinInitial(label: string): string {
  const trimmed = label.trim();
  if (!trimmed) {
    return '#';
  }
  const firstChar = trimmed[0];
  const mapped = FIRST_CHAR_PINYIN_INITIAL[firstChar];
  if (mapped) {
    return mapped;
  }
  if (/^[A-Za-z]$/.test(firstChar)) {
    return firstChar.toUpperCase();
  }
  return '#';
}

interface RawTargetLanguage {
  code: string;
  zhName: string;
  nativeName: string;
  enName: string;
}

const RAW_TARGET_LANGUAGES: readonly RawTargetLanguage[] = [
  { code: 'af', zhName: '南非荷兰语', nativeName: 'Afrikaans', enName: 'Afrikaans' },
  { code: 'am', zhName: '阿姆哈拉语', nativeName: 'አማርኛ', enName: 'Amharic' },
  { code: 'ar', zhName: '阿拉伯语', nativeName: 'العربية', enName: 'Arabic' },
  { code: 'as', zhName: '阿萨姆语', nativeName: 'অসমীয়া', enName: 'Assamese' },
  { code: 'az', zhName: '阿塞拜疆语', nativeName: 'Azərbaycanca', enName: 'Azerbaijani' },
  { code: 'ba', zhName: '巴什基尔语；巴什卡尔文', nativeName: 'Башҡортса', enName: 'Bashkir' },
  { code: 'be', zhName: '白俄罗斯语', nativeName: 'Беларуская', enName: 'Belarusian' },
  { code: 'bg', zhName: '保加利亚语', nativeName: 'Български', enName: 'Bulgarian' },
  { code: 'bn', zhName: '孟加拉语', nativeName: 'বাংলা', enName: 'Bengali' },
  { code: 'bo', zhName: '藏语', nativeName: 'བོད་ཡིག', enName: 'Tibetan' },
  { code: 'bs', zhName: '波斯尼亚语', nativeName: 'Bosanski', enName: 'Bosnian' },
  { code: 'ca', zhName: '加泰隆语', nativeName: 'Català', enName: 'Catalan' },
  { code: 'ceb', zhName: '宿务语', nativeName: 'Cebuano', enName: 'Cebuano' },
  { code: 'co', zhName: '科西嘉语', nativeName: 'Corsu', enName: 'Corsican' },
  { code: 'cs', zhName: '捷克语', nativeName: 'Čeština', enName: 'Czech' },
  { code: 'cy', zhName: '威尔士语', nativeName: 'Cymraeg', enName: 'Welsh' },
  { code: 'da', zhName: '丹麦语', nativeName: 'Dansk', enName: 'Danish' },
  { code: 'de', zhName: '德语', nativeName: 'Deutsch', enName: 'German' },
  { code: 'dv', zhName: '迪维希语', nativeName: 'ދިވެހި', enName: 'Divehi' },
  { code: 'el', zhName: '希腊语', nativeName: 'Ελληνικά', enName: 'Greek' },
  { code: 'en', zhName: '英语', nativeName: 'English', enName: 'English' },
  { code: 'eo', zhName: '世界语', nativeName: 'Esperanto', enName: 'Esperanto' },
  { code: 'es', zhName: '西班牙语', nativeName: 'Español', enName: 'Spanish' },
  { code: 'et', zhName: '爱沙尼亚语', nativeName: 'Eesti', enName: 'Estonian' },
  { code: 'eu', zhName: '巴斯克语', nativeName: 'Euskara', enName: 'Basque' },
  { code: 'fa', zhName: '波斯语', nativeName: 'فارسی', enName: 'Persian' },
  { code: 'fi', zhName: '芬兰语', nativeName: 'Suomi', enName: 'Finnish' },
  { code: 'fj', zhName: '斐济语', nativeName: 'Vosa Vakaviti', enName: 'Fijian' },
  { code: 'fr', zhName: '法语', nativeName: 'Français', enName: 'French' },
  { code: 'fy', zhName: '弗里西语', nativeName: 'Frysk', enName: 'Western Frisian' },
  { code: 'ga', zhName: '爱尔兰语', nativeName: 'Gaeilge', enName: 'Irish' },
  { code: 'gd', zhName: '苏格兰盖尔语', nativeName: 'Gàidhlig', enName: 'Scottish Gaelic' },
  { code: 'gl', zhName: '加利西亚语', nativeName: 'Galego', enName: 'Galician' },
  { code: 'gu', zhName: '古吉拉特语', nativeName: 'ગુજરાતી', enName: 'Gujarati' },
  { code: 'ha', zhName: '豪萨语', nativeName: 'Hausa', enName: 'Hausa' },
  { code: 'haw', zhName: '夏威夷语', nativeName: 'ʻŌlelo Hawaiʻi', enName: 'Hawaiian' },
  { code: 'he', zhName: '希伯来语', nativeName: 'עברית', enName: 'Hebrew' },
  { code: 'hi', zhName: '印地语', nativeName: 'हिन्दी', enName: 'Hindi' },
  { code: 'hmn', zhName: '苗族语', nativeName: 'Hmoob', enName: 'Hmong' },
  { code: 'hr', zhName: '克罗地亚语', nativeName: 'Hrvatski', enName: 'Croatian' },
  { code: 'ht', zhName: '海地克里奥尔语', nativeName: 'Kreyòl ayisyen', enName: 'Haitian Creole' },
  { code: 'hu', zhName: '匈牙利语', nativeName: 'Magyar', enName: 'Hungarian' },
  { code: 'hy', zhName: '亚美尼亚语', nativeName: 'Հայերեն', enName: 'Armenian' },
  { code: 'id', zhName: '印度尼西亚语', nativeName: 'Bahasa Indonesia', enName: 'Indonesian' },
  { code: 'ig', zhName: '伊博语', nativeName: 'Igbo', enName: 'Igbo' },
  { code: 'is', zhName: '冰岛语', nativeName: 'Íslenska', enName: 'Icelandic' },
  { code: 'it', zhName: '意大利语', nativeName: 'Italiano', enName: 'Italian' },
  { code: 'iu', zhName: '因纽特语', nativeName: 'ᐃᓄᒃᑎᑐᑦ', enName: 'Inuktitut' },
  { code: 'ja', zhName: '日语', nativeName: '日本語', enName: 'Japanese' },
  { code: 'jw', zhName: '爪哇语', nativeName: 'Basa Jawa', enName: 'Javanese' },
  { code: 'ka', zhName: '格鲁吉亚语', nativeName: 'ქართული', enName: 'Georgian' },
  { code: 'kk', zhName: '哈萨克语', nativeName: 'Қазақша', enName: 'Kazakh' },
  { code: 'km', zhName: '高棉语', nativeName: 'ខ្មែរ', enName: 'Khmer' },
  { code: 'kn', zhName: '卡纳达语', nativeName: 'ಕನ್ನಡ', enName: 'Kannada' },
  { code: 'ko', zhName: '韩语', nativeName: '한국어', enName: 'Korean' },
  { code: 'ku', zhName: '库尔德语', nativeName: 'Kurdî', enName: 'Kurdish' },
  { code: 'ky', zhName: '柯尔克孜语', nativeName: 'Кыргызча', enName: 'Kyrgyz' },
  { code: 'la', zhName: '拉丁语', nativeName: 'Latina', enName: 'Latin' },
  { code: 'lb', zhName: '卢森堡语', nativeName: 'Lëtzebuergesch', enName: 'Luxembourgish' },
  { code: 'lo', zhName: '老挝语', nativeName: 'ລາວ', enName: 'Lao' },
  { code: 'lt', zhName: '立陶宛语', nativeName: 'Lietuvių', enName: 'Lithuanian' },
  { code: 'lv', zhName: '拉脱维亚语', nativeName: 'Latviešu', enName: 'Latvian' },
  { code: 'mg', zhName: '马尔加什语', nativeName: 'Malagasy', enName: 'Malagasy' },
  { code: 'mi', zhName: '毛利语', nativeName: 'Te reo Māori', enName: 'Maori' },
  { code: 'mk', zhName: '马其顿语', nativeName: 'Македонски', enName: 'Macedonian' },
  { code: 'ml', zhName: '马拉雅拉姆语', nativeName: 'മലയാളം', enName: 'Malayalam' },
  { code: 'mn', zhName: '蒙古语', nativeName: 'Монгол', enName: 'Mongolian' },
  { code: 'mr', zhName: '马拉地语', nativeName: 'मराठी', enName: 'Marathi' },
  { code: 'ms', zhName: '马来语', nativeName: 'Bahasa Melayu', enName: 'Malay' },
  { code: 'mt', zhName: '马耳他语', nativeName: 'Malti', enName: 'Maltese' },
  { code: 'mww', zhName: '白苗语', nativeName: 'Hmoob Dawb', enName: 'Hmong Daw' },
  { code: 'my', zhName: '缅甸语', nativeName: 'မြန်မာဘာသာ', enName: 'Burmese' },
  { code: 'ne', zhName: '尼泊尔语', nativeName: 'नेपाली', enName: 'Nepali' },
  { code: 'nl', zhName: '荷兰语', nativeName: 'Nederlands', enName: 'Dutch' },
  { code: 'no', zhName: '挪威语', nativeName: 'Norsk', enName: 'Norwegian' },
  { code: 'ny', zhName: '齐切瓦语', nativeName: 'Chichewa', enName: 'Chichewa' },
  { code: 'or', zhName: '奥里亚语', nativeName: 'ଓଡ଼ିଆ', enName: 'Odia' },
  { code: 'otq', zhName: '克雷塔罗奥托米语', nativeName: 'Hñähñu', enName: 'Queretaro Otomi' },
  { code: 'pa', zhName: '旁遮普语', nativeName: 'ਪੰਜਾਬੀ', enName: 'Punjabi' },
  { code: 'pl', zhName: '波兰语', nativeName: 'Polski', enName: 'Polish' },
  { code: 'prs', zhName: '达里语', nativeName: 'دری', enName: 'Dari' },
  { code: 'ps', zhName: '普什图语', nativeName: 'پښتو', enName: 'Pashto' },
  { code: 'pt', zhName: '葡萄牙语', nativeName: 'Português', enName: 'Portuguese' },
  { code: 'ro', zhName: '罗马尼亚语', nativeName: 'Română', enName: 'Romanian' },
  { code: 'ru', zhName: '俄语', nativeName: 'Русский', enName: 'Russian' },
  { code: 'rw', zhName: '卢旺达语', nativeName: 'Ikinyarwanda', enName: 'Kinyarwanda' },
  { code: 'sd', zhName: '信德语', nativeName: 'سنڌي', enName: 'Sindhi' },
  { code: 'si', zhName: '僧伽罗语', nativeName: 'සිංහල', enName: 'Sinhala' },
  { code: 'sk', zhName: '斯洛伐克语', nativeName: 'Slovenčina', enName: 'Slovak' },
  { code: 'sl', zhName: '斯洛文尼亚语', nativeName: 'Slovenščina', enName: 'Slovenian' },
  { code: 'sm', zhName: '萨摩亚语', nativeName: 'Gagana Sāmoa', enName: 'Samoan' },
  { code: 'sn', zhName: '修纳语', nativeName: 'ChiShona', enName: 'Shona' },
  { code: 'so', zhName: '索马里语', nativeName: 'Soomaali', enName: 'Somali' },
  { code: 'sq', zhName: '阿尔巴尼亚语', nativeName: 'Shqip', enName: 'Albanian' },
  { code: 'sr-Cyrl', zhName: '塞尔维亚语(西里尔文)', nativeName: 'Српски', enName: 'Serbian (Cyrillic)' },
  { code: 'sr-Latn', zhName: '塞尔维亚语(拉丁文)', nativeName: 'Srpski', enName: 'Serbian (Latin)' },
  { code: 'st', zhName: '塞索托语', nativeName: 'Sesotho', enName: 'Sesotho' },
  { code: 'su', zhName: '巽他语', nativeName: 'Basa Sunda', enName: 'Sundanese' },
  { code: 'sv', zhName: '瑞典语', nativeName: 'Svenska', enName: 'Swedish' },
  { code: 'sw', zhName: '斯瓦希里语', nativeName: 'Kiswahili', enName: 'Swahili' },
  { code: 'ta', zhName: '泰米尔语', nativeName: 'தமிழ்', enName: 'Tamil' },
  { code: 'te', zhName: '泰卢固语', nativeName: 'తెలుగు', enName: 'Telugu' },
  { code: 'tg', zhName: '塔吉克语', nativeName: 'Тоҷикӣ', enName: 'Tajik' },
  { code: 'th', zhName: '泰语', nativeName: 'ไทย', enName: 'Thai' },
  { code: 'ti', zhName: '提格利尼亚语', nativeName: 'ትግርኛ', enName: 'Tigrinya' },
  { code: 'tk', zhName: '土库曼语', nativeName: 'Türkmençe', enName: 'Turkmen' },
  { code: 'tl', zhName: '菲律宾语', nativeName: 'Filipino', enName: 'Filipino' },
  { code: 'tlh', zhName: '克林贡语', nativeName: 'tlhIngan Hol', enName: 'Klingon' },
  { code: 'to', zhName: '汤加语', nativeName: 'Lea fakatonga', enName: 'Tongan' },
  { code: 'tr', zhName: '土耳其语', nativeName: 'Türkçe', enName: 'Turkish' },
  { code: 'tt', zhName: '鞑靼语', nativeName: 'Татарча', enName: 'Tatar' },
  { code: 'ty', zhName: '塔希提语', nativeName: 'Reo Tahiti', enName: 'Tahitian' },
  { code: 'ug', zhName: '维语', nativeName: 'ئۇيغۇرچە', enName: 'Uyghur' },
  { code: 'uk', zhName: '乌克兰语', nativeName: 'Українська', enName: 'Ukrainian' },
  { code: 'ur', zhName: '乌尔都语', nativeName: 'اردو', enName: 'Urdu' },
  { code: 'uz', zhName: '乌兹别克语', nativeName: 'Oʻzbekcha', enName: 'Uzbek' },
  { code: 'vi', zhName: '越南语', nativeName: 'Tiếng Việt', enName: 'Vietnamese' },
  { code: 'xh', zhName: '南非科萨语', nativeName: 'isiXhosa', enName: 'Xhosa' },
  { code: 'yi', zhName: '意第绪语', nativeName: 'ייִדיש', enName: 'Yiddish' },
  { code: 'yo', zhName: '约鲁巴语', nativeName: 'Yorùbá', enName: 'Yoruba' },
  { code: 'yua', zhName: '尤卡坦玛雅语', nativeName: 'Maaya t’aan', enName: 'Yucatec Maya' },
  { code: 'yue', zhName: '粤语', nativeName: '粵語', enName: 'Cantonese' },
  { code: 'zh-CHS', zhName: '中文', nativeName: '简体中文', enName: 'Chinese (Simplified)' },
  { code: 'zh-CHT', zhName: '繁体中文', nativeName: '繁體中文', enName: 'Chinese (Traditional)' },
  { code: 'zu', zhName: '南非祖鲁语', nativeName: 'isiZulu', enName: 'Zulu' },
];

export const TARGET_LANGUAGES: readonly TargetLanguage[] = RAW_TARGET_LANGUAGES.map((entry) => ({
  ...entry,
  pinyinInitial: getPinyinInitial(entry.zhName),
}));

const LANGUAGE_BY_CODE = new Map<string, TargetLanguage>(
  TARGET_LANGUAGES.map((lang) => [lang.code, lang]),
);

const CODE_ALIASES: Readonly<Record<string, string>> = {
  zh: 'zh-CHS',
  'zh-Hans': 'zh-CHS',
  'zh-CN': 'zh-CHS',
  'zh-Hant': 'zh-CHT',
  'zh-TW': 'zh-CHT',
};

export function findLanguageByCode(code: string): TargetLanguage | undefined {
  const exact = LANGUAGE_BY_CODE.get(code);
  if (exact) {
    return exact;
  }
  const alias = CODE_ALIASES[code];
  if (alias) {
    return LANGUAGE_BY_CODE.get(alias);
  }
  const lower = code.toLowerCase();
  return TARGET_LANGUAGES.find((lang) => lang.code.toLowerCase() === lower);
}

export function getCommonLanguages(): TargetLanguage[] {
  const seen = new Set<string>();
  const result: TargetLanguage[] = [];
  for (const code of COMMON_LANGUAGE_CODES) {
    const lang = LANGUAGE_BY_CODE.get(code);
    if (lang && !seen.has(lang.code)) {
      seen.add(lang.code);
      result.push(lang);
    }
  }
  return result;
}

export function groupLanguagesByPinyin(
  languages: readonly TargetLanguage[] = TARGET_LANGUAGES,
): LanguageGroup[] {
  const buckets = new Map<string, TargetLanguage[]>();
  for (const lang of languages) {
    const initial = lang.pinyinInitial || getPinyinInitial(lang.zhName);
    const key = /^[A-Z]$/.test(initial) ? initial : '#';
    const list = buckets.get(key);
    if (list) {
      list.push(lang);
    } else {
      buckets.set(key, [lang]);
    }
  }

  const groups: LanguageGroup[] = [];
  for (const letter of PINYIN_INDEX_LETTERS) {
    const items = buckets.get(letter);
    if (items && items.length > 0) {
      groups.push({
        initial: letter,
        items: [...items].sort((a, b) => a.zhName.localeCompare(b.zhName, 'zh-CN')),
      });
    }
  }
  return groups;
}

export function searchLanguages(
  query: string,
  languages: readonly TargetLanguage[] = TARGET_LANGUAGES,
): TargetLanguage[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) {
    return [...languages];
  }
  return languages.filter(
    (lang) =>
      lang.code.toLowerCase().includes(normalized) ||
      lang.zhName.toLowerCase().includes(normalized) ||
      lang.nativeName.toLowerCase().includes(normalized) ||
      lang.enName.toLowerCase().includes(normalized),
  );
}
