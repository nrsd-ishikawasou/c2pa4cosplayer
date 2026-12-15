<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // エラーの型（第10章 DD-10-8・6.3）：何が起きたか／原本と記録は無事か／次にすること／番号。
  import { err, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import Mascot from './Mascot.svelte';
  let {
    number,
    detail = null,
    withMascot = false,
  }: {
    number: string;
    /** 誤りの引数の字（無いファイルの道、読み戻しのどの確かめか等。ui の段1設計 決め108 (a)）。 */
    detail?: string | null;
    withMascot?: boolean;
  } = $props();
  const parts = $derived(err(number));
  const offline = $derived(number.startsWith('NET-'));
</script>

<div class="error-view" use:announce={'alert'} data-testid="error-view" data-number={number}>
  {#if withMascot}<Mascot mood="troubled" size={64} />{/if}
  <dl>
    <dt>{t('error.what')}</dt>
    <dd>{parts.what}</dd>
    <dt>{t('error.safe')}</dt>
    <dd>{parts.safe}</dd>
    <dt>{t('error.next')}</dt>
    <dd>
      {parts.next}{#if offline}
        {t('error.offline_hint')}{/if}
    </dd>
    <dt>{t('error.number')}</dt>
    <dd class="num">{parts.number}</dd>
    {#if detail}<dt>{t('error.detail')}</dt>
      <dd class="num" lang="en" data-testid="error-detail">{detail}</dd>{/if}
  </dl>
</div>

<style>
  .error-view {
    border: 2px solid var(--c-danger);
    border-radius: var(--radius);
    padding: var(--sp-4);
    background: var(--c-surface);
    margin: var(--sp-3) 0;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--sp-1) var(--sp-4);
    margin: 0;
  }
  dt {
    font-weight: 700;
    color: var(--c-muted);
  }
  dd {
    margin: 0;
  }
  .num {
    font-family: ui-monospace, monospace;
  }
</style>
