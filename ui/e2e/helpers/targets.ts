// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 的の大きさ（第10章 2.7 の表の WCAG 2.5.8・2.5.5：押せる的は44×44 CSS 画素以上）を実の WebView で測る（ui の段1設計
// 決め174）。jsdom は配置を計算しないので、画面の試験（vitest）では測れない。測りは記録だけで投げず、spec の最後の it で
// その spec の全部の画面の外れを1度に並べる（最初の外れで流れを止めない）。T-L4-08。
import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { browser } from '@wdio/globals';
import { CAP_MS, QUIET_MS, settlePage } from './settle.ts';
import { SHOTS } from './shotsflag.ts';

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
  // Flathub の screenshot の写しの流しは窓が 1000×700 なので測らない（P-9 の段1設計 決め52）
  if (SHOTS) return;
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

const textIssues = new Map<string, string>();
const shot = new Set<string>();

/**
 * 字を2.0倍にした時（WCAG 1.4.4。第10章 2.5 の設定の最大）と、等倍で字間を広げた時（1.4.12）に、字が欠けないかを
 * 実の WebView で測る（T-L4-11。ui の段1設計 決め195）。`--scale` と字間の style は一時に当てて、測った後に戻す。
 * 2.0倍の写しを画面ごとに1枚 e2e/out に撮る（第10章 2.7 の確かめの方法「2.0倍で全画面を撮る」）。
 */
export async function measureText(screen: string): Promise<void> {
  // 置く → 落ち着くまで待つ → 測る（ui の段1設計 決め213。後から届く中身と、行の高さの知らせの前の形を拾わない）
  const put = async (mode: 'scale' | 'spacing' | 'restore') => {
    await browser.execute(applyText, mode);
    await browser.execute(settlePage, QUIET_MS, CAP_MS);
  };
  try {
    await put('scale');
    const scaled = await browser.execute(collectText);
    if (!shot.has(screen)) {
      shot.add(screen);
      const dir = join(import.meta.dirname, '..', 'out');
      mkdirSync(dir, { recursive: true });
      await browser.saveScreenshot(join(dir, `scale2-${screen}.png`)).catch(() => undefined);
    }
    await put('spacing');
    const spaced = await browser.execute(collectText);
    await put('restore');
    for (const f of scaled) textIssues.set(`${screen} x2 ${f}`, `${screen} at 2.0x: ${f}`);
    for (const f of spaced) textIssues.set(`${screen} spacing ${f}`, `${screen} with text spacing: ${f}`);
  } catch (e) {
    textIssues.set(`${screen} error`, `${screen}: the text measurement failed: ${String(e)}`);
    await put('restore').catch(() => undefined);
  }
}

/** 頁の中で動く：字を2.0倍にする（scale）、等倍で WCAG 1.4.12 の字間を当てる（spacing）、両方を前に戻す（restore）。 */
function applyText(m: string): void {
  const root = document.documentElement;
  const w = window as unknown as { __prevScale?: string };
  if (m === 'scale') {
    w.__prevScale = root.style.getPropertyValue('--scale');
    root.style.setProperty('--scale', '2');
  } else if (m === 'spacing') {
    if (w.__prevScale) root.style.setProperty('--scale', w.__prevScale);
    else root.style.removeProperty('--scale');
    const s = document.createElement('style');
    s.id = 'wcag-text-spacing';
    // WCAG 2.2 の 1.4.12 の値（行の高さ 1.5、段落の後 2、字間 0.12、語間 0.16。字の大きさの倍）
    s.textContent =
      '* { line-height: 1.5 !important; letter-spacing: 0.12em !important; word-spacing: 0.16em !important; } p { margin-bottom: 2em !important; }';
    document.head.append(s);
  } else {
    // 途中で誤りが出た時も、字間と倍率の両方を前に戻す
    document.getElementById('wcag-text-spacing')?.remove();
    if (w.__prevScale) root.style.setProperty('--scale', w.__prevScale);
    else root.style.removeProperty('--scale');
  }
}

/** 頁の中で動く：省略記号で切れる字、hidden・clip の箱で切れる字、高さを越えてはみ出す字を、一番内側の要素で数える。 */
function collectText(): string[] {
  const hid = (v: string) => v === 'hidden' || v === 'clip';
  const found: { el: HTMLElement; text: string }[] = [];
  for (const el of Array.from(document.querySelectorAll<HTMLElement>('body *'))) {
    if (el.closest('[aria-hidden="true"], [inert], .visually-hidden, [role="application"]')) continue;
    const cs = getComputedStyle(el);
    if (
      cs.display === 'none' ||
      cs.visibility === 'hidden' ||
      cs.display === 'inline' ||
      cs.display === 'contents'
    )
      continue;
    const text = (el.textContent ?? '').trim();
    if (!text || (el.clientWidth === 0 && el.clientHeight === 0)) continue;
    // select の中の字は内側の塊の中にあり、その塊の余白（WebKitGTK 2.52.6 の Adwaita：上下左 5px、右 5px＋矢印 16px）の
    // 内の溢れは字を切らない（新しい WebKitGTK は 2px 溢れる）。select だけ許しを余白より小さい 4px にする（ui の決め248）
    const slack = el.tagName === 'SELECT' ? 4 : 1;
    const wide = el.scrollWidth > el.clientWidth + slack;
    const tall = el.scrollHeight > el.clientHeight + slack;
    let kind = '';
    if (cs.textOverflow === 'ellipsis' && wide) kind = 'truncated';
    else if ((hid(cs.overflowX) && wide) || (hid(cs.overflowY) && tall)) kind = 'clipped';
    else if (cs.overflowX === 'visible' && cs.overflowY === 'visible' && tall) kind = 'overflows';
    if (!kind) continue;
    const name = el.getAttribute('data-testid') || el.getAttribute('aria-label') || text.slice(0, 30);
    found.push({
      el,
      text: `${kind} ${el.tagName.toLowerCase()} "${name}" ${el.clientWidth}×${el.clientHeight}<${el.scrollWidth}×${el.scrollHeight}`,
    });
  }
  // 祖先は子のはみ出しも中身に入れるので、外れの子孫を持たない一番内側の物だけを残す
  return found.filter((f) => !found.some((g) => g !== f && f.el.contains(g.el))).map((f) => f.text);
}

const reflowIssues = new Map<string, string>();
let minWindow = false;

/** 起動で窓の中を最小の 1024×700 にそろえられたか（app.ts の useMinWindow。ui の段1設計 決め203）。 */
export function setMinWindow(ok: boolean): void {
  minWindow = ok;
}

/**
 * 頁の中で動く測り（`browser.execute` に字で送るので、外の名に触れない）。頁の根と、横に動ける全部の箱（計算した
 * overflow-x が auto・scroll。overflow-y だけを書いた箱も横は auto に計算される）のうち、scroll の幅が client の幅を
 * 1 超える物を「名 client<scroll」で返す。入力の欄（1行の値の横の送りは欄の常の動き）は除く。写真の画布（H-41）は
 * overflow が hidden で入らない（ui の段1設計 決め205）。
 */
function collectReflow(): string[] {
  const out: string[] = [];
  const label = (el: Element): string => {
    const own = el.getAttribute('data-testid') ?? (el.id || null);
    if (own) return own;
    const cls = Array.from(el.classList).find((c) => !c.startsWith('svelte-'));
    const near = el.parentElement?.closest('[data-testid]')?.getAttribute('data-testid');
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ''}${near ? ` in ${near}` : ''}`;
  };
  // はみ出させた元：箱の client の右端を越える子孫と、自分の中身（字）が横に出る visible の子孫のうち、ほかの候補を
  // 含まない一番内側の物を2つまで。箱との間の overflow が visible でない祖先に閉じ込められた物は外す（決め212）
  const culprits = (box: Element): string => {
    const limit = box.getBoundingClientRect().left + box.clientLeft + box.clientWidth;
    const contained = (d: Element): boolean => {
      for (let a = d.parentElement; a && a !== box; a = a.parentElement)
        if (getComputedStyle(a).overflowX !== 'visible') return true;
      return false;
    };
    const found = Array.from(box.querySelectorAll('*')).filter((d) => {
      const cs = getComputedStyle(d);
      const r = d.getBoundingClientRect();
      if (cs.display === 'none' || (r.width === 0 && r.height === 0) || contained(d)) return false;
      return r.right > limit + 1 || (cs.overflowX === 'visible' && d.scrollWidth > d.clientWidth + 1);
    });
    const inner = found.filter((c) => !found.some((o) => o !== c && c.contains(o))).slice(0, 2);
    return inner.length
      ? ` <- ${inner.map((d) => `${label(d)} "${(d.textContent ?? '').trim().slice(0, 30)}"`).join(', ')}`
      : '';
  };
  const root = document.scrollingElement;
  if (root && root.scrollWidth > root.clientWidth + 1)
    out.push(`page ${root.clientWidth}<${root.scrollWidth}${culprits(root)}`);
  for (const el of Array.from(document.body.querySelectorAll('*'))) {
    if (
      el instanceof HTMLInputElement ||
      el instanceof HTMLTextAreaElement ||
      el instanceof HTMLSelectElement
    )
      continue;
    const x = getComputedStyle(el).overflowX;
    if (x !== 'auto' && x !== 'scroll') continue;
    if (el.scrollWidth > el.clientWidth + 1)
      out.push(`${label(el)} ${el.clientWidth}<${el.scrollWidth}${culprits(el)}`);
  }
  return out;
}

/**
 * 最小の窓（第10章 3.1・2.7「再配置」：窓の最小 1024×700 で横の移動なし）で、頁と横に動ける全部の箱に横の
 * はみ出しが無いかを測る（T-L4-12。ui の段1設計 決め203・205）。
 */
export async function measureReflow(screen: string): Promise<void> {
  if (!minWindow) return;
  const found = await browser.execute(collectReflow);
  for (const f of found) reflowIssues.set(`${screen} ${f}`, `${screen}: ${f}`);
}

/**
 * 測りが実の WebView で働く事を、わざと横にはみ出す箱で確かめる（ui の段1設計 決め205 (c)。8.6 の「わざと違反する
 * 入力で働くことを確かめる」）。拾われなければ止める（0件が確かめでなくなるため）。
 */
export async function probeReflow(): Promise<void> {
  await browser.execute(() => {
    const box = document.createElement('div');
    box.dataset.testid = 'reflow-probe';
    box.style.cssText = 'position:fixed;left:0;top:0;width:40px;height:8px;overflow-x:auto;overflow-y:hidden';
    const wide = document.createElement('div');
    wide.style.cssText = 'width:200px;height:1px';
    box.appendChild(wide);
    document.body.appendChild(box);
  });
  try {
    const found = await browser.execute(collectReflow);
    if (!found.some((f) => f.startsWith('reflow-probe ')))
      throw new Error(
        `the reflow measurement did not find the probe box (T-L4-12): ${JSON.stringify(found)}`,
      );
    // 同じ箱は、中に焦点を受ける物の無いスクロールする箱でもある（T-L4-13。ui の段1設計 決め215）
    const unreachable = await browser.execute(collectScrollers);
    if (!unreachable.some((f) => f.startsWith('reflow-probe ')))
      throw new Error(
        `the keyboard reach measurement did not find the probe box (T-L4-13): ${JSON.stringify(unreachable)}`,
      );
  } finally {
    await browser.execute(() => document.querySelector('[data-testid="reflow-probe"]')?.remove());
  }
}

/** axe-core（ui の依存の版）の字。頁に流して `window.axe` を置く（T-L4-14。ui の段1設計 決め223）。 */
const AXE_SOURCE = readFileSync(
  join(import.meta.dirname, '..', '..', 'node_modules', 'axe-core', 'axe.min.js'),
  'utf8',
);
/** L3（ui/tests/axe.test.ts の EXPERIMENTAL_A_AA）と同じ試しの規則。tools/tests の test_ci が一覧を比べる。 */
const AXE_EXPERIMENTAL = ['css-orientation-lock', 'p-as-heading', 'table-fake-caption'];
const axeIssues = new Map<string, string>();

/** 頁に axe-core が無ければ入れる（頁ごとに1度）。 */
async function ensureAxe(): Promise<void> {
  const has = await browser.execute(() => typeof (window as unknown as { axe?: unknown }).axe === 'object');
  if (!has) await browser.execute(AXE_SOURCE);
}

/**
 * 実の WebView の文書の全体に axe-core を回す（第10章 2.7「CI で自動の検査（axe-core の系統）を全画面に回し」。T-L4-14）。
 * L3（jsdom）が止めた配置・描画・App の作りの規則も回す。止めるのは target-size だけ（T-L4-08 が 44px と本質の例外の
 * 印で測る。axe は印を知らない）。
 */
export async function measureAxe(screen: string): Promise<void> {
  try {
    await ensureAxe();
    const found = await browser.execute(async (experimental: string[]): Promise<string[]> => {
      type Result = { violations: { id: string; nodes: { target: unknown[] }[] }[] };
      const ax = (window as unknown as { axe: { run: (c: Document, o: object) => Promise<Result> } }).axe;
      const r = await ax.run(document, {
        rules: Object.fromEntries([
          ['target-size', { enabled: false }],
          // AAA の色の対比（1.4.6、7:1。既定で切。仕様の第10章 2.7 は本文と補足を 7:1。決め226）
          ['color-contrast-enhanced', { enabled: true }],
          ...experimental.map((x) => [x, { enabled: true }]),
        ]),
        resultTypes: ['violations'],
      });
      return r.violations.map(
        (v) =>
          `${v.id}: ${v.nodes
            .slice(0, 3)
            .map((n) => n.target.join(' '))
            .join(', ')}`,
      );
    }, AXE_EXPERIMENTAL);
    for (const f of found) axeIssues.set(`${screen} ${f}`, `${screen}: ${f}`);
  } catch (e) {
    axeIssues.set(`${screen} error`, `${screen}: axe-core failed: ${String(e)}`);
  }
}

/**
 * axe-core が実の WebView で働く事を、わざと色の比の足りない字で確かめる（ui の段1設計 決め223 (b)。8.6 の「わざと違反
 * する入力で働くことを確かめる」）。拾わなければ止める。
 */
export async function probeAxe(): Promise<void> {
  await ensureAxe();
  await browser.execute(() => {
    const p = document.createElement('p');
    p.dataset.testid = 'axe-probe';
    p.textContent = 'axe probe';
    p.style.cssText = 'position:fixed;left:0;top:24px;margin:0;color:#777;background:#888';
    document.body.appendChild(p);
  });
  try {
    const n = await browser.execute(async (): Promise<number> => {
      type Result = { violations: { id: string }[] };
      const ax = (window as unknown as { axe: { run: (c: object, o: object) => Promise<Result> } }).axe;
      const r = await ax.run(
        { include: [['[data-testid="axe-probe"]']] },
        { runOnly: { type: 'rule', values: ['color-contrast'] }, resultTypes: ['violations'] },
      );
      return r.violations.length;
    });
    if (n === 0) throw new Error('axe-core did not find the low contrast probe (T-L4-14)');
  } finally {
    await browser.execute(() => document.querySelector('[data-testid="axe-probe"]')?.remove());
  }
}

const scrollIssues = new Map<string, string>();

/**
 * 頁の中で動く：スクロールする箱（計算した overflow-x か overflow-y が auto・scroll）で中身が箱より大きい物のうち、
 * キーボードで届かない物（`tabindex` の属性が 0 以上でなく、中に焦点を受ける要素も無い）を返す（WCAG 2.1.1。axe-core の
 * scrollable-region-focusable と同じ考え。エンジンの既定（Chromium の送れる箱）に依らず、作りの側の印で見る。決め215）。
 */
function collectScrollers(): string[] {
  const out: string[] = [];
  const label = (el: Element): string => {
    const own = el.getAttribute('data-testid') ?? (el.id || null);
    if (own) return own;
    const cls = Array.from(el.classList).find((c) => !c.startsWith('svelte-'));
    const near = el.parentElement?.closest('[data-testid]')?.getAttribute('data-testid');
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ''}${near ? ` in ${near}` : ''}`;
  };
  const focusable =
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]';
  const reachable = (el: Element) => {
    const t = el.getAttribute('tabindex');
    return t !== null && Number(t) >= 0;
  };
  for (const el of Array.from(document.body.querySelectorAll('*'))) {
    if (
      el instanceof HTMLInputElement ||
      el instanceof HTMLTextAreaElement ||
      el instanceof HTMLSelectElement
    )
      continue;
    const cs = getComputedStyle(el);
    const scrolls = (v: string) => v === 'auto' || v === 'scroll';
    if (!scrolls(cs.overflowX) && !scrolls(cs.overflowY)) continue;
    const over = el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1;
    if (!over || reachable(el)) continue;
    const inner = Array.from(el.querySelectorAll(focusable)).some(
      (d) => !d.matches('[tabindex]') || reachable(d),
    );
    if (!inner)
      out.push(`${label(el)} ${el.clientWidth}×${el.clientHeight}<${el.scrollWidth}×${el.scrollHeight}`);
  }
  return out;
}

/** 画面の、キーボードで届かないスクロールする箱を記録する（T-L4-13。窓の大きさに依らず回す）。 */
export async function measureScrollers(screen: string): Promise<void> {
  const found = await browser.execute(collectScrollers);
  for (const f of found) scrollIssues.set(`${screen} ${f}`, `${screen}: ${f}`);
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
  if (textIssues.size > 0)
    parts.push(`text lost at 2.0x or with text spacing (T-L4-11):\n` + [...textIssues.values()].join('\n'));
  if (reflowIssues.size > 0)
    parts.push(
      `horizontal scroll in the minimum window 1024x700 (T-L4-12):\n` + [...reflowIssues.values()].join('\n'),
    );
  if (scrollIssues.size > 0)
    parts.push(
      `boxes that scroll but cannot be reached by keyboard (T-L4-13):\n` +
        [...scrollIssues.values()].join('\n'),
    );
  if (axeIssues.size > 0)
    parts.push(`axe-core violations in the real WebView (T-L4-14):\n` + [...axeIssues.values()].join('\n'));
  if (parts.length > 0) throw new Error(parts.join('\n'));
}
