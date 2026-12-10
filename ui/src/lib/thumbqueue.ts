// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 縮小の画像の頼みの待ち行列（ui の段1設計 決め37・54、段2設計 項3）。中心は作業の表の錠を持ったまま描くので
// （app-client の grid_thumbnail）、頼みは1つずつ出し、見えなくなった格子の頼みは出す前に捨てる（重ねて頼むと
// 手直しの命令が待たされる。第1章 10.5）。待ち行列は画面の外に1つだけ置き、画面を離れる時に `clear()` する。
// 中心は同じ場所に置き換えて書くので、持ち直す時は呼ぶ側が版の数を上げて URL に付ける（`Thumb` の `version`）。

type Job = { key: string; run: () => Promise<string | null>; done: (v: string | null) => void };

const queue: Job[] = [];
let running = false;

async function pump(): Promise<void> {
  if (running) return;
  running = true;
  try {
    for (;;) {
      const job = queue.shift();
      if (!job) break;
      let v: string | null = null;
      try {
        v = await job.run();
      } catch {
        v = null;
      }
      job.done(v);
    }
  } finally {
    running = false;
  }
}

/** 頼む（同じ鍵のまだ出していない頼みは捨てる）。戻りは場所（無ければ null）。捨てられた頼みは null で終わる。 */
export function request(key: string, run: () => Promise<string | null>): Promise<string | null> {
  cancel(key);
  return new Promise((done) => {
    queue.push({ key, run, done });
    void pump();
  });
}

/** まだ出していない頼みを捨てる（格子が見えなくなった時）。 */
export function cancel(key: string): void {
  for (let i = queue.length - 1; i >= 0; i--) {
    if (queue[i]?.key === key) queue.splice(i, 1)[0]?.done(null);
  }
}

/** 全部を捨てる（画面を離れる時）。 */
export function clear(): void {
  for (const j of queue.splice(0)) j.done(null);
}

/** まだ出していない頼みの数（試験）。 */
export function pending(): number {
  return queue.length;
}
