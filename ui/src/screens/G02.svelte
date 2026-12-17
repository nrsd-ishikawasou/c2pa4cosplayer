<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-02 同意（第10章 3.5、第12章 DD-12-2・DD-12-3）。要点、全文、版と効力の日、同意して／同意せずに次へ。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type TermsView = T.app_client.commands.startup.TermsView;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  let { router }: ScreenProps = $props();
  let terms = $state<TermsView | null>(null);
  let busy = $state(false);
  const changed = $derived(store.startup?.terms_changed ?? false);

  onMount(async () => {
    terms = await commands.get_terms();
  });

  async function decide(accepted: boolean) {
    busy = true;
    try {
      const st = await commands.record_consent(terms?.version ?? '', accepted);
      if (store.startup)
        store.startup = {
          ...store.startup,
          state: st,
          terms_changed: false,
          consented_version: accepted ? (terms?.version ?? null) : store.startup.consented_version,
        };
      if (changed || store.startup?.has_identity) router.replace('G07');
      else router.replace('G03');
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="g02-title">
  <h1 id="g02-title">{t('g02.title')}</h1>
  <!-- 規約が変わった時の変更点（規約の前付けの要約。第12章 4.3 の3。ui の段1設計 決め59、段2設計 項16） -->
  {#if changed && terms?.summary}
    <div class="card" use:announce data-testid="g02-changes">
      <h2>{t('g02.changes')}</h2>
      <p class="changes">{terms.summary}</p>
    </div>
  {/if}
  <ul class="summary">
    {#each [1, 2, 3, 4, 5] as i (i)}
      <li>{t(`g02.summary_${i}`)}</li>
    {/each}
  </ul>
  <p class="note">
    {t('g02.version', { version: terms?.version ?? '-' })}
    {sep()}
    {t('g02.effective', {
      date: formatDate(store.lang, terms?.effective_date, { dateOnly: true }),
    })}
  </p>
  <div class="full" role="region" tabindex="0" aria-label={t('g02.full_text')}>
    {#if terms?.text}
      <pre data-testid="g02-terms">{terms.text}</pre>
    {:else}
      <p class="note">{t('g02.no_text')}</p>
    {/if}
  </div>
  <p class="note">{t('g02.decline_note')}</p>
  <div class="row">
    <Button variant="primary" testid="g02-agree" {busy} onclick={() => decide(true)}>{t('g02.agree')}</Button>
    <Button {busy} onclick={() => decide(false)}>{t('g02.decline')}</Button>
    {#if !changed}<Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>{/if}
  </div>
</section>

<style>
  .changes {
    white-space: pre-wrap;
  }
  .summary {
    padding-left: var(--sp-6);
  }
  .full {
    max-height: 320px;
    overflow: auto;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-3);
    background: var(--c-surface);
    margin-bottom: var(--sp-3);
  }
  pre {
    white-space: pre-wrap;
    font: inherit;
    margin: 0;
  }
</style>
