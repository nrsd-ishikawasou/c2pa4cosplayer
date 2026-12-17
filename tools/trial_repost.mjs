// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 試行の作業の束（試験の設計書 04 の D-6）の転載の例：拡張「証拠を残す」と同じ源（extension/lib）で WACZ を作る
// （P-12 の段1設計 決め30）。頁の URL は RFC 2606 の予約の名で、網に取りに行かない。
// 使い方：node tools/trial_repost.mjs <転載画像の .jpg> <画面の画像の .png> <出力の .wacz>
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
for (const m of ['base64', 'zip', 'gzip', 'warc', 'cdxj', 'wacz']) require(`../extension/lib/${m}.js`);

const [photo, screenshot, out] = process.argv.slice(2);
if (!photo || !screenshot || !out) {
  console.error('usage: node tools/trial_repost.mjs <photo.jpg> <screenshot.png> <out.wacz>');
  process.exit(2);
}
const manifest = JSON.parse(readFileSync(new URL('../extension/manifest.json', import.meta.url), 'utf8'));
const url = 'https://repost.example/posts/1';
const img = 'https://repost.example/media/1.jpg';
const built = await globalThis.NrsdCapture.wacz.build({
  page: {
    url,
    title: 'Repost example',
    lang: 'en',
    html: `<!DOCTYPE html>\n<html lang="en"><head><title>Repost example</title></head><body><img src="${img}"></body></html>`,
    ua: 'trial-kit',
    dims: { scrollWidth: 1200, scrollHeight: 900, innerWidth: 1200, innerHeight: 900, dpr: 1, scrollX: 0, scrollY: 0 },
    images: [{ src: img }],
  },
  images: [{ src: img, type: 'image/jpeg', bytes: new Uint8Array(readFileSync(photo)) }],
  screenshots: [{ name: 'page-1.png', bytes: new Uint8Array(readFileSync(screenshot)) }],
  created: new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
  software: `nrsd-capture/${manifest.version}`,
});
writeFileSync(out, built.zip);
console.log(out, built.zip.length);
