// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 転載の登録（流れ4）の相手：手元の HTTP サーバーが転載のページと画像を返す。
import { createServer, type Server } from 'node:http';
import { createServer as createNetServer, type Server as NetServer } from 'node:net';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

let server: Server | null = null;

/** 転載のページ（画像を1枚含む）と画像。 */
export const SITE_PORT = 18080;
/** 転載の頁の道。折れ目の無い長い字（16進の 128 字）で、画面の URL の欄の折り返しを測りに当てる（ui の段1設計 決め210）。 */
export const REPOST_PATH = '/post/' + '0123456789abcdef'.repeat(8);
export const REPOST_URL = `http://127.0.0.1:${SITE_PORT}${REPOST_PATH}`;

export async function startSite(): Promise<void> {
  const photo = readFileSync(join(import.meta.dirname, '..', 'fixtures', 'photo1.png'));
  server = createServer((req, res) => {
    if (req.url === REPOST_PATH) {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end('<!doctype html><title>repost</title><h1>repost</h1><img src="/img/1.png" alt="">');
    } else if (req.url === '/img/1.png') {
      res.writeHead(200, { 'content-type': 'image/png', 'content-length': photo.length });
      res.end(photo);
    } else {
      res.writeHead(404);
      res.end();
    }
  });
  await new Promise<void>((ok) => server!.listen(SITE_PORT, '127.0.0.1', ok));
}

export async function stopSite(): Promise<void> {
  await new Promise<void>((ok) => (server ? server.close(() => ok()) : ok()));
  server = null;
}

/**
 * 外の網を切る代理（試験の設計書 04 の「L4 の切り離し」。ui の段1設計 決め236）：つながった口を直ちに壊す。殻の網
 * （reqwest の system-proxy）は `HTTP_PROXY`・`HTTPS_PROXY` を先に読むので、時刻証明の局・RDAP・参照情報の取得は
 * 外に届かず落ちる。手元（127.0.0.1・localhost）は `NO_PROXY` で外す。
 */
export const PROXY_PORT = 18081;
export const PROXY_URL = `http://127.0.0.1:${PROXY_PORT}`;
let proxy: NetServer | null = null;

export async function startRefusingProxy(): Promise<void> {
  proxy = createNetServer((socket) => socket.destroy());
  await new Promise<void>((ok, ng) => {
    proxy!.once('error', ng);
    proxy!.listen(PROXY_PORT, '127.0.0.1', ok);
  });
}

export async function stopRefusingProxy(): Promise<void> {
  await new Promise<void>((ok) => (proxy ? proxy.close(() => ok()) : ok()));
  proxy = null;
}
