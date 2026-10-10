// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 使い方：node tests/make_fixture.mjs <出力の .wacz>。core-case の試験 extension_wacz_from_node_imports が呼ぶ（P-14 段1設計 9）。
import { writeFileSync } from 'node:fs';
import { buildFixture } from './fixture.mjs';

const out = process.argv[2];
if (!out) {
  console.error('usage: node tests/make_fixture.mjs <out.wacz>');
  process.exit(2);
}
const built = await buildFixture();
writeFileSync(out, built.zip);
console.log(out, built.zip.length);
