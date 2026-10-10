<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 案内役（第10章 2.1・2.6、DD-10-1）：初回・空の状態・完了・エラーの場面だけ。6表情。
  // 絵は NRSD の担当開発者が描く（内容の穴）。ここは置き場と代替の文だけで、仮の形を描く。
  import { t } from '$lib/t.svelte';
  export type Mood = 'normal' | 'happy' | 'thinking' | 'troubled' | 'caution' | 'sleep';
  let { mood = 'normal', size = 96, line = '' }: { mood?: Mood; size?: number; line?: string } = $props();
  const mouth: Record<Mood, string> = {
    normal: 'M30 60 q18 8 36 0',
    happy: 'M28 56 q20 18 40 0',
    thinking: 'M34 62 h28',
    troubled: 'M30 66 q18 -10 36 0',
    caution: 'M34 62 h28',
    sleep: 'M38 64 h20',
  };
</script>

<figure class="mascot" style={`--size:${size}px`}>
  <svg viewBox="0 0 96 96" width={size} height={size} role="img" aria-label={t(`mascot.${mood}`)}>
    <circle cx="48" cy="48" r="40" fill="var(--c-primary)" opacity="0.18" />
    <circle cx="48" cy="52" r="30" fill="var(--c-surface)" stroke="var(--c-primary)" stroke-width="2" />
    {#if mood === 'sleep'}
      <path d="M32 44 h12 M52 44 h12" stroke="var(--c-text)" stroke-width="3" stroke-linecap="round" />
    {:else}
      <circle cx="38" cy="46" r="3.5" fill="var(--c-text)" />
      <circle cx="58" cy="46" r="3.5" fill="var(--c-text)" />
    {/if}
    <path d={mouth[mood]} stroke="var(--c-text)" stroke-width="3" fill="none" stroke-linecap="round" />
    <rect x="40" y="74" width="16" height="10" rx="3" fill="var(--c-danger)" />
  </svg>
  {#if line}<figcaption>{line}</figcaption>{/if}
</figure>

<style>
  .mascot {
    display: flex;
    align-items: center;
    gap: var(--sp-4);
    margin: 0 0 var(--sp-4);
  }
  figcaption {
    background: var(--c-surface);
    border-radius: var(--radius-lg);
    padding: var(--sp-3) var(--sp-4);
    box-shadow: var(--shadow);
  }
</style>
