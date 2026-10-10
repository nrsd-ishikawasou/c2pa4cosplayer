<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts" generics="T">
  // 大量の一覧（第10章 3.4）：見えている行だけ描く。
  import type { Snippet } from 'svelte';
  import { visibleRange } from '$lib/geometry';
  let {
    items,
    rowHeight,
    height = 480,
    columns = 1,
    row,
    ariaLabel = '',
  }: {
    items: T[];
    rowHeight: number;
    height?: number;
    columns?: number;
    row: Snippet<[T, number]>;
    ariaLabel?: string;
  } = $props();
  let scrollTop = $state(0);
  const rows = $derived(Math.ceil(items.length / columns));
  const range = $derived(visibleRange(scrollTop, height, rowHeight, rows));
  const visible = $derived(
    Array.from({ length: Math.max(0, range.end - range.start) }, (_, i) => range.start + i),
  );
</script>

<div
  class="viewport"
  style={`height:${height}px`}
  role="list"
  aria-label={ariaLabel}
  onscroll={(e) => (scrollTop = (e.currentTarget as HTMLDivElement).scrollTop)}
>
  <div class="spacer" style={`height:${rows * rowHeight}px`}>
    {#each visible as r (r)}
      <div
        class="vrow"
        style={`top:${r * rowHeight}px;height:${rowHeight}px;grid-template-columns:repeat(${columns},1fr)`}
      >
        {#each Array.from({ length: columns }, (_, c) => r * columns + c) as idx (idx)}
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
    gap: var(--sp-2);
    padding: 0 var(--sp-2);
    box-sizing: border-box;
  }
</style>
