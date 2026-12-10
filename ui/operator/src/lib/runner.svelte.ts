// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 操作を1つずつ走らせる（終わるまで次を押せない。app-operator の段1設計 決め16）。失敗は番号で持つ。
import { type OpFailure, toFailure } from './runtime';

export class Runner {
  busy = $state(false);
  failure = $state<OpFailure | null>(null);

  /** 走っている間は何もしない。失敗は `failure` に置き、`undefined` を返す。 */
  async run<R>(f: () => Promise<R>): Promise<R | undefined> {
    if (this.busy) return undefined;
    this.busy = true;
    this.failure = null;
    try {
      return await f();
    } catch (e) {
      this.failure = toFailure(e);
      return undefined;
    } finally {
      this.busy = false;
    }
  }
}

/** 複数行の欄を空でない行の並びに。 */
export function lines(s: string): string[] {
  return s
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
}
