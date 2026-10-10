<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 進みの表示（第10章 2.6）：何枚目か、残りの見込み、取り消し。
  import { t } from '$lib/t.svelte';
  import { etaParts } from '$lib/format';
  import type { ProgressState } from '$lib/store.svelte';
  import Button from './Button.svelte';
  let { progress, oncancel }: { progress: ProgressState; oncancel?: () => void } = $props();
  const eta = $derived(etaParts(progress.eta_secs));
</script>

<div class="progress" role="group" aria-label={t('common.progress')}>
  <progress
    max={progress.total || 1}
    value={progress.done}
    aria-valuemin="0"
    aria-valuemax={progress.total}
    aria-valuenow={progress.done}
  ></progress>
  <span aria-live="polite">
    {t('common.progress_count', { done: progress.done, total: progress.total })}
    {#if eta}
      ・{t('common.eta', { minutes: eta.minutes, seconds: eta.seconds })}
    {/if}
  </span>
  {#if oncancel}
    <Button onclick={oncancel}>{t('common.cancel_operation')}</Button>
  {/if}
</div>

<style>
  .progress {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-2) 0;
  }
  progress {
    flex: 1;
    height: 12px;
    accent-color: var(--c-primary);
  }
</style>
