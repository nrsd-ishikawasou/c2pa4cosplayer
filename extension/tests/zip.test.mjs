// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { describe, it, expect } from 'vitest';
import zip from '../lib/zip.js';
import base64 from '../lib/base64.js';

const enc = (s) => new TextEncoder().encode(s);
const dec = (b) => new TextDecoder().decode(b);

describe('zip（STORE）', () => {
  it('CRC-32 は既知の値（"123456789" → cbf43926）', () => {
    expect(zip.crc32(enc('123456789'))).toBe(0xcbf43926);
    expect(zip.crc32(new Uint8Array(0))).toBe(0);
  });

  it('書いて読める。名前は UTF-8、順は与えた順、署名と EOCD', () => {
    const entries = [
      { path: 'archive/data.warc.gz', bytes: enc('hello') },
      { path: 'ünï/名前.bin', bytes: new Uint8Array([0, 1, 2, 255]) },
      { path: 'empty', bytes: new Uint8Array(0) },
    ];
    const z = zip.write(entries, new Date('2026-10-10T12:34:56Z'));
    expect(Array.from(z.slice(0, 4))).toEqual([0x50, 0x4b, 0x03, 0x04]);
    const back = zip.read(z);
    expect(back.map((e) => e.path)).toEqual(entries.map((e) => e.path));
    expect(dec(back[0].bytes)).toBe('hello');
    expect(Array.from(back[1].bytes)).toEqual([0, 1, 2, 255]);
    expect(back[2].bytes.length).toBe(0);
    // 局所の見出しの旗は UTF-8（bit 11）、方式は STORE
    const dv = new DataView(z.buffer);
    expect(dv.getUint16(6, true)).toBe(0x0800);
    expect(dv.getUint16(8, true)).toBe(0);
  });

  it('改ざんは CRC で分かる', () => {
    const z = zip.write([{ path: 'a', bytes: enc('abc') }]);
    z[30 + 1] ^= 0x01; // 'a' の中身の先頭（見出し30 + 名前1）
    expect(() => zip.read(z)).toThrow(/crc/);
  });
});

describe('base64', () => {
  it('往復が Node の Buffer と一致する', () => {
    const bytes = new Uint8Array(1000);
    for (let i = 0; i < bytes.length; i++) bytes[i] = (i * 7 + 3) & 255;
    for (const n of [0, 1, 2, 3, 4, 5, 999, 1000]) {
      const s = base64.encode(bytes.subarray(0, n));
      expect(s).toBe(Buffer.from(bytes.subarray(0, n)).toString('base64'));
      expect(Array.from(base64.decode(s))).toEqual(Array.from(bytes.subarray(0, n)));
    }
  });
});
