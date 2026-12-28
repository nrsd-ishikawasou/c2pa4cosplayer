// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 殻の外への網の代わり（試験の設計書 04 の E-5 と「L4 の切り離し」。ui の段1設計 決め236・237）：手元の HTTP の代理。
// 殻の網（reqwest の system-proxy）は `HTTP_PROXY`・`HTTPS_PROXY` を先に読むので、外への頼みは全部ここへ来る。
// 平文の HTTP の頼みのうち、投稿先 X の host（x.com）への物にだけ転載のページと画像を返し（流れ4 の転載の登録の相手。
// 投稿先が当たり、対処の案内の窓口が出る）、ほか（時刻証明の局・参照情報・RDAP 等）と HTTPS の CONNECT は直ちに切る。
// 手元（127.0.0.1・localhost）は `NO_PROXY` で外す。
import { createServer, type Server } from 'node:http';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { SHOTS } from './shotsflag.ts';

export const PROXY_PORT = 18081;
export const PROXY_URL = `http://127.0.0.1:${PROXY_PORT}`;
/** 転載のページの host（reference/src/platforms.yaml の X の行の hosts の1つ）。 */
const E2E_REPOST_HOST = 'x.com';
/** 転載の頁の道。折れ目の無い長い字（16進の 128 字）で、画面の URL の欄の折り返しを測りに当てる（ui の段1設計 決め210）。
 *  X の行の投稿の道（`/*\/status/*`）の形。 */
const E2E_REPOST_PATH = '/e2e_cosplayer/status/' + '0123456789abcdef'.repeat(8);
/** Flathub の screenshot の写しの流しは例の域名の見本の頁（RFC 2606。手順書 02 の「Flathub の screenshot」の 2。P-9 の
 *  段1設計 決め52）。ふだんは上の2つ。 */
export const REPOST_HOST = SHOTS ? 'example.com' : E2E_REPOST_HOST;
export const REPOST_PATH = SHOTS ? '/gallery/sample-photographer/42' : E2E_REPOST_PATH;
export const REPOST_URL = `http://${REPOST_HOST}${REPOST_PATH}`;
/** 頁の写真（写しの流しは The Met の CC0 の写真。tools/flathub_shots.sh が置く）。 */
const PAGE_IMAGE = SHOTS
  ? {
      file: join(process.env.E2E_SHOTS_PHOTOS ?? '', 'repost-photo.jpg'),
      path: '/img/1.jpg',
      type: 'image/jpeg',
    }
  : {
      file: join(import.meta.dirname, '..', 'fixtures', 'photo1.png'),
      path: '/img/1.png',
      type: 'image/png',
    };

let proxy: Server | null = null;

export async function startProxy(): Promise<void> {
  const photo = readFileSync(PAGE_IMAGE.file);
  proxy = createServer((req, res) => {
    // 代理への平文の HTTP の頼みは絶対形（`GET http://x.com/… HTTP/1.1`。RFC 9112 の 3.2.2）
    const target = (() => {
      try {
        return new URL(req.url ?? '');
      } catch {
        return null;
      }
    })();
    if (!target || target.hostname !== REPOST_HOST) {
      req.socket.destroy();
      return;
    }
    if (target.pathname === REPOST_PATH) {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html><title>repost</title><h1>repost</h1><img src="${PAGE_IMAGE.path}" alt="">`);
    } else if (target.pathname === PAGE_IMAGE.path) {
      res.writeHead(200, { 'content-type': PAGE_IMAGE.type, 'content-length': photo.length });
      res.end(photo);
    } else {
      res.writeHead(404);
      res.end();
    }
  });
  // HTTPS（CONNECT）は中を見られないので切る
  proxy.on('connect', (_req, socket) => socket.destroy());
  await new Promise<void>((ok, ng) => {
    proxy!.once('error', ng);
    proxy!.listen(PROXY_PORT, '127.0.0.1', ok);
  });
}

export async function stopProxy(): Promise<void> {
  await new Promise<void>((ok) => (proxy ? proxy.close(() => ok()) : ok()));
  proxy = null;
}
