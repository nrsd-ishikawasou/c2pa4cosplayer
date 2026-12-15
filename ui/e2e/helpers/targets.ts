// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 的の大きさ（第10章 2.7 の表の WCAG 2.5.8・2.5.5：押せる的は44×44 CSS 画素以上）を実の WebView で測る（ui の段1設計
// 決め174）。jsdom は配置を計算しないので、画面の試験（vitest）では測れない。測りは記録だけで投げず、spec の最後の it で
// その spec の全部の画面の外れを1度に並べる（最初の外れで流れを止めない）。T-L4-08。
import { browser } from '@wdio/globals';

export const MIN_TARGET = 44;

type Found = { what: string; w: number; h: number };
const issues = new Map<string, string>();

/** 今の画面の押せる的のうち44×44 に満たない物を記録する（同じ画面と名は1度）。 */
export async function measureTargets(screen: string): Promise<void> {
  const found = await browser.execute((min: number): Found[] => {
    const sel = [
      'button',
      'a[href]',
      'input:not([type="hidden"])',
      'select',
      'textarea',
      'summary',
      '[role="button"]',
      '[role="link"]',
      '[role="checkbox"]',
      '[role="radio"]',
      '[role="tab"]',
      '[role="switch"]',
      '[role="menuitem"]',
      '[role="slider"]',
      '[tabindex]:not([tabindex="-1"])',
    ].join(',');
    const out: Found[] = [];
    for (const el of Array.from(document.querySelectorAll<HTMLElement>(sel))) {
      if (el.closest('[aria-hidden="true"], [inert]')) continue;
      // WCAG 2.5.5 の例外 Essential：形と大きさが意味を持つ物（画布の上の塊。取っ手と数の欄で同じ操作ができる。決め187）。
      // 印は要素そのものだけに効かせ、塊の子の取っ手（44 の当たりの範囲）は測る
      if (el.hasAttribute('data-target-exception')) continue;
      if ((el as HTMLButtonElement).disabled || el.getAttribute('aria-disabled') === 'true') continue;
      const cs = getComputedStyle(el);
      if (cs.visibility === 'hidden' || cs.display === 'none') continue;
      let r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      // 文の中のリンク（WCAG 2.5.5 の Inline の例外）
      if (el.tagName === 'A') {
        const block = el.closest('p, li, dd, td, figcaption, blockquote');
        if (block && (block.textContent ?? '').trim() !== (el.textContent ?? '').trim()) continue;
      }
      // ラベルに包まれた物はラベルの矩形が的（ラベルを押しても効く）
      const label = el.closest('label');
      if (label) r = label.getBoundingClientRect();
      if (r.width + 0.5 < min || r.height + 0.5 < min) {
        const labels = (el as HTMLInputElement).labels;
        const name =
          el.getAttribute('data-testid') ||
          el.getAttribute('aria-label') ||
          (labels?.[0]?.textContent ?? '').trim().slice(0, 30) ||
          (el.textContent ?? '').trim().slice(0, 30) ||
          el.tagName.toLowerCase();
        out.push({
          what: `${el.tagName.toLowerCase()} "${name}"`,
          w: Math.round(r.width),
          h: Math.round(r.height),
        });
      }
    }
    return out;
  }, MIN_TARGET);
  for (const f of found) issues.set(`${screen} ${f.what}`, `${screen}: ${f.what} ${f.w}×${f.h}`);
}

const covered = new Map<string, string>();

/** testid の要素の中の押せる的が、他の要素に覆われていないかを見る（T-L4-09。ui の段1設計 決め189）。的ごとに見える所へ
 *  送り、真ん中の点の一番上の要素（`elementFromPoint`）がその的・その中の物・包むラベルでなければ記録する。押せない的も
 *  配置の確かめとして含める。G-09 の拡大の画布が最小の高さで入れ物の外へはみ出し、写真の道具の上を覆っていた。 */
export async function measureCovered(screen: string, testid: string): Promise<void> {
  const found = await browser.execute((id: string): string[] => {
    const root = document.querySelector(`[data-testid="${id}"]`);
    if (!root) return [`(no element "${id}")`];
    const sel =
      'button, a[href], input:not([type="hidden"]), select, textarea, summary, [role="button"], [role="slider"], [tabindex]:not([tabindex="-1"])';
    const out: string[] = [];
    for (const el of Array.from(root.querySelectorAll<HTMLElement>(sel))) {
      if (el.closest('[aria-hidden="true"], [inert]')) continue;
      const cs = getComputedStyle(el);
      if (cs.visibility === 'hidden' || cs.display === 'none') continue;
      el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
      const label = el.closest('label');
      if (hit && (hit === el || el.contains(hit) || (label !== null && label.contains(hit)))) continue;
      const labels = (el as HTMLInputElement).labels;
      const name =
        el.getAttribute('data-testid') ||
        el.getAttribute('aria-label') ||
        (labels?.[0]?.textContent ?? '').trim().slice(0, 30) ||
        (el.textContent ?? '').trim().slice(0, 30) ||
        el.tagName.toLowerCase();
      const by = hit
        ? `${hit.tagName.toLowerCase()}${hit.classList.length ? `.${hit.classList[0]}` : ''}`
        : 'nothing';
      out.push(`${el.tagName.toLowerCase()} "${name}" under ${by}`);
    }
    return out;
  }, testid);
  for (const f of found) covered.set(`${screen} ${f}`, `${screen}: ${f}`);
}

/** この spec で測った画面の全部の外れ（大きさと覆い）を並べて落とす。 */
export function assertTargets(): void {
  const parts: string[] = [];
  if (issues.size > 0) {
    parts.push(
      `targets smaller than ${MIN_TARGET}×${MIN_TARGET} CSS px (第10章 2.7):\n` +
        [...issues.values()].join('\n'),
    );
  }
  if (covered.size > 0)
    parts.push(`targets covered by another element (T-L4-09):\n` + [...covered.values()].join('\n'));
  if (parts.length > 0) throw new Error(parts.join('\n'));
}
