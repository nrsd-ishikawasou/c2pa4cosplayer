// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { describe, it, expect } from 'vitest';
import { gunzipSync } from 'node:zlib';
import { createHash } from 'node:crypto';
import zip from '../lib/zip.js';
import gzip from '../lib/gzip.js';
import warc from '../lib/warc.js';
import cdxj from '../lib/cdxj.js';
import stitch from '../lib/stitch.js';

const enc = (s) => new TextEncoder().encode(s);
const dec = (b) => new TextDecoder().decode(b);
const sha = (b) => createHash('sha256').update(b).digest('hex');

describe('WARC 1.1 の記録', () => {
  it('見出し・Content-Length・ブロックのハッシュ・末尾の CRLF CRLF（ISO 28500）', async () => {
    const body = enc('<html>x</html>');
    const info = await warc.warcinfo('2026-10-10T01:02:03Z', 'nrsd-capture/1.0.0 (Node/22)');
    const r = await warc.resource(
      '2026-10-10T01:02:03Z',
      info.id,
      'https://site.test/p',
      'text/html; charset=utf-8',
      body,
    );
    const h = warc.parseHeaders(r.bytes);
    expect(h.version).toBe('WARC/1.1');
    expect(h['WARC-Type']).toBe('resource');
    expect(h['WARC-Date']).toBe('2026-10-10T01:02:03Z');
    expect(h['WARC-Record-ID']).toMatch(/^<urn:uuid:[0-9a-f-]{36}>$/);
    expect(h['WARC-Target-URI']).toBe('https://site.test/p');
    expect(h['WARC-Warcinfo-ID']).toBe(info.id);
    expect(h['Content-Type']).toBe('text/html; charset=utf-8');
    expect(Number(h['Content-Length'])).toBe(body.length);
    expect(h['WARC-Block-Digest']).toBe('sha256:' + sha(body));
    expect(r.digest).toBe(h['WARC-Block-Digest']);
    const text = dec(r.bytes);
    expect(text.endsWith('</html>\r\n\r\n')).toBe(true);
    const infoText = dec(info.bytes);
    expect(infoText).toContain('WARC-Type: warcinfo');
    expect(infoText).toContain('software: nrsd-capture/1.0.0 (Node/22)\r\nformat: WARC File Format 1.1');
  });

  it('metadata は warc-fields で、改行を含む値は1行に潰す', async () => {
    const info = await warc.warcinfo('2026-10-10T00:00:00Z', 's');
    const m = await warc.metadata('2026-10-10T00:00:00Z', info.id, 'https://a.test/', [
      ['page-title', 'two\nlines'],
      ['images-failed', 'https://a.test/x https://a.test/y'],
    ]);
    const t = dec(m.bytes);
    expect(t).toContain('Content-Type: application/warc-fields');
    expect(t).toContain('page-title: two lines\r\n');
  });

  it('gzip のメンバーをつないだ物を zlib が全部戻せる（記録ごとに1メンバー）', async () => {
    const a = enc('A'.repeat(1000));
    const b = enc('B'.repeat(10));
    const ga = await gzip.member(a);
    const gb = await gzip.member(b);
    expect(ga[0]).toBe(0x1f);
    expect(ga[1]).toBe(0x8b);
    const back = gunzipSync(Buffer.concat([ga, gb]));
    expect(back.length).toBe(1010);
    expect(dec(zip.concat([a, b]))).toBe(dec(new Uint8Array(back)));
  });
});

describe('CDXJ', () => {
  it('SURT は core-case の surt と同じ（www. を外し、逆順、`)`、経路、問い合わせ）', () => {
    expect(cdxj.surt('https://www.Example.com/a/b?x=1')).toBe('com,example)/a/b?x=1');
    expect(cdxj.surt('http://sub.site.test:8080/')).toBe('test,site,sub:8080)/');
    expect(cdxj.surt('https://site.test/p#frag')).toBe('test,site)/p');
  });

  it('14桁の時刻と、バイトの順の並び', () => {
    expect(cdxj.ts14('2026-10-10T01:02:03.456Z')).toBe('20261010010203');
    const text = cdxj.index(
      [
        {
          url: 'https://z.test/1',
          ts: '2026-10-10T00:00:00Z',
          mime: 'image/png',
          digest: 'sha256:a',
          offset: 10,
          length: 5,
        },
        {
          url: 'https://a.test/2',
          ts: '2026-10-10T00:00:00Z',
          mime: 'text/html',
          digest: 'sha256:b',
          offset: 0,
          length: 10,
        },
      ],
      'data.warc.gz',
    );
    const lines = text.trimEnd().split('\n');
    expect(lines).toHaveLength(2);
    expect(lines[0].startsWith('test,a)/2 20261010000000 ')).toBe(true);
    const v = JSON.parse(lines[0].split(' ').slice(2).join(' '));
    expect(v).toEqual({
      url: 'https://a.test/2',
      mime: 'text/html',
      digest: 'sha256:b',
      length: '10',
      offset: '0',
      filename: 'data.warc.gz',
    });
    expect(cdxj.index([], 'x')).toBe('');
  });
});

describe('画面の継ぎ足しの計画', () => {
  it('見えている高さごとに送り、最後は末尾に合わせる', () => {
    expect(stitch.plan(2500, 1000)).toEqual([0, 1000, 1500]);
    expect(stitch.plan(500, 1000)).toEqual([0]);
    expect(stitch.plan(0, 800)).toEqual([0]);
    expect(stitch.plan(2000, 1000)).toEqual([0, 1000]);
  });
});
