// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 編集の操作の数（第4章 9.1・9.2、第10章 3.4）。
import { describe, expect, it } from 'vitest';
import {
  NUDGE_LARGE,
  NUDGE_SMALL,
  SNAP_DISTANCE,
  align,
  clampRotation,
  distributeHorizontally,
  fitZoom,
  guideLines,
  nextZoom,
  nudge,
  snapRotation,
  snapTo,
  visibleRange,
} from '../src/lib/geometry';

describe('nudge', () => {
  it('moves 0.1% of the short edge, 1% with Shift', () => {
    expect(NUDGE_SMALL).toBe(0.001);
    expect(NUDGE_LARGE).toBe(0.01);
    expect(nudge(0.5, 1, false)).toBeCloseTo(0.501);
    expect(nudge(0.5, -1, true)).toBeCloseTo(0.49);
  });
});

describe('rotation', () => {
  it('snaps to 15 degrees with Shift and folds into −180〜180', () => {
    expect(snapRotation(22, true)).toBe(15);
    expect(snapRotation(23, true)).toBe(30);
    expect(snapRotation(22, false)).toBe(22);
    expect(clampRotation(190)).toBe(-170);
    expect(clampRotation(-190)).toBe(170);
    expect(clampRotation(180)).toBe(180);
    expect(clampRotation(-180)).toBe(180);
  });
});

describe('snap', () => {
  it('snaps within 0.5% of the short edge and not with Alt', () => {
    expect(SNAP_DISTANCE).toBe(0.005);
    expect(snapTo(0.504, [0.5], false)).toEqual({ value: 0.5, snapped: 0.5 });
    expect(snapTo(0.506, [0.5], false)).toEqual({ value: 0.506, snapped: null });
    expect(snapTo(0.504, [0.5], true)).toEqual({ value: 0.504, snapped: null });
  });
  it('guide lines are the photo edges, center lines and other blocks', () => {
    const g = guideLines([{ x: 0.1, y: 0.2, w: 0.2, h: 0.1 }]);
    expect(g.x).toEqual([0, 0.5, 1, 0.1, 0.2, 0.30000000000000004]);
    expect(g.y).toEqual([0, 0.5, 1, 0.2, 0.25, 0.30000000000000004]);
  });
});

describe('align and distribute', () => {
  const rects = [
    { x: 0.1, y: 0.1, w: 0.1, h: 0.1 },
    { x: 0.5, y: 0.3, w: 0.2, h: 0.1 },
    { x: 0.3, y: 0.6, w: 0.1, h: 0.2 },
  ];
  it('aligns left/right/center/top/bottom', () => {
    expect(align(rects, 'left').map((r) => r.x)).toEqual([0.1, 0.1, 0.1]);
    expect(align(rects, 'right').map((r) => r.x + r.w)).toEqual([0.7, 0.7, 0.7]);
    expect(align(rects, 'top').map((r) => r.y)).toEqual([0.1, 0.1, 0.1]);
    expect(
      align(rects, 'bottom')
        .map((r) => r.y + r.h)
        .every((v) => Math.abs(v - 0.8) < 1e-9),
    ).toBe(true);
    expect(
      align(rects, 'h-center')
        .map((r) => r.x + r.w / 2)
        .every((v) => Math.abs(v - 0.4) < 1e-9),
    ).toBe(true);
  });
  it('distributes with equal gaps', () => {
    const d = distributeHorizontally(rects);
    const gaps = [d[1]!.x - (d[0]!.x + d[0]!.w), d[2]!.x - (d[1]!.x + d[1]!.w)];
    expect(gaps[0]).toBeCloseTo(gaps[1]!);
    expect(distributeHorizontally(rects.slice(0, 2))).toHaveLength(2);
  });
});

describe('zoom', () => {
  it('steps through the zoom table and fits the photo', () => {
    expect(nextZoom(1, 1)).toBe(1.5);
    expect(nextZoom(1, -1)).toBe(0.75);
    expect(nextZoom(4, 1)).toBe(4);
    expect(nextZoom(0.1, -1)).toBe(0.1);
    expect(nextZoom(0.3, 1)).toBe(0.5);
    expect(fitZoom({ w: 800, h: 600 }, { w: 4000, h: 3000 })).toBeCloseTo(0.2);
    expect(fitZoom({ w: 800, h: 600 }, { w: 0, h: 0 })).toBe(1);
  });
});

describe('virtual list', () => {
  it('renders the visible rows plus two of overscan', () => {
    expect(visibleRange(0, 400, 100, 50)).toEqual({ start: 0, end: 6 });
    expect(visibleRange(1000, 400, 100, 50)).toEqual({ start: 8, end: 16 });
    expect(visibleRange(4900, 400, 100, 50)).toEqual({ start: 47, end: 50 });
    expect(visibleRange(0, 400, 0, 50)).toEqual({ start: 0, end: 0 });
  });
});
