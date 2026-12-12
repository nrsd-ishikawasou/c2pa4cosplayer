// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 00_RIGHTS.json（ODRL 2.2 の JSON-LD）を一般の ODRL の検証の道具（odrl-validator）で確かめる（core-rights の段1設計 決め21、
// 第5章 3.6、第13章 5.1）。使い方：node check.mjs <00_RIGHTS.json>。結果を JSON で印字し、違反と矛盾が無ければ終了の値 0。
// W3C の文脈 http://www.w3.org/ns/odrl.jsonld は手元の写し odrl.jsonld を引く（2026-12-12 に取った。最終の更新は
// 2025-09-03、SHA-256 は bb55ab32bc6041c6ef723cbce89510128a4dfb9bec6024777240791b112c8b6c）。他の遠くの文脈は断る（試験は網に出ない）。
import { readFileSync } from 'node:fs';
import jsonld from 'jsonld';
import { Parser } from 'n3';
import { ODRLValidator } from 'odrl-validator';

const ODRL_CONTEXT = 'http://www.w3.org/ns/odrl.jsonld';
const local = JSON.parse(readFileSync(new URL('./odrl.jsonld', import.meta.url), 'utf8'));
const documentLoader = async (url) => {
  if (url === ODRL_CONTEXT) return { contextUrl: null, documentUrl: url, document: local };
  throw new Error(`remote document not allowed: ${url}`);
};

// 本システムの profile（公開ページの ns/odrl/profile.ttl。2つ目の引数）を道具に渡す（core-rights の段1設計 決め22）
const NRSD_PROFILE = 'https://c2pa4cosplayer.nrsd.jp/ns/odrl/';
const profiles = process.argv[3]
  ? [{ uri: NRSD_PROFILE, quads: new Parser({ format: 'text/turtle' }).parse(readFileSync(process.argv[3], 'utf8')) }]
  : [];

const doc = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const nquads = await jsonld.toRDF(doc, { format: 'application/n-quads', documentLoader });
const quads = new Parser({ format: 'N-Quads' }).parse(nquads);
const result = await new ODRLValidator({ profiles }).validate(quads);
console.log(JSON.stringify(result, null, 2));
process.exit(result.valid && result.conflicts.length === 0 ? 0 : 1);
