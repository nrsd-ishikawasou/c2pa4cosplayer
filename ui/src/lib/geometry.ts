// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 編集の画面の数の扱い（第4章 9.1）。位置・大きさは写真の短辺に対する割合で持つ。

/** 矢印キーの1歩（短辺の 0.1%、Shift で 1%）。 */
export const NUDGE_SMALL = 0.001;
export const NUDGE_LARGE = 0.01;
/** 吸着の距離（短辺の 0.5%。初期値）。 */
export const SNAP_DISTANCE = 0.005;
/** Shift を押す間の回転の刻み。 */
export const ROTATE_STEP = 15;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function nudge(value: number, direction: -1 | 1, shift: boolean): number {
  return value + direction * (shift ? NUDGE_LARGE : NUDGE_SMALL);
}

/** 15度ずつに寄せる（Shift）。 */
export function snapRotation(deg: number, shift: boolean): number {
  const d = shift ? Math.round(deg / ROTATE_STEP) * ROTATE_STEP : deg;
  return clampRotation(d);
}

/** −180〜180 に畳む。 */
export function clampRotation(deg: number): number {
  let d = ((deg + 180) % 360) - 180;
  if (d < -180) d += 360;
  if (d === -180) d = 180;
  return d;
}

/** 候補の線（写真の辺・中央線・他のまとまりの辺）に、距離の内なら寄せる。Alt を押す間は寄せない。 */
export function snapTo(
  value: number,
  candidates: readonly number[],
  alt: boolean,
  distance = SNAP_DISTANCE,
): { value: number; snapped: number | null } {
  if (alt) return { value, snapped: null };
  let best: number | null = null;
  let bestDist = distance;
  for (const c of candidates) {
    const d = Math.abs(c - value);
    if (d <= bestDist) {
      bestDist = d;
      best = c;
    }
  }
  return best === null ? { value, snapped: null } : { value: best, snapped: best };
}

/** 写真の辺と中央線（写真の座標は 0〜1）。他のまとまりの辺を足す。 */
export function guideLines(others: readonly Rect[]): { x: number[]; y: number[] } {
  const x = [0, 0.5, 1];
  const y = [0, 0.5, 1];
  for (const r of others) {
    x.push(r.x, r.x + r.w / 2, r.x + r.w);
    y.push(r.y, r.y + r.h / 2, r.y + r.h);
  }
  return { x, y };
}

export type AlignKind = 'left' | 'h-center' | 'right' | 'top' | 'v-center' | 'bottom';

/** 選んだ複数を揃える（戻りは新しい左上）。 */
export function align(rects: readonly Rect[], kind: AlignKind): Rect[] {
  if (rects.length === 0) return [];
  const minX = Math.min(...rects.map((r) => r.x));
  const maxX = Math.max(...rects.map((r) => r.x + r.w));
  const minY = Math.min(...rects.map((r) => r.y));
  const maxY = Math.max(...rects.map((r) => r.y + r.h));
  return rects.map((r) => {
    switch (kind) {
      case 'left':
        return { ...r, x: minX };
      case 'right':
        return { ...r, x: maxX - r.w };
      case 'h-center':
        return { ...r, x: (minX + maxX) / 2 - r.w / 2 };
      case 'top':
        return { ...r, y: minY };
      case 'bottom':
        return { ...r, y: maxY - r.h };
      case 'v-center':
        return { ...r, y: (minY + maxY) / 2 - r.h / 2 };
    }
  });
}

/** 等しい間隔に並べる（横）。 */
export function distributeHorizontally(rects: readonly Rect[]): Rect[] {
  if (rects.length < 3) return [...rects];
  const sorted = [...rects].sort((a, b) => a.x - b.x);
  const first = sorted[0]!;
  const last = sorted[sorted.length - 1]!;
  const total = last.x + last.w - first.x;
  const widths = sorted.reduce((s, r) => s + r.w, 0);
  const gap = (total - widths) / (sorted.length - 1);
  let x = first.x;
  return sorted.map((r) => {
    const out = { ...r, x };
    x += r.w + gap;
    return out;
  });
}

/** 縦横の比を保つ角の取っ手（倍率）。 */
export function scaleFromHandle(
  origin: { x: number; y: number },
  start: { x: number; y: number },
  now: { x: number; y: number },
): number {
  const d0 = Math.hypot(start.x - origin.x, start.y - origin.y);
  const d1 = Math.hypot(now.x - origin.x, now.y - origin.y);
  if (d0 === 0) return 1;
  return Math.max(0.05, d1 / d0);
}

/** 上の取っ手の角度（度）。 */
export function angleFromHandle(center: { x: number; y: number }, now: { x: number; y: number }): number {
  return clampRotation((Math.atan2(now.y - center.y, now.x - center.x) * 180) / Math.PI + 90);
}

/** 表示の倍率の段（第4章 9.2）。 */
export const ZOOM_STEPS = [0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];

export function nextZoom(current: number, dir: 1 | -1): number {
  const idx = ZOOM_STEPS.findIndex((z) => (dir > 0 ? z > current + 1e-9 : z >= current - 1e-9));
  if (dir > 0) return idx === -1 ? ZOOM_STEPS[ZOOM_STEPS.length - 1]! : ZOOM_STEPS[idx]!;
  const below = ZOOM_STEPS.filter((z) => z < current - 1e-9);
  return below.length ? below[below.length - 1]! : ZOOM_STEPS[0]!;
}

/** 全体を表示する倍率。 */
export function fitZoom(view: { w: number; h: number }, photo: { w: number; h: number }): number {
  if (!photo.w || !photo.h) return 1;
  return Math.min(view.w / photo.w, view.h / photo.h);
}

/** 仮想化（第10章 3.4）：見えている行と前後2行。 */
export function visibleRange(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  total: number,
  overscan = 2,
): { start: number; end: number } {
  if (rowHeight <= 0 || total <= 0) return { start: 0, end: 0 };
  const start = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
  const end = Math.min(total, Math.ceil((scrollTop + viewportHeight) / rowHeight) + overscan);
  return { start, end };
}
