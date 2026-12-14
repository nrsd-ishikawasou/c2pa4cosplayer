<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
SPDX-License-Identifier: Apache-2.0
-->
<script lang="ts">
  // 印の凡例（第10章 2.3「画面の凡例に意味を書く」）：族の全部の段の印と字を畳んで並べる。ui の段1設計 決め182。
  import StageMark, { MARKS, type Family } from './StageMark.svelte';
  import { t } from '$lib/t.svelte';
  let { family }: { family: Family } = $props();
  function text(stage: string): string {
    if (family === 'match') return t(`match_level.${stage}`);
    if (family === 'status') return t(`status.${stage}`);
    return t(`g12.original_${stage}`);
  }
</script>

<details class="legend" data-testid={`legend-${family}`}>
  <summary>{t('legend.title')}</summary>
  <ul>
    {#each Object.keys(MARKS[family]) as s (s)}
      <li><StageMark {family} stage={s} /> {text(s)}</li>
    {/each}
  </ul>
</details>

<style>
  .legend summary {
    min-height: var(--target);
    padding: var(--sp-2) 0;
    cursor: pointer;
  }
  .legend ul {
    list-style: none;
    padding: 0;
    margin: 0 0 var(--sp-2);
  }
  .legend li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
</style>
