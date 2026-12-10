// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 写す・貼る・書式だけを写す（第4章 9.1・9.3。ui の段1設計 決め49、段2設計 項11）。画面の中だけの持ち物で、
// テンプレート・作業をまたいで残る（OS の写しの場所は使わない）。貼る時は id を全部付け直す（中心は重なりを断る。
// core-work の決め41）。写真の範囲ではまとまりを貼れない（その写真だけに足せるのは層だけ）。

import type { T } from '$lib/bindings';

type Block = T.core_render.snapshot.Block;
type Layer = T.core_render.snapshot.Layer;
type TextStyle = T.core_render.style.TextStyle;
type EditOp = T.core_work.editor.EditOp_Deserialize;

export type Clip = { kind: 'block'; items: Block[] } | { kind: 'layers'; items: Layer[] };

let clip: Clip | null = null;
let style: TextStyle | null = null;

/** 素の値に写す。画面の値は Svelte の `$state`（Proxy）で `structuredClone` が DataCloneError を投げるので、JSON の
 *  往復で写す（まとまり・層・書式は JSON の型だけ。線の上の形と同じ）。 */
function plain<V>(v: V): V {
  return JSON.parse(JSON.stringify(v)) as V;
}

export function copyBlocks(items: readonly Block[]): void {
  clip = { kind: 'block', items: plain([...items]) };
}

export function copyLayers(items: readonly Layer[]): void {
  clip = { kind: 'layers', items: plain([...items]) };
}

export function current(): Clip | null {
  return clip;
}

export function copyStyle(s: TextStyle): void {
  style = plain(s);
}

export function currentStyle(): TextStyle | null {
  return style;
}

/** 試験のために空にする。 */
export function reset(): void {
  clip = null;
  style = null;
}

/**
 * 貼る操作（`apply_edits` の1回）。まとまりは `add_block`、層は `target` のまとまりへの `add_layer`。写真の範囲の
 * まとまり・貼り先の無い層は貼れない（null）。
 */
export function pasteOps(
  c: Clip,
  target: string | null,
  photoScope: boolean,
  newId: () => string = () => crypto.randomUUID(),
): EditOp[] | null {
  if (c.kind === 'block') {
    if (photoScope) return null;
    return c.items.map(
      (b) =>
        ({
          kind: 'add_block',
          block: {
            ...plain(b),
            id: newId(),
            layers: b.layers.map((l) => ({ ...plain(l), id: newId() })),
          },
        }) as unknown as EditOp,
    );
  }
  if (!target) return null;
  return c.items.map(
    (l) =>
      ({
        kind: 'add_layer',
        block: target,
        layer: { ...plain(l), id: newId() },
      }) as unknown as EditOp,
  );
}

/** 書式を貼る操作（選んだ文字の層へ `set_style`。`apply_edits` の1回）。 */
export function styleOps(s: TextStyle, layers: readonly string[]): EditOp[] {
  return layers.map((layer) => ({ kind: 'set_style', layer, style: plain(s) }) as unknown as EditOp);
}
