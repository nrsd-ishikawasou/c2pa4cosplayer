// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 命令の呼び出しの差し込み口（全体実装設計書 第17稿 5.1。生成物 bindings.ts が使う）。
// 試験では setInvoke で中心の代わりを差し込む。

import { convertFileSrc, invoke as tauriInvoke } from '@tauri-apps/api/core';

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

export function getInvoke(): Invoke {
  return impl;
}

/** 端末のファイルを `<img src>` にする。殻の中では asset の URL、殻の外（jsdom・ブラウザの e2e）では path のまま。 */
export function fileSrc(path: string): string {
  return '__TAURI_INTERNALS__' in globalThis ? convertFileSrc(path) : path;
}
