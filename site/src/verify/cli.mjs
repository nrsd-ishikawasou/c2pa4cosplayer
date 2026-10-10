// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 試験用の入口（Node）。頁と同じ verify.js を使い、結果を JSON で出す。tools/refbuild の試験が Rust の結果と突き合わせる。
//   node cli.mjs image <画像>                → inspectImage
//   node cli.mjs enclosure <画像> <フォルダー> → verifyEnclosure（マニフェストの一覧は画像から）
//   node cli.mjs deed <短い表記> <scope.md>   → deed
import { createRequire } from 'node:module';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const require = createRequire(import.meta.url);
const V = require('./verify.js');

function plain(o) {
  return JSON.parse(
    JSON.stringify(o, (k, v) => {
      if (v instanceof Uint8Array) return V.hex(v);
      if (v instanceof Map) return Object.fromEntries(v);
      return v;
    }),
  );
}

const [cmd, a, b] = process.argv.slice(2);
if (cmd === 'image') {
  const r = await V.inspectImage(new Uint8Array(readFileSync(a)));
  delete r.rootDer;
  console.log(JSON.stringify(plain(r)));
} else if (cmd === 'enclosure') {
  const img = await V.inspectImage(new Uint8Array(readFileSync(a)));
  const hashes = (img.rights && img.rights.enclosure_sha256) || [];
  const files = readdirSync(b)
    .filter((n) => statSync(join(b, n)).isFile())
    .map((n) => ({ name: n, bytes: new Uint8Array(readFileSync(join(b, n))) }));
  const r = await V.verifyEnclosure(files, hashes, img.rootDer || null);
  console.log(JSON.stringify(plain(r)));
} else if (cmd === 'deed') {
  console.log(JSON.stringify(V.deed(a, readFileSync(b, 'utf8'))));
} else {
  console.error('usage: cli.mjs image <file> | enclosure <image> <dir> | deed <scope> <scope.md>');
  process.exit(2);
}
