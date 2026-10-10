// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { describe, it, expect } from 'vitest';
import { gunzipSync } from 'node:zlib';
import { createHash } from 'node:crypto';
import { buildFixture, fixtureImages, NrsdCapture, CREATED, PNG_1X1 } from './fixture.mjs';

const dec = (b) => new TextDecoder().decode(b);
const sha = (b) => 'sha256:' + createHash('sha256').update(b).digest('hex');

describe('WACZ 1.1.1 の組み立て（第6章 2.2.1・2.2.2）', () => {
  it('ZIP の中身と datapackage の資源のハッシュ、digest の hash、signedData は空', async () => {
    const built = await buildFixture();
    const entries = NrsdCapture.zip.read(built.zip);
    const byPath = Object.fromEntries(entries.map((e) => [e.path, e.bytes]));
    expect(Object.keys(byPath)).toEqual([
      'archive/data.warc.gz',
      'indexes/index.cdx',
      'pages/pages.jsonl',
      'screenshots/page-1.png',
      'datapackage.json',
      'datapackage-digest.json',
    ]);
    const dp = JSON.parse(dec(byPath['datapackage.json']));
    expect(dp.profile).toBe('data-package');
    expect(dp.wacz_version).toBe('1.1.1');
    expect(dp.created).toBe(CREATED);
    expect(dp.software).toBe('nrsd-capture/1.0.0 (Node/22)');
    expect(dp.mainPageUrl).toBe('https://site.test/p?x=1');
    expect(dp.mainPageDate).toBe(CREATED);
    expect(dp.title).toBe('転載の頁');
    for (const r of dp.resources) {
      expect(r.name).toBe(r.path.slice(r.path.lastIndexOf('/') + 1));
      expect(r.hash).toBe(sha(byPath[r.path]));
      expect(r.bytes).toBe(byPath[r.path].length);
    }
    expect(dp.resources.map((r) => r.path)).toEqual([
      'archive/data.warc.gz',
      'indexes/index.cdx',
      'pages/pages.jsonl',
      'screenshots/page-1.png',
    ]);
    const digest = JSON.parse(dec(byPath['datapackage-digest.json']));
    expect(digest.path).toBe('datapackage.json');
    expect(digest.hash).toBe(sha(byPath['datapackage.json']));
    expect(digest.signedData).toEqual({});
    expect(built.digest.hash).toBe(digest.hash);
  });

  it('WARC は warcinfo・resource（頁と画像）・metadata の順で、全部のメンバーを zlib が戻せる', async () => {
    const built = await buildFixture();
    const byPath = Object.fromEntries(NrsdCapture.zip.read(built.zip).map((e) => [e.path, e.bytes]));
    const text = dec(new Uint8Array(gunzipSync(Buffer.from(byPath['archive/data.warc.gz']))));
    const types = [...text.matchAll(/^WARC-Type: (\w+)$/gm)].map((m) => m[1]);
    expect(types).toEqual(['warcinfo', 'resource', 'resource', 'metadata']);
    expect(text).toContain('WARC-Target-URI: https://site.test/p?x=1');
    expect(text).toContain('WARC-Target-URI: https://cdn.test/a.png');
    expect(text).toContain('Content-Type: image/png');
    expect(text).toContain('images-captured: 1');
    expect(text).toContain('images-failed: https://x.test/b');
    expect(text).toContain('screenshot-parts: 1');
    expect(text).toContain('viewport: 1200x800');
    expect(text).toContain('<!DOCTYPE html>');
  });

  it('索引は resource の2件、offset と length がメンバーの境界に合う', async () => {
    const built = await buildFixture();
    const byPath = Object.fromEntries(NrsdCapture.zip.read(built.zip).map((e) => [e.path, e.bytes]));
    const warc = byPath['archive/data.warc.gz'];
    const lines = dec(byPath['indexes/index.cdx']).trimEnd().split('\n');
    expect(lines).toHaveLength(2);
    expect(lines[0].startsWith('test,cdn)/a.png 20261010010203 ')).toBe(true);
    expect(lines[1].startsWith('test,site)/p?x=1 20261010010203 ')).toBe(true);
    for (const l of lines) {
      const v = JSON.parse(l.split(' ').slice(2).join(' '));
      const member = warc.subarray(Number(v.offset), Number(v.offset) + Number(v.length));
      expect(member[0]).toBe(0x1f);
      const rec = new Uint8Array(gunzipSync(Buffer.from(member)));
      const h = NrsdCapture.warc.parseHeaders(rec);
      expect(h['WARC-Target-URI']).toBe(v.url);
      expect(h['WARC-Block-Digest']).toBe(v.digest);
      expect(v.filename).toBe('data.warc.gz');
    }
  });

  it('pages.jsonl は見出しの行と頁の行', async () => {
    const built = await buildFixture();
    const byPath = Object.fromEntries(NrsdCapture.zip.read(built.zip).map((e) => [e.path, e.bytes]));
    const lines = dec(byPath['pages/pages.jsonl']).trimEnd().split('\n');
    expect(JSON.parse(lines[0])).toEqual({ format: 'json-pages-1.0', id: 'pages', title: 'All Pages' });
    const p = JSON.parse(lines[1]);
    expect(p.url).toBe('https://site.test/p?x=1');
    expect(p.ts).toBe(CREATED);
    expect(p.title).toBe('転載の頁');
  });

  it('上限（ファイル200）を超える画像は大きい物から落とす', async () => {
    const images = [];
    for (let i = 0; i < 210; i++) {
      images.push({
        src: 'https://cdn.test/' + i + '.png',
        type: 'image/png',
        bytes: new Uint8Array(10 + i),
      });
    }
    const built = await buildFixture({ images });
    const kept = 200 - 6 - 1;
    expect(built.dropped).toBe(210 - kept);
    expect(NrsdCapture.zip.read(built.zip).length).toBeLessThanOrEqual(200);
    const byPath = Object.fromEntries(NrsdCapture.zip.read(built.zip).map((e) => [e.path, e.bytes]));
    expect(dec(byPath['indexes/index.cdx']).trimEnd().split('\n')).toHaveLength(kept + 1);
  });

  it('保存の名前と data URL の上限', () => {
    const w = NrsdCapture.wacz;
    expect(w.downloadName('2026-10-10T01:02:03.456Z', 'https://www.Site.test/p')).toBe(
      'c2pa4cosplayer/capture-20261010T010203-www.site.test.wacz',
    );
    expect(w.downloadName('2026-10-10T01:02:03Z', 'not a url')).toBe(
      'c2pa4cosplayer/capture-20261010T010203-page.wacz',
    );
    expect(w.downloadName('2026-10-10T01:02:03Z', 'https://xn--wgv71a119e.jp/')).toMatch(
      /-xn--wgv71a119e\.jp\.wacz$/,
    );
    expect(w.fitsDataUrl(new Uint8Array(w.MAX_DATA_URL))).toBe(true);
    expect(w.fitsDataUrl(new Uint8Array(w.MAX_DATA_URL + 1))).toBe(false);
    expect(fixtureImages()[0].bytes).toBe(PNG_1X1);
  });
});
