<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 3-2-1 の置き方の図（写し3つ・媒体2種類・離れた所1つ。第8章 5.6、第10章 3.5 の G-05。ui の決め102 (a)）。
  // 色だけで示さず、数と形と文字で示す（第10章 2.3）。図の名前は G-05 の1行の文と同じ。
  import { t } from '$lib/t.svelte';
  const uid = $props.id();
</script>

<svg class="rule321" viewBox="0 0 360 110" role="img" aria-labelledby={`${uid}-title`}>
  <title id={`${uid}-title`}>{t('g05.rule_321')}</title>
  <!-- 写し3つ（重ねた紙） -->
  {#each [0, 1, 2] as i (i)}<rect x={12 + i * 14} y={12 + i * 6} width="40" height="50" rx="3" />{/each}
  <text x="45" y="98" text-anchor="middle">{t('g05.rule_321_copies')}</text>
  <!-- 媒体2種類（形の違う2つ：箱と円盤） -->
  <rect x="140" y="20" width="36" height="46" rx="5" />
  <circle cx="212" cy="43" r="23" />
  <circle cx="212" cy="43" r="5" />
  <text x="180" y="98" text-anchor="middle">{t('g05.rule_321_media')}</text>
  <!-- 離れた所1つ（家の形） -->
  <path d="M282 44 L307 20 L332 44 L332 68 L282 68 Z" />
  <text x="307" y="98" text-anchor="middle">{t('g05.rule_321_offsite')}</text>
</svg>

<style>
  .rule321 {
    display: block;
    width: 100%;
    max-width: 360px;
    height: auto;
    margin: var(--sp-2) 0;
  }
  .rule321 rect,
  .rule321 circle,
  .rule321 path {
    fill: var(--c-surface);
    stroke: var(--c-accent);
    stroke-width: 2;
  }
  .rule321 text {
    fill: var(--c-text);
    font-size: 13px;
  }
</style>
