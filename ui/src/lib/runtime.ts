// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 命令の呼び出しの差し込み口（全体実装設計書 第17稿 5.1。生成物 bindings.ts が使う）。
// 試験では setInvoke で中心の代わりを差し込む。

import { invoke as tauriInvoke } from '@tauri-apps/api/core';

/** 失敗の線上の形（第1章 10.3：番号と差し込みの値）。 */
export interface WireError {
  number: string;
  args: unknown[];
}

export type Invoke = <R>(cmd: string, args?: Record<string, unknown>) => Promise<R>;

let impl: Invoke = async (cmd, args) => (await tauriInvoke(cmd, args)) as never;

export function setInvoke(f: Invoke): void {
  impl = f;
}

export function getInvoke(): Invoke {
  return impl;
}
