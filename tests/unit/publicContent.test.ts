import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * This repository is public. These rules fail when a file contains the kinds of values that must
 * stay out of it: an account name inside a local path, an e-mail address, the address of a machine
 * that is not on this computer, a 32-character hexadecimal string, a Windows account identifier or
 * an audio device identifier or an identifier of a local tool session.
 *
 * Allowed instead: placeholders such as `C:\Users\<user>\...`, loopback addresses such as
 * `127.0.0.1`, and reserved example domains such as `example.com` and `.test`.
 */

const SKIPPED_PATHS = /(^|[\\/])(node_modules|target|dist)([\\/]|$)|\.lock$|pnpm-lock\.yaml$/;
const ALLOWED_ACCOUNT_NAME = /^[<%$]|^(Public|Default)$/;
const ALLOWED_EMAIL_SUFFIX =
  /(?:^|\.)(?:example\.(?:com|org|net)|test|invalid|local|localhost)$|@users\.noreply\.github\.com$|@[23]x(?:-[A-Za-z0-9_-]+)?\.(?:png|jpe?g|webp)$/i;
const ALLOWED_IP_ADDRESSES = new Set(['127.0.0.1', '0.0.0.0', '255.255.255.255']);

type Rule = {
  name: string;
  pattern: RegExp;
  appliesTo: (file: string) => boolean;
  isAllowed?: (match: string) => boolean;
  mask: (match: string) => string;
};

const isMarkdown = (file: string): boolean => file.endsWith('.md');

const RULES: Rule[] = [
  {
    name: 'local path that contains an account name',
    pattern: /(?:[A-Za-z]:[\\/]{1,4}Users[\\/]{1,4}|\/c\/Users\/|\/home\/)([A-Za-z0-9._\-<>$%{}:]+)/g,
    appliesTo: () => true,
    isAllowed: (match) => ALLOWED_ACCOUNT_NAME.test(match.replace(/^.*[\\/]/, '')),
    mask: (match) => match.replace(/([\\/])[^\\/]+$/, '$1***'),
  },
  {
    name: 'e-mail address',
    pattern: /[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}/g,
    appliesTo: isMarkdown,
    isAllowed: (match) => ALLOWED_EMAIL_SUFFIX.test(match),
    mask: (match) => `${match.slice(0, 2)}***${match.slice(match.indexOf('@'))}`,
  },
  {
    name: 'IP address that is not a loopback address',
    pattern: /(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])/g,
    appliesTo: isMarkdown,
    isAllowed: (match) => ALLOWED_IP_ADDRESSES.has(match),
    mask: (match) => `${match.split('.').slice(0, 2).join('.')}.*.*`,
  },
  {
    name: '32-character hexadecimal string',
    pattern: /(?<![A-Za-z0-9])[0-9a-fA-F]{32}(?![A-Za-z0-9])/g,
    appliesTo: () => true,
    mask: (match) => `${match.slice(0, 4)}…`,
  },
  {
    name: 'Windows account identifier',
    pattern: /S-1-5-21-\d+-\d+-\d+/g,
    appliesTo: () => true,
    mask: () => 'S-1-5-21-***',
  },
  {
    name: 'audio device identifier',
    pattern: /\{0\.0\.1\.00000000\}\.\{[0-9a-fA-F-]{36}\}/g,
    appliesTo: () => true,
    mask: () => '{0.0.1.00000000}.{***}',
  },
  {
    name: 'local tool session identifier',
    pattern: /(?<![A-Za-z0-9])ses_[0-9A-Za-z]{16,}(?![A-Za-z0-9])/g,
    appliesTo: () => true,
    mask: (match) => `${match.slice(0, 4)}***`,
  },
];

function listRepositoryFiles(): string[] {
  try {
    return execFileSync('git', ['ls-files', '-co', '--exclude-standard'], { encoding: 'utf8' })
      .split('\n')
      .map((file) => file.trim())
      .filter((file) => file.length > 0 && !SKIPPED_PATHS.test(file));
  } catch {
    return [];
  }
}

function readText(path: string): string | null {
  let content: Buffer;
  try {
    content = readFileSync(path);
  } catch {
    return null;
  }
  if (content.subarray(0, 8000).includes(0)) {
    return null;
  }
  return content.toString('utf8');
}

function lineNumber(text: string, index: number): number {
  return text.slice(0, index).split('\n').length;
}

describe('public repository content', () => {
  const repositoryRoot = process.cwd();
  const files = listRepositoryFiles();

  it('can list the files of the repository', () => {
    expect(files.length).toBeGreaterThan(50);
  });

  it.skipIf(files.length === 0)('does not track the local reference material', () => {
    // Reference material derived from the original application stays on this machine only
    // (`docs/local-reference/`, listed in `.gitignore`).
    const tracked = files.filter((file) => /(^|[\\/])local-reference[\\/]/.test(file));
    expect(tracked, 'local reference material must stay out of the repository').toEqual([]);
  });

  it.skipIf(files.length === 0)('contains no value that must stay private', () => {
    const findings: string[] = [];
    let scanned = 0;
    for (const file of files) {
      const text = readText(join(repositoryRoot, file));
      if (text === null) {
        continue;
      }
      scanned += 1;
      for (const rule of RULES) {
        if (!rule.appliesTo(file)) {
          continue;
        }
        for (const match of text.matchAll(rule.pattern)) {
          if (rule.isAllowed?.(match[0])) {
            continue;
          }
          findings.push(`${file}:${lineNumber(text, match.index ?? 0)} ${rule.name}: ${rule.mask(match[0])}`);
        }
      }
    }
    expect(scanned).toBeGreaterThan(50);
    expect(findings, 'values that must stay private were found').toEqual([]);
  });
});
