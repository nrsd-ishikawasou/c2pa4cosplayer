// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 試験と core-case の相互の確かめが共に使う固定物（頁・画像・画面の画像）と、組み立ての呼び出し。
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
require('../lib/base64.js');
require('../lib/zip.js');
require('../lib/gzip.js');
require('../lib/warc.js');
require('../lib/cdxj.js');
require('../lib/wacz.js');

/** 1×1 の PNG（赤）。 */
export const PNG_1X1 = Uint8Array.from(
  Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==',
    'base64',
  ),
);

export const CREATED = '2026-10-10T01:02:03Z';
export const SOFTWARE = 'nrsd-capture/1.0.0 (Node/22)';

export function fixturePage() {
  return {
    url: 'https://site.test/p?x=1',
    title: '転載の頁',
    lang: 'ja',
    html: '<!DOCTYPE html>\n<html lang="ja"><head><title>転載の頁</title></head><body><img src="https://cdn.test/a.png"></body></html>',
    ua: 'Node/22',
    dims: {
      scrollWidth: 1200,
      scrollHeight: 2400,
      innerWidth: 1200,
      innerHeight: 800,
      dpr: 1,
      scrollX: 0,
      scrollY: 0,
    },
    images: [{ src: 'https://cdn.test/a.png', w: 1, h: 1 }],
  };
}

export function fixtureImages() {
  return [
    { src: 'https://cdn.test/a.png', type: 'image/png', bytes: PNG_1X1 },
    { src: 'https://x.test/b', error: 'TypeError: Failed to fetch' },
  ];
}

export async function buildFixture(extra) {
  return globalThis.NrsdCapture.wacz.build({
    page: fixturePage(),
    images: fixtureImages(),
    screenshots: [{ name: 'page-1.png', bytes: PNG_1X1 }],
    created: CREATED,
    software: SOFTWARE,
    ...(extra || {}),
  });
}

export const NrsdCapture = globalThis.NrsdCapture;
