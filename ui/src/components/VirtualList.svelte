<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts" generics="T">
  // 大量の一覧（第10章 3.4）：見えている行だけ描く。
  import type { Snippet } from 'svelte';
  import { gridColumns, visibleRange } from '$lib/geometry';
  let {
    items,
    rowHeight,
    height = 480,
    columns = 1,
    minColumnWidth = 0,
    row,
    ariaLabel = '',
  }: {
    items: T[];
    rowHeight: number;
    height?: number;
    /** 列の数の最大（minColumnWidth が無ければ、この数で並べる） */
    columns?: number;
    /** 1列の最小の幅（CSS 画素）。あれば箱の幅に入るだけの列で並べる（ui の段1設計 決め208） */
    minColumnWidth?: number;
    row: Snippet<[T, number]>;
    ariaLabel?: string;
  } = $props();
  /** 行の左右の余白と列の間（CSS 画素）。列の数の計算と行の style の両方がこの値を使う（決め208） */
  const ROW_PAD = 8;
  const ROW_GAP = 8;
  let scrollTop = $state(0);
  let spacer = $state<HTMLDivElement | null>(null);
  let viewport = $state<HTMLDivElement | null>(null);
  /** 箱の中の幅（minColumnWidth がある時だけ見張る） */
  let width = $state(0);
  /** 描いた行の高さの最大。字の倍率（第10章 2.5 の最大 2.0倍）・字間・訳の長さで rowHeight を越えた時に、行の間隔を
   *  これに合わせる（決め打ちの間隔では次の行に重なる。ui の段1設計 決め198）。 */
  let measured = $state(0);
  const step = $derived(Math.max(rowHeight, measured));
  const cols = $derived(gridColumns(width, minColumnWidth, columns, ROW_PAD, ROW_GAP));
  const rows = $derived(Math.ceil(items.length / cols));
  const range = $derived(visibleRange(scrollTop, height, step, rows));
  const visible = $derived(
    Array.from({ length: Math.max(0, range.end - range.start) }, (_, i) => range.start + i),
  );
  // 描く行が変わるたびに、行の大きさを見張り直す
  $effect(() => {
    void visible;
    const host = spacer;
    if (!host) return;
    const rowEls = () => Array.from(host.children) as HTMLElement[];
    const ro = new ResizeObserver(() => {
      measured = Math.max(0, ...rowEls().map((el) => el.offsetHeight));
    });
    for (const el of rowEls()) ro.observe(el);
    return () => ro.disconnect();
  });
  // 箱の中の幅を見張り、列の数を決め直す（決め208）
  $effect(() => {
    const box = viewport;
    if (!box || minColumnWidth <= 0) return;
    const ro = new ResizeObserver(() => {
      width = box.clientWidth;
    });
    ro.observe(box);
    return () => ro.disconnect();
  });
</script>

<div
  bind:this={viewport}
  class="viewport"
  style={`height:${height}px`}
  role="list"
  aria-label={ariaLabel}
  onscroll={(e) => (scrollTop = (e.currentTarget as HTMLDivElement).scrollTop)}
>
  <div class="spacer" bind:this={spacer} style={`height:${rows * step}px`}>
    {#each visible as r (r)}
      <div
        class="vrow"
        style={`top:${r * step}px;min-height:${rowHeight}px;grid-template-columns:repeat(${cols},1fr);gap:${ROW_GAP}px;padding:0 ${ROW_PAD}px`}
      >
        {#each Array.from({ length: cols }, (_, c) => r * cols + c) as idx (idx)}
          {#if idx < items.length}
            <div role="listitem">{@render row(items[idx] as T, idx)}</div>
          {/if}
        {/each}
      </div>
    {/each}
  </div>
</div>

<style>
  .viewport {
    overflow-y: auto;
    position: relative;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
  }
  .spacer {
    position: relative;
  }
  .vrow {
    position: absolute;
    left: 0;
    right: 0;
    display: grid;
    box-sizing: border-box;
  }
</style>
