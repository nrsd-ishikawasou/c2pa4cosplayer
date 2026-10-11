// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 転載の登録（流れ4）の相手：手元の HTTP サーバーが転載のページと画像を返す。
import { createServer, type Server } from 'node:http';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

let server: Server | null = null;

/** 転載のページ（画像を1枚含む）と画像。 */
export const SITE_PORT = 18080;
export const REPOST_URL = `http://127.0.0.1:${SITE_PORT}/post/1`;

export async function startSite(): Promise<void> {
  const photo = readFileSync(join(import.meta.dirname, '..', 'fixtures', 'photo1.png'));
  server = createServer((req, res) => {
    if (req.url === '/post/1') {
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
