<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 段階の表示（第10章 2.6）：画面の上端。段の名前と番号、今の段を強調。
  import { t } from '$lib/t.svelte';
  let { keys, index }: { keys: string[]; index: number } = $props();
</script>

<ol class="stepper" aria-label={t('common.steps')}>
  {#each keys as k, i (k)}
    <li class:current={i === index} class:done={i < index} aria-current={i === index ? 'step' : undefined}>
      <span class="num">{i + 1}</span>
      <span>{t(k)}</span>
    </li>
  {/each}
</ol>

<style>
  .stepper {
    display: flex;
    gap: var(--sp-4);
    list-style: none;
    padding: var(--sp-2) 0;
    margin: 0 0 var(--sp-4);
    border-bottom: 1px solid var(--c-border);
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--c-muted);
  }
  .num {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 2px solid var(--c-border);
    font-weight: 700;
  }
  .current {
    color: var(--c-text);
    font-weight: 700;
  }
  .current .num {
    background: var(--c-primary);
    color: var(--c-on-primary);
    border-color: var(--c-primary);
  }
  .done .num::after {
    content: '✓';
  }
  .done .num {
    font-size: 0;
  }
  .done .num::after {
    font-size: var(--fs-note);
  }
</style>
