// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// e2e は窓の中を最小の 1024×700 にそろえる（T-L4-12。ui の段1設計 決め253）。WebKitWebDriver の窓の矩形を置く命令は、
// 窓の大きさが変わり終わるのを待たずに答えるので、置いた直後の読みは前の大きさを返し得る（`145b2bf2` の CI の流れ4）。
// 偽の運び手で、置いた大きさが何度かの読みの後に効く形を作り、落ち着いてから比べる事を見る。
import { describe, expect, it } from 'vitest';
import { fitInner, type Size, type WindowDriver } from '../e2e/helpers/window';

const WANT: Size = { w: 1024, h: 700 };

interface Fake extends WindowDriver {
  sets: Size[];
  clock: number;
}

/**
 * 偽の運び手：外の大きさを持ち、置いた後の `lag` 回の読みは前の中を返し、その後は外から枠を引いた中を返す。
 * `fixed` は置いても外が変わらない運び手、`throws` は置くと投げる運び手。`sleep` と `now` は同じ偽の時計。
 */
function fake(opts: { frame?: Size; lag?: number; fixed?: boolean; throws?: boolean; start?: Size }): Fake {
  const frame = opts.frame ?? { w: 0, h: 0 };
  let outer = opts.start ?? { w: 1280, h: 800 };
  let shown = { w: outer.w - frame.w, h: outer.h - frame.h };
  let stale = 0;
  const d: Fake = {
    sets: [],
    clock: 0,
    async setOuter(w: number, h: number) {
      if (opts.throws) throw new Error('no such window');
      d.sets.push({ w, h });
      if (!opts.fixed) outer = { w, h };
      stale = opts.lag ?? 0;
    },
    async inner() {
      if (stale > 0) {
        stale--;
        return { ...shown };
      }
      shown = { w: outer.w - frame.w, h: outer.h - frame.h };
      return { ...shown };
    },
    async sleep(ms: number) {
      d.clock += ms;
    },
    now: () => d.clock,
  };
  return d;
}

describe('fitInner', () => {
  it('waits for the resize to land before comparing (no window frame, as on Xvfb)', async () => {
    const d = fake({ lag: 3 });
    expect(await fitInner(d, WANT)).toEqual({ ok: true, view: '1024x700' });
    expect(d.sets).toEqual([WANT]);
  });

  it('adds the window frame from the settled inner size (as on Windows)', async () => {
    const d = fake({ lag: 3, frame: { w: 16, h: 39 } });
    expect(await fitInner(d, WANT)).toEqual({ ok: true, view: '1024x700' });
    expect(d.sets).toEqual([WANT, { w: 1040, h: 739 }]);
  });

  it('stops after one wait when the driver does not change the window', async () => {
    const d = fake({ fixed: true, frame: { w: 16, h: 39 } });
    expect(await fitInner(d, WANT)).toEqual({ ok: false, view: '1264x761' });
    expect(d.sets).toHaveLength(1);
    expect(d.clock).toBeGreaterThanOrEqual(1000);
    expect(d.clock).toBeLessThan(2000);
  });

  it('reports the error when setting the window throws', async () => {
    const r = await fitInner(fake({ throws: true }), WANT);
    expect(r.ok).toBe(false);
    expect(r.view).toBe('1280x800');
    expect(r.error).toContain('no such window');
  });

  it('is done when the window already has the size', async () => {
    const d = fake({ start: WANT });
    expect(await fitInner(d, WANT)).toEqual({ ok: true, view: '1024x700' });
    expect(d.sets).toHaveLength(1);
  });
});
