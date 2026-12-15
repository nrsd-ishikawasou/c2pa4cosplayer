<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 知らせの帯（第10章 2.6・3.7）：閉じるまで残る。自動で消さない。
  import { t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { store, type BannerItem } from '$lib/store.svelte';
  import { formatDate } from '$lib/format';
  import Icon from './Icon.svelte';
  let {
    items,
    onclose,
    onopen,
    opens,
  }: {
    items: BannerItem[];
    onclose: (id: number) => void;
    onopen?: (b: BannerItem) => void;
    /** 「開く」を出す帯（無ければ全部。拡張の記録の帯だけに出す。ui の段1設計 決め73）。 */
    opens?: (b: BannerItem) => boolean;
  } = $props();
  function kindOf(key: string): 'warn' | 'danger' | 'info' {
    if (key.includes('fail') || key.includes('rejected') || key.includes('broken') || key.includes('missing'))
      return 'danger';
    if (
      key.includes('expired') ||
      key.includes('unreachable') ||
      key.includes('deadline') ||
      key.includes('root_')
    )
      return 'warn';
    return 'info';
  }
  // 差し込みの日付は G-21 の行と同じく整える（中心は UTC の RFC 3339 で渡す。ui の段1設計 決め109）
  function argsOf(b: BannerItem): Record<string, string | number> {
    const d = b.args.date;
    return typeof d === 'string'
      ? { ...b.args, date: formatDate(store.lang, d, { dateOnly: true }) }
      : b.args;
  }
</script>

{#each items as b (b.id)}
  {@const kind = kindOf(b.key)}
  <div class={`banner ${kind}`}>
    <Icon name={kind === 'danger' ? 'error' : kind === 'warn' ? 'warn' : 'info'} />
    <span class="text" use:announce>
      {t(`${b.key}.text`, argsOf(b))}
      {#if b.number}<span class="num">{b.number}</span>{/if}
    </span>
    {#if onopen && (!opens || opens(b))}
      <button class="open" onclick={() => onopen(b)}>{t('common.open')}</button>
    {/if}
    <button class="close" aria-label={t('common.close')} onclick={() => onclose(b.id)}
      ><Icon name="close" /></button
    >
  </div>
{/each}

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius-sm);
    border: 2px solid var(--c-border);
    background: var(--c-surface);
    margin-bottom: var(--sp-2);
  }
  .warn {
    border-color: var(--c-warn);
  }
  .danger {
    border-color: var(--c-danger);
  }
  .text {
    flex: 1;
  }
  .num {
    margin-left: var(--sp-2);
    font-size: var(--fs-note);
    color: var(--c-muted);
  }
  button {
    min-width: var(--target);
    min-height: var(--target);
    background: none;
    border: 0;
    font: inherit;
    cursor: pointer;
    color: var(--c-accent);
  }
</style>
