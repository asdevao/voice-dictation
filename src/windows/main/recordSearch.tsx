import type { ReactNode } from 'react';
import type { HistoryItem } from '../../types/ipc';

function matchesAll(text: string, terms: string[]): boolean {
  const haystack = text.toLowerCase();
  return terms.every((term) => haystack.includes(term));
}

/** Splits a search string into lower-cased words (all of them must match). */
export function splitSearchTerms(query: string): string[] {
  return query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
}

/** Case-insensitive "every word is contained" match on source text + result text. */
export function recordMatchesQuery(
  item: Pick<HistoryItem, 'sourceText' | 'resultText'>,
  query: string,
): boolean {
  const terms = splitSearchTerms(query);
  if (terms.length === 0) {
    return true;
  }
  return matchesAll(`${item.sourceText}\n${item.resultText}`, terms);
}

/** Wraps every search hit in the text with `<mark>` elements. */
export function highlightSearchHits(text: string, query: string, markClassName: string): ReactNode {
  const terms = Array.from(
    new Set(
      splitSearchTerms(query)
        .filter((term) => term.length > 0)
        // Longest first so "abc" is not cut into "ab" + "c".
        .sort((a, b) => b.length - a.length),
    ),
  );
  if (terms.length === 0 || !text) {
    return text;
  }
  const escaped = terms.map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const matcher = new RegExp(`(${escaped.join('|')})`, 'gi');
  const parts = text.split(matcher);
  return parts.map((part, index) =>
    index % 2 === 1 ? (
      <mark key={`${part}-${index}`} className={markClassName}>
        {part}
      </mark>
    ) : (
      part
    ),
  );
}
