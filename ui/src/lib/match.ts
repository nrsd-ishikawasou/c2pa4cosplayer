// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 照合の結果の束ね（第6章 4.1「複数の作品に一致した時…原本の SHA-256 で束ね、『一致：識別番号 X（受け渡し用）。同じ写真の
// 他の書き出し N 件』と示す」。決め77）。束は core-case の `groups`（照合の結果と事件の見え方の両方にある）。

import type { T } from './bindings';

type WorkRef = T.core_case.model.WorkRef;
type Group = T.core_case.matcher.Group;

/** 束の1行：最初の一致と、同じ写真の他の書き出し（束の中の他の一致）の数。 */
export interface GroupRow {
  ref: WorkRef;
  others: number;
}

/** 束ごとに1行（束の並びのまま）。束の最初の識別番号の一致の行が無い束は飛ばす。 */
export function groupRows(groups: Group[] | undefined, refs: WorkRef[] | undefined): GroupRow[] {
  const out: GroupRow[] = [];
  for (const g of groups ?? []) {
    const ref = (refs ?? []).find((r) => r.work_id === g.work_ids[0]);
    if (ref) out.push({ ref, others: g.work_ids.length - 1 });
  }
  return out;
}
