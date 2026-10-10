<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script module lang="ts">
  export interface Column {
    key: string;
    label: string;
    sortable?: boolean;
  }
</script>

<script lang="ts" generics="T extends Record<string, unknown>">
  // 一覧（表）：並べ替え、絞り込みは呼ぶ側（第10章 2.6）。
  import type { Snippet } from 'svelte';
  let {
    columns,
    rows,
    cell,
    caption = '',
    onrow,
  }: {
    columns: Column[];
    rows: T[];
    cell: Snippet<[T, Column]>;
    caption?: string;
    onrow?: (row: T) => void;
  } = $props();
  let sortKey = $state<string | null>(null);
  let asc = $state(true);
  const sorted = $derived.by(() => {
    if (!sortKey) return rows;
    const k = sortKey;
    return [...rows].sort((a, b) => {
      const x = String(a[k] ?? '');
      const y = String(b[k] ?? '');
      return asc ? x.localeCompare(y) : y.localeCompare(x);
    });
  });
  function sortBy(c: Column) {
    if (!c.sortable) return;
    if (sortKey === c.key) asc = !asc;
    else {
      sortKey = c.key;
      asc = true;
    }
  }
</script>

<table>
  {#if caption}<caption>{caption}</caption>{/if}
  <thead>
    <tr>
      {#each columns as c (c.key)}
        <th scope="col" aria-sort={sortKey === c.key ? (asc ? 'ascending' : 'descending') : 'none'}>
          {#if c.sortable}
            <button onclick={() => sortBy(c)}>{c.label}{sortKey === c.key ? (asc ? ' ▲' : ' ▼') : ''}</button>
          {:else}
            {c.label}
          {/if}
        </th>
      {/each}
    </tr>
  </thead>
  <tbody>
    {#each sorted as r, i (i)}
      <tr class:clickable={!!onrow} onclick={() => onrow?.(r)}>
        {#each columns as c (c.key)}
          <td>{@render cell(r, c)}</td>
        {/each}
      </tr>
    {/each}
  </tbody>
</table>

<style>
  table {
    width: 100%;
    border-collapse: collapse;
    background: var(--c-surface);
    border-radius: var(--radius-sm);
  }
  th,
  td {
    text-align: left;
    padding: var(--sp-2) var(--sp-3);
    border-bottom: 1px solid var(--c-border);
    min-height: var(--target);
  }
  th button {
    background: none;
    border: 0;
    font: inherit;
    font-weight: 700;
    color: inherit;
    cursor: pointer;
    min-height: var(--target);
  }
  .clickable {
    cursor: pointer;
  }
</style>
