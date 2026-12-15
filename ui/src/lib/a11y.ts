// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 見やすさ（第10章 2.3・2.7）。色の名前と値、WCAG のコントラストの式。部品は直接の色の値を持たない（CSS の変数）。

export const LIGHT = {
  bg: '#FFF7FA',
  surface: '#FFFFFF',
  text: '#3B2B3A',
  muted: '#614F5E',
  primary: '#932C5B',
  'on-primary': '#FFFFFF',
  accent: '#3B5393',
  success: '#1D6042',
  warn: '#754C00',
  danger: '#A2221B',
  border: '#9C7E95',
  'on-danger': '#FFFFFF',
  'on-warn': '#FFFFFF',
  'work-bg': '#595959',
  'work-text': '#FFFFFF',
  'focus-inner': '#FFFFFF',
  'focus-outer': '#000000',
} as const;

export const DARK = {
  bg: '#1E1820',
  surface: '#2A222D',
  text: '#F7EAF2',
  muted: '#CDB9C8',
  primary: '#FF8CC0',
  'on-primary': '#2A0E1C',
  accent: '#9FB4F2',
  success: '#7ED3A8',
  warn: '#F2C265',
  danger: '#FF9086',
  border: '#8C7389',
  'on-danger': '#2A0E1C',
  'on-warn': '#2A0E1C',
  'work-bg': '#3A3A3A',
  'work-text': '#FFFFFF',
  'focus-inner': '#FFFFFF',
  'focus-outer': '#000000',
} as const;

export type ColorName = keyof typeof LIGHT;

/** 本文・補足・印の色（地に対して 7:1 以上）。 */
export const TEXT_COLORS: ColorName[] = ['text', 'muted', 'primary', 'accent', 'success', 'warn', 'danger'];

export function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

function channel(c: number): number {
  const s = c / 255;
  return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

/** WCAG 2.x の相対輝度。 */
export function luminance(hex: string): number {
  const [r, g, b] = hexToRgb(hex);
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

/** コントラスト比（(L1+0.05)/(L2+0.05)）。 */
export function contrast(a: string, b: string): number {
  const la = luminance(a);
  const lb = luminance(b);
  const [hi, lo] = la >= lb ? [la, lb] : [lb, la];
  return (hi + 0.05) / (lo + 0.05);
}

/** 押せる的の最小（第10章 2.7：44×44 CSS 画素）。 */
export const MIN_TARGET_PX = 44;
/** 窓の最小（第10章 3.3）。 */
export const MIN_WINDOW = { width: 1024, height: 700 };

/** 焦点の当たる物（確かめの窓の閉じ込めと、焦点の順序の文書 dev/generated/focus-order.json。ui の段1設計 決め178）。 */
export const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

/** 焦点を窓の中に閉じ込める（確かめの窓）。 */
/** Tab の鍵か。WebKitGTK 2.52 の Shift＋Tab は `key` が "Unidentified"、`code` が "Tab" で届く（GTK は Shift＋Tab を
 *  鍵の値 ISO_Left_Tab にする。X の鍵の事件で確かめた。ui の段1設計 決め192 の DF8）ので、`code` でも見る。 */
export function isTab(e: KeyboardEvent): boolean {
  return e.key === 'Tab' || e.code === 'Tab';
}

export function trapFocus(root: HTMLElement, e: KeyboardEvent): void {
  if (!isTab(e)) return;
  const focusables = root.querySelectorAll<HTMLElement>(FOCUSABLE);
  if (!focusables.length) return;
  const first = focusables[0]!;
  const last = focusables[focusables.length - 1]!;
  if (e.shiftKey && document.activeElement === first) {
    last.focus();
    e.preventDefault();
  } else if (!e.shiftKey && document.activeElement === last) {
    first.focus();
    e.preventDefault();
  }
}
