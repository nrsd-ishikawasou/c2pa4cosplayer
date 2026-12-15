// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 状態の知らせ（WCAG 2.2 の 4.1.3）は、前から在る入れ物で読み上げへ渡す（W3C の技法 ARIA22・ARIA19 の確かめの手順1：
// 知らせを入れる入れ物は知らせが起きる前から role=status・role=alert を持つ）。T-L3-10。ui の段1設計 決め199。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import { announce, announcer } from '../src/lib/announce.svelte';

const SRC = join(__dirname, '..', 'src');
function svelteFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? svelteFiles(p) : p.endsWith('.svelte') ? [p] : [];
  });
}
const LIVE = /role="(status|alert)"|aria-live=/g;

describe('live regions (T-L3-10)', () => {
  it('live region の属性を持つのは App の告げ役の2つだけで、どちらも条件の塊の外', () => {
    const found: string[] = [];
    for (const f of svelteFiles(SRC)) {
      const s = readFileSync(f, 'utf-8').replace(/<(script|style)[^>]*>[\s\S]*?<\/\1>/g, (m) =>
        m.replace(/[^\n]/g, ' '),
      );
      for (const m of s.matchAll(LIVE)) {
        const before = s.slice(0, m.index);
        // 開いている条件の塊の数（{#if の数から {/if} の数を引く）
        const open = (before.match(/\{#if\b/g) ?? []).length - (before.match(/\{\/if\}/g) ?? []).length;
        found.push(`${f.slice(SRC.length + 1)} ${m[0]} if=${open}`);
      }
    }
    expect(found).toEqual(['App.svelte role="status" if=0', 'App.svelte role="alert" if=0']);
  });

  it('announce は付いた時と中身が変わった時に告げ役へ字を写し、aria-hidden の字を除く', async () => {
    const p = document.createElement('p');
    p.innerHTML = '<span aria-hidden="true">●</span>保存  しました';
    document.body.append(p);
    const h = announce(p);
    expect(announcer.status).toBe('保存 しました');
    p.textContent = '書き出しました';
    await tick();
    await new Promise((r) => setTimeout(r, 0));
    expect(announcer.status).toBe('書き出しました');
    h.destroy();
    const e = document.createElement('p');
    e.textContent = '保存できませんでした';
    document.body.append(e);
    const h2 = announce(e, 'alert');
    expect(announcer.alert).toBe('保存できませんでした');
    h2.destroy();
    document.body.innerHTML = '';
  });

  it('同じ字を続けて告げると、一度空になってから同じ字に戻る', async () => {
    const a = document.createElement('p');
    a.textContent = '写しました';
    document.body.append(a);
    const h1 = announce(a);
    expect(announcer.status).toBe('写しました');
    h1.destroy();
    const h2 = announce(a);
    expect(announcer.status).toBe('');
    await new Promise((r) => setTimeout(r, 0));
    expect(announcer.status).toBe('写しました');
    h2.destroy();
    document.body.innerHTML = '';
  });
});
