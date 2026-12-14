// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-08（選んだ状態の見え方）の続き：段階・状況の形の違う印と凡例（第10章 2.3「照合の段階、事件の状況…は段階ごとに
// 形の違う印と文字で示す（印の形は担当開発者が決め、画面の凡例に意味を書く）」、3.5 の G-12 の原本の印）。ui の段1設計 決め182。
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { MARKS } from '../src/components/StageMark.svelte';
import { MESSAGES } from '../src/lib/i18n';

const ROOT = join(__dirname, '..', '..');
const SRC = join(__dirname, '..', 'src');
const read = (p: string) => readFileSync(p, 'utf8');
const keysOf = (prefix: string) =>
  Object.keys(MESSAGES.ja)
    .filter((k) => k.startsWith(prefix))
    .map((k) => k.slice(prefix.length))
    .filter((k) => k !== 'priority' && !k.startsWith('result.'))
    .sort();

describe('stage marks and legends (第10章 2.3)', () => {
  it('every stage of each family has a mark, and the marks differ within a family', () => {
    expect(Object.keys(MARKS.match).sort()).toEqual(keysOf('match_level.'));
    expect(Object.keys(MARKS.status).sort()).toEqual(keysOf('status.'));
    expect(Object.keys(MARKS.original).sort()).toEqual(['changed', 'missing', 'unreadable']);
    for (const [family, marks] of Object.entries(MARKS))
      expect(new Set(Object.values(marks)).size, family).toBe(Object.keys(marks).length);
  });
  it('the screens put the mark by the text and show a legend', () => {
    for (const f of [
      'screens/G12',
      'screens/G13',
      'screens/G14',
      'screens/G15',
      'screens/G16',
      'components/MatchGroups',
    ])
      expect(read(join(SRC, `${f}.svelte`)), f).toContain('<StageMark');
    for (const f of ['G12', 'G13', 'G14', 'G15', 'G16'])
      expect(read(join(SRC, 'screens', `${f}.svelte`)), f).toContain('<StageLegend');
  });
  it('the provisional marks are in the list of provisional art (担当開発者が描くまで)', () => {
    expect(read(join(ROOT, 'assets', 'placeholders.txt'))).toContain('ui/src/components/StageMark.svelte');
  });
});
