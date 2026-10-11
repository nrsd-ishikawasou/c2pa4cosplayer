// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-04（色のコントラスト）。

// 見やすさ（第10章 2.3・2.7）：色の全組み合わせのコントラスト比を WCAG の式で確かめる。
import { describe, expect, it } from 'vitest';
import { DARK, LIGHT, MIN_TARGET_PX, MIN_WINDOW, TEXT_COLORS, contrast, luminance } from '../src/lib/a11y';

describe('contrast', () => {
  it('matches WCAG reference values', () => {
    expect(contrast('#000000', '#FFFFFF')).toBeCloseTo(21, 1);
    expect(luminance('#FFFFFF')).toBeCloseTo(1, 5);
    expect(luminance('#000000')).toBe(0);
  });
  it('text colors are 7:1 or better on the background (1.4.6), light and dark', () => {
    for (const [name, palette] of [
      ['light', LIGHT],
      ['dark', DARK],
    ] as const) {
      for (const c of TEXT_COLORS) {
        const ratio = contrast(palette[c], palette.bg);
        expect({ name, c, ratio: Math.round(ratio * 10) / 10 }).toSatisfy(
          (x: { ratio: number }) => x.ratio >= 7,
        );
      }
    }
  });
  it('border is 3:1 or better (1.4.11)', () => {
    expect(contrast(LIGHT.border, LIGHT.bg)).toBeGreaterThanOrEqual(3);
    expect(contrast(DARK.border, DARK.bg)).toBeGreaterThanOrEqual(3);
  });
  it('button text on primary and danger is 7:1 or better', () => {
    expect(contrast(LIGHT['on-primary'], LIGHT.primary)).toBeGreaterThanOrEqual(7);
    expect(contrast(DARK['on-primary'], DARK.primary)).toBeGreaterThanOrEqual(7);
    expect(contrast(LIGHT['on-danger'], LIGHT.danger)).toBeGreaterThanOrEqual(7);
    expect(contrast(DARK['on-danger'], DARK.danger)).toBeGreaterThanOrEqual(7);
  });
  it('work screen text and focus ring on the gray background', () => {
    expect(contrast(LIGHT['work-text'], LIGHT['work-bg'])).toBeGreaterThanOrEqual(7);
    expect(contrast(DARK['work-text'], DARK['work-bg'])).toBeGreaterThanOrEqual(7);
    // accent の焦点の枠は明るい表示の work-bg では足りない（第10章 2.3）：だから work-focus を使う
    expect(contrast(LIGHT.accent, LIGHT['work-bg'])).toBeLessThan(3);
    expect(contrast('#FFFFFF', LIGHT['work-bg'])).toBeGreaterThanOrEqual(7);
  });
  it('matches the values written in 第10章 2.3', () => {
    expect(contrast(LIGHT.text, LIGHT.bg)).toBeCloseTo(12.5, 0);
    expect(contrast(LIGHT.primary, LIGHT.bg)).toBeCloseTo(7.2, 0);
    expect(contrast(DARK.primary, DARK.bg)).toBeCloseTo(8.1, 0);
    expect(contrast(LIGHT.border, LIGHT.bg)).toBeCloseTo(3.4, 0);
  });
  it('targets and window minimum (2.7, 3.3)', () => {
    expect(MIN_TARGET_PX).toBe(44);
    expect(MIN_WINDOW).toEqual({ width: 1024, height: 700 });
  });
});
