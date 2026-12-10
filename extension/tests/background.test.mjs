// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 保存の完了からアプリへの受け渡し（第6章 2.2.2。段1設計 決め13）。背景（Chrome の service worker・Firefox の
// event page）は何もしない間に止められて大域の値を失うので、background.js を新しい文脈で読み直した形で確かめる。
import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const SRC = readFileSync(new URL('../background.js', import.meta.url), 'utf8');
const SELF = 'capture@c2pa4cosplayer.nrsd.jp';
const FILE = '/home/u/Downloads/c2pa4cosplayer/capture-20261211T010203-site.test.wacz';

/** 偽の拡張の API と、読み込んだ背景。読むたびに新しい背景（記憶は空）。 */
function background(items) {
  const changed = [];
  const tabs = [];
  const badges = [];
  // 記録を引く問いと、ブラウザが拡張に返した記録（`filenameRegex` があれば名前で絞る。DownloadQuery と同じ）
  const queries = [];
  const returned = [];
  const api = {
    runtime: { id: SELF, getManifest: () => ({ version: '1.0.0' }) },
    i18n: { getMessage: (k) => k },
    action: {
      onClicked: { addListener: () => {} },
      setBadgeText: async (o) => badges.push(o.text),
      setTitle: async () => {},
    },
    downloads: {
      onChanged: { addListener: (f) => changed.push(f) },
      search: async (q) => {
        queries.push(q);
        const got = items.filter(
          (i) => i.id === q.id && (!q.filenameRegex || new RegExp(q.filenameRegex).test(i.filename)),
        );
        returned.push(...got);
        return got;
      },
      download: async () => 1,
    },
    tabs: {
      create: async (o) => {
        tabs.push(o.url);
        return { id: 99 };
      },
      remove: async () => {},
    },
    scripting: { executeScript: async () => [] },
  };
  const ctx = { chrome: api, NrsdCapture: {}, URL, setTimeout: () => 0, navigator: { userAgent: '' } };
  ctx.globalThis = ctx;
  vm.createContext(ctx);
  vm.runInContext(SRC, ctx);
  const fire = async (delta) => {
    for (const f of changed) f(delta);
    for (let i = 0; i < 5; i++) await new Promise((r) => setImmediate(r));
  };
  return { fire, tabs, badges, queries, returned };
}

describe('保存の完了からアプリへの受け渡し（決め13）', () => {
  it('起き直した背景（記憶が空）でも、自分の拡張の .wacz の完了でアプリに渡す', async () => {
    const bg = background([{ id: 7, byExtensionId: SELF, filename: FILE }]);
    await bg.fire({ id: 7, state: { current: 'complete' } });
    expect(bg.tabs).toEqual(['c2pa4cosplayer://import?path=' + encodeURIComponent(FILE)]);
  });

  it('別の拡張・利用者のダウンロード、.wacz でない物は渡さない', async () => {
    const bg = background([
      { id: 8, byExtensionId: 'other@ext', filename: FILE },
      { id: 9, filename: FILE },
      { id: 10, byExtensionId: SELF, filename: '/home/u/Downloads/a.zip' },
    ]);
    for (const id of [8, 9, 10]) await bg.fire({ id, state: { current: 'complete' } });
    expect(bg.tabs).toEqual([]);
  });

  it('記録は名前の決まりで絞って引き、他のダウンロードの記録を受け取らない（P-14 の決め19）', async () => {
    const bg = background([{ id: 21, byExtensionId: 'other@ext', filename: '/home/u/Downloads/photo.jpg' }]);
    await bg.fire({ id: 21, state: { current: 'complete' } });
    expect(bg.tabs).toEqual([]);
    expect(bg.queries).toHaveLength(1);
    expect(typeof bg.queries[0].filenameRegex).toBe('string');
    expect(bg.returned).toEqual([]);
    // 名前の決まりは拡張の名前、ブラウザの重複の番号、Windows の区切りに合い、他の名前に合わない
    const re = new RegExp(bg.queries[0].filenameRegex);
    expect(re.test(FILE)).toBe(true);
    expect(
      re.test('C:\\Users\\u\\Downloads\\c2pa4cosplayer\\capture-20261211T010203-site.test (1).wacz'),
    ).toBe(true);
    expect(re.test('/home/u/Downloads/c2pa4cosplayer/capture-20261211T010203-site.test(1).wacz')).toBe(true);
    expect(re.test('/home/u/Downloads/photo.jpg')).toBe(false);
    expect(re.test('/home/u/Downloads/c2pa4cosplayer/notes.wacz')).toBe(false);
    expect(re.test('/home/u/Downloads/capture-20261211T010203-site.test.wacz')).toBe(false);
  });

  it('中断は渡さず ! を出す', async () => {
    const bg = background([{ id: 11, byExtensionId: SELF, filename: FILE }]);
    await bg.fire({ id: 11, state: { current: 'interrupted' } });
    expect(bg.tabs).toEqual([]);
    expect(bg.badges).toContain('!');
  });
});
