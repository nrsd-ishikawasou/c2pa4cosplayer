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

/** 選んだ複数を揃える（戻りは新しい左上。入りと同じ並びで `id` などの欄を保つ）。 */
export function align<R extends Rect>(rects: readonly R[], kind: AlignKind): R[] {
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

/** 等しい間隔に並べる（横・縦。3つ以上。戻りは入りと同じ並びで、`id` などの欄を保つ。第4章 9.1）。 */
export function distribute<R extends Rect>(rects: readonly R[], axis: 'h' | 'v'): R[] {
  if (rects.length < 3) return [...rects];
  const pos = (r: Rect) => (axis === 'h' ? r.x : r.y);
  const len = (r: Rect) => (axis === 'h' ? r.w : r.h);
  const order = rects.map((r, i) => i).sort((a, b) => pos(rects[a]!) - pos(rects[b]!));
  const first = rects[order[0]!]!;
  const last = rects[order[order.length - 1]!]!;
  const total = pos(last) + len(last) - pos(first);
  const sizes = rects.reduce((s, r) => s + len(r), 0);
  const gap = (total - sizes) / (rects.length - 1);
  const out = [...rects];
  let p = pos(first);
  for (const i of order) {
    const r = rects[i]!;
    out[i] = axis === 'h' ? { ...r, x: p } : { ...r, y: p };
    p += len(r) + gap;
  }
  return out;
}

/** 寄せの距離（写真の短辺の0.5% を表示の画素に。第4章 9.1）。 */
export function snapDistancePx(photoShortPx: number): number {
  return SNAP_DISTANCE * photoShortPx;
}

/**
 * 枠の左・中央・右（または上・中央・下）のどれかが候補の線に距離の内で当たれば、その差（寄せる量）と線。
 * Alt を押す間は寄せない（第4章 9.1）。
 */
export function snapEdges(
  start: number,
  size: number,
  candidates: readonly number[],
  distance: number,
  alt: boolean,
): { delta: number; line: number | null } {
  if (alt) return { delta: 0, line: null };
  let best: { delta: number; line: number } | null = null;
  for (const edge of [start, start + size / 2, start + size]) {
    for (const c of candidates) {
      const d = c - edge;
      if (Math.abs(d) <= distance && (!best || Math.abs(d) < Math.abs(best.delta)))
        best = { delta: d, line: c };
    }
  }
  return best ?? { delta: 0, line: null };
}

/** 点を枠の中心で逆に回し、枠の左上からの座標にする（回したまとまり・層の当たり。段2設計 項12）。 */
export function toFrame(p: { x: number; y: number }, frame: Rect, deg: number): { x: number; y: number } {
  const cx = frame.x + frame.w / 2;
  const cy = frame.y + frame.h / 2;
  const r = (-deg * Math.PI) / 180;
  const dx = p.x - cx;
  const dy = p.y - cy;
  return {
    x: cx + dx * Math.cos(r) - dy * Math.sin(r) - frame.x,
    y: cy + dx * Math.sin(r) + dy * Math.cos(r) - frame.y,
  };
}

/** 枠の中の点（枠の左上から）を画面の点に（`toFrame` の逆。枠の中心で `deg` 度回す）。 */
export function fromFrame(q: { x: number; y: number }, frame: Rect, deg: number): { x: number; y: number } {
  const cx = frame.x + frame.w / 2;
  const cy = frame.y + frame.h / 2;
  const r = (deg * Math.PI) / 180;
  const dx = frame.x + q.x - cx;
  const dy = frame.y + q.y - cy;
  return { x: cx + dx * Math.cos(r) - dy * Math.sin(r), y: cy + dx * Math.sin(r) + dy * Math.cos(r) };
}

/** 回した矩形（中心で `deg` 度）に点が入るか。点と矩形は同じ座標。 */
export function hitRotated(p: { x: number; y: number }, rect: Rect, deg: number): boolean {
  const q = toFrame(p, rect, deg);
  return q.x >= 0 && q.y >= 0 && q.x <= rect.w && q.y <= rect.h;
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

type Size = { w: number; h: number };

/** 写真を枠の真ん中に置くずらし（画面の画素。写真が枠より小さい向きだけ）。大きさが分からなければ動かさない
 *  （ui の決め120。倍率は原本の画素の基準）。 */
export function centerShift(view: Size, photo: Size, zoom: number): { x: number; y: number } {
  if (!photo.w || !photo.h || !(zoom > 0)) return { x: 0, y: 0 };
  return {
    x: Math.max(0, (view.w - photo.w * zoom) / 2),
    y: Math.max(0, (view.h - photo.h * zoom) / 2),
  };
}

/** 表示の原点（見えている範囲の左上。原本の画素）を写真の外へ出ない整数に収める。 */
export function clampOrigin(o: [number, number], view: Size, photo: Size, zoom: number): [number, number] {
  if (!photo.w || !photo.h || !(zoom > 0)) return [0, 0];
  const maxX = Math.max(0, Math.floor(photo.w - view.w / zoom));
  const maxY = Math.max(0, Math.floor(photo.h - view.h / zoom));
  return [Math.min(Math.max(Math.round(o[0]), 0), maxX), Math.min(Math.max(Math.round(o[1]), 0), maxY)];
}

/** 「表示を動かす」のボタンの1回（第4章 9.2。WCAG 2.5.7・2.1.1。ui の決め189）：見えている幅・高さの4分の1
 *  （原本の画素。少なくとも1画素）だけ原点を動かし、写真の外へ出さない。 */
export function stepOrigin(
  o: [number, number],
  dir: 'left' | 'up' | 'down' | 'right',
  view: Size,
  photo: Size,
  zoom: number,
): [number, number] {
  if (!(zoom > 0)) return clampOrigin(o, view, photo, zoom);
  const dx = Math.max(1, Math.floor(view.w / zoom / 4));
  const dy = Math.max(1, Math.floor(view.h / zoom / 4));
  const next: [number, number] =
    dir === 'left'
      ? [o[0] - dx, o[1]]
      : dir === 'right'
        ? [o[0] + dx, o[1]]
        : dir === 'up'
          ? [o[0], o[1] - dy]
          : [o[0], o[1] + dy];
  return clampOrigin(next, view, photo, zoom);
}

/** 倍率を from から to へ変える時、見えている中央の写真の点を保つ原点。 */
export function zoomOrigin(
  o: [number, number],
  view: Size,
  photo: Size,
  from: number,
  to: number,
): [number, number] {
  if (!(from > 0) || !(to > 0)) return clampOrigin(o, view, photo, to);
  const s = centerShift(view, photo, from);
  const cx = o[0] + (view.w / 2 - s.x) / from;
  const cy = o[1] + (view.h / 2 - s.y) / from;
  return clampOrigin([cx - view.w / 2 / to, cy - view.h / 2 / to], view, photo, to);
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

/**
 * 格子の一覧（第10章 3.4）の列の数：箱の中の幅に、1列の最小の幅の列が入るだけ（1 から max の間）。箱の中で横に
 * はみ出さない（第10章 2.7「再配置」。ui の段1設計 決め208）。幅か最小の幅が分からない時は max。
 */
export function gridColumns(width: number, minWidth: number, max: number, pad: number, gap: number): number {
  if (minWidth <= 0 || width <= 0) return max;
  const fit = Math.floor((width - 2 * pad + gap) / (minWidth + gap));
  return Math.max(1, Math.min(max, fit));
}
