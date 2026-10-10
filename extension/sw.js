// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// Chrome の service worker（manifest の background.service_worker）。Firefox は background.scripts で同じファイルを読む。
importScripts(
  'lib/base64.js',
  'lib/zip.js',
  'lib/gzip.js',
  'lib/warc.js',
  'lib/cdxj.js',
  'lib/wacz.js',
  'lib/collect.js',
  'lib/stitch.js',
  'background.js',
);
