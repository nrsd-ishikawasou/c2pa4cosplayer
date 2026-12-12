// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 命令の呼び出しの差し込み口（全体実装設計書 第17稿 5.1。生成物 bindings.ts が使う）。
// 試験では setInvoke で中心の代わりを差し込む。

import { convertFileSrc, invoke as tauriInvoke } from '@tauri-apps/api/core';

import type { T } from './bindings';
import type { Lang } from './lang';
import { formatList } from './format';

/**
 * 戻りの値の中の誤り（中心の `Event` を serde のまま包んだ物。例：テンプレートの取り込みの `Rejected`）を、線上の番号の
 * 字句（`INP-016`）にする（ui の段1設計 決め74。命令の失敗は殻が既にこの字句で送る）。
 */
export function eventNumber(e: T.core_common.error.Event): string {
  return `${e.category}-${String(e.number).padStart(3, '0')}`;
}

/** 失敗の線上の形（第1章 10.3：番号と差し込みの値）。 */
export interface WireError {
  number: string;
  args: unknown[];
}

export type Invoke = <R>(cmd: string, args?: Record<string, unknown>) => Promise<R>;

/** 失敗（第1章 10.3 の線上の形）。画面は `number` から `err.<番号>.what/.safe/.next` を当て、`args` を差し込む。 */
export class AppError extends Error {
  readonly number: string;
  readonly args: unknown[];
  constructor(number: string, args: unknown[] = []) {
    super(number);
    this.number = number;
    this.args = args;
  }
}

/** 誤りの引数の字（Rust の `Arg` の `{Text: 字}`）を画面の言語の並べ方（CLDR。ui の決め117）でつなぐ。無ければ null（誤りの
 *  表示の「詳しく」。ui の段1設計 決め108 (a)）。数の引数（BAK-010 の欠けの番号等）は入れない。 */
export function argText(e: unknown, lang: Lang): string | null {
  if (!(e instanceof AppError)) return null;
  const texts = e.args
    .map((a) =>
      typeof a === 'string'
        ? a
        : a && typeof a === 'object' && 'Text' in a
          ? String((a as { Text: unknown }).Text)
          : null,
    )
    .filter((x): x is string => x !== null);
  return texts.length ? formatList(lang, texts) : null;
}

/** 殻から届いた失敗を `AppError` に包む（形が違えば INP-000：異常検出の予約の番号）。 */
export function toAppError(e: unknown): AppError {
  if (e instanceof AppError) return e;
  if (e && typeof e === 'object' && typeof (e as WireError).number === 'string') {
    const w = e as WireError;
    return new AppError(w.number, Array.isArray(w.args) ? w.args : []);
  }
  if (typeof e === 'string' && /^[A-Z]{3}-\d{3}$/.test(e)) return new AppError(e);
  return new AppError('INP-000', [String(e)]);
}

let impl: Invoke = async (cmd, args) => {
  try {
    return (await tauriInvoke(cmd, args)) as never;
  } catch (e) {
    throw toAppError(e);
  }
};

export function setInvoke(f: Invoke): void {
  impl = f;
}

/** OS のパスワードを求める口（App.svelte の窓が置く）。確かめに通れば真、やめれば偽（段1設計 決め30）。 */
export type PasswordPrompt = () => Promise<boolean>;
let passwordPrompt: PasswordPrompt | null = null;

export function setPasswordPrompt(p: PasswordPrompt | null): void {
  passwordPrompt = p;
}

/** 命令の呼び出し。AUT-016（OS のパスワードでの確かめが要る）は口でパスワードを求め、通れば同じ命令をやり直す
 * （中心は確かめを命令の最初に行うので、断られた命令は何も変えていない。app-client の段1設計 決め35）。 */
export function getInvoke(): Invoke {
  return async <R>(cmd: string, args?: Record<string, unknown>): Promise<R> => {
    for (;;) {
      try {
        return await impl<R>(cmd, args);
      } catch (e) {
        const err = toAppError(e);
        const prompt = passwordPrompt;
        if (err.number !== 'AUT-016' || cmd === 'verify_os_password' || !prompt) throw err;
        if (!(await prompt())) throw err;
      }
    }
  };
}

/** 端末のファイルを `<img src>` にする。殻の中では asset の URL、殻の外（jsdom・ブラウザの e2e）では path のまま。 */
export function fileSrc(path: string): string {
  return '__TAURI_INTERNALS__' in globalThis ? convertFileSrc(path) : path;
}
