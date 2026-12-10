<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // VEX の行（id・題・区分の文・理由・直した版。第11章 5.3、OASIS CSAF 2.0 の 3.2.3.9。ui の段1設計 決め59、
  // 段2設計 項16）。G-21 は開いた知らせの中で、G-23 は並べて示す。中身は文字として描く（HTML にしない。第1章 6.2）。
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type VexRow = T.app_client.notices.VexRow;
  let { rows }: { rows: VexRow[] } = $props();
</script>

{#if rows.length === 0}<p class="note">{t('vex.empty')}</p>{/if}
<ul class="vex">
  {#each rows as r, i (`${i}:${r.id}`)}
    <li data-testid="vex-row">
      <strong lang="en">{r.id}</strong>
      {r.title}
      <span class="status" class:warn={r.status === 'affected'}>{t(`vex.status.${r.status}`)}</span>
      {#if r.reason}<span class="note">{t('vex.reason', { reason: r.reason })}</span>{/if}
      {#if r.fixed_in}<span class="note">{t('vex.fixed_in', { version: r.fixed_in })}</span>{/if}
    </li>
  {/each}
</ul>

<style>
  .vex {
    list-style: none;
    padding: 0;
    display: grid;
    gap: var(--sp-2);
  }
  .vex li {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    align-items: baseline;
  }
  .status {
    font-weight: 700;
  }
</style>
