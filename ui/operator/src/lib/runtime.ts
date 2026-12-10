// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 運営者ツールの命令の差し込み口（app-operator の段1設計 決め14）。生成物 bindings.ts が使い、試験は setInvoke で中心の代わりを差し込む。

import { invoke as tauriInvoke } from '@tauri-apps/api/core';

export type Invoke = <R>(cmd: string, args?: Record<string, unknown>) => Promise<R>;

/** 失敗（全体実装設計書 5.3 の線上の形：番号と差し込みの値）。 */
export class OpFailure extends Error {
  readonly number: string;
  readonly args: unknown[];
  constructor(number: string, args: unknown[] = []) {
    super(number);
    this.number = number;
    this.args = args;
  }
}

/** 殻から届いた失敗を `OpFailure` に包む（形が違えば REF-000）。 */
export function toFailure(e: unknown): OpFailure {
  if (e instanceof OpFailure) return e;
  if (e && typeof e === 'object' && typeof (e as { number?: unknown }).number === 'string') {
    const w = e as { number: string; args?: unknown };
    return new OpFailure(w.number, Array.isArray(w.args) ? w.args : []);
  }
  return new OpFailure('REF-000', [String(e)]);
}

let impl: Invoke = async (cmd, args) => {
  try {
    return (await tauriInvoke(cmd, args)) as never;
  } catch (e) {
    throw toFailure(e);
  }
};

export function setInvoke(f: Invoke): void {
  impl = async (cmd, args) => {
    try {
      return await f(cmd, args);
    } catch (e) {
      throw toFailure(e);
    }
  };
}

export function getInvoke(): Invoke {
  return impl;
}
