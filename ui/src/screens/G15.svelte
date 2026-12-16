<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-15 転載（事件の一覧）（第10章 3.5、第6章 6・8、第7章 6.2）。転載サイトごと・状況ごと。商業的な利用は上。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { READ_ONLY_STATES } from '$lib/router.svelte';
  import { sep, t } from '$lib/t.svelte';
  import { formatDate } from '$lib/format';
  import { maskUrl } from '$lib/privacy';
  import type { T } from '$lib/bindings';
  type DomainSummary = T.core_case.cases.DomainSummary;
  type StatusKind = T.core_case.model.StatusKind;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import StageMark from '$components/StageMark.svelte';
  import StageLegend from '$components/StageLegend.svelte';
  let { router }: ScreenProps = $props();
  const readOnly = $derived(READ_ONLY_STATES.includes(store.appState));
  let domains = $state<DomainSummary[]>([]);
  let includeWithdrawn = $state(false);
  let status = $state<string>('all');
  const KINDS: StatusKind[] = [
    'registered',
    'filed',
    'response',
    'removed',
    'reposted',
    'checked',
    'timestamped',
    'withdrawn',
  ];

  async function load() {
    domains = await commands.list_cases(includeWithdrawn);
  }
  onMount(load);
  const shown = $derived(
    [...domains]
      .sort((a, b) => Number(b.priority) - Number(a.priority) || b.count - a.count)
      .map((d) => ({ ...d, cases: d.cases.filter((c) => status === 'all' || c.latest_kind === status) }))
      .filter((d) => d.cases.length > 0),
  );
</script>

<section aria-labelledby="g15-title">
  <div class="row">
    <h1 id="g15-title" class="grow">{t('g15.title')}</h1>
    <Button variant="primary" disabled={readOnly} onclick={() => router.go('G14')}>{t('g15.register')}</Button
    >
  </div>
  <div class="row">
    <Choice
      kind="radio"
      name="status"
      legend={t('g15.filter')}
      options={[
        { value: 'all', label: t('g15.all') },
        ...KINDS.map((k) => ({ value: k, label: t(`status.${k}`) })),
      ]}
      bind:value={status}
    />
    <Choice
      kind="switch"
      name="withdrawn"
      legend={t('g15.include_withdrawn')}
      bind:value={includeWithdrawn}
      onchange={load}
    />
  </div>
  <StageLegend family="status" />
  {#if domains.length === 0}
    <p class="note">{t('g15.empty')}</p>
  {/if}
  {#each shown as d (d.host)}
    <div class="card">
      <h2>
        {d.host} <span class="note">{t('g07.case_count', { n: d.count })}</span>
        {#if d.priority}<span class="badge">{t('status.priority')}</span>{/if}
        {#if d.unconfirmed}<span class="note">{sep()}{t('g15.unconfirmed_registration')}</span>{/if}
      </h2>
      <p class="note">
        <!-- 束の最初の登録日は中心が求めた値（第6章 8。決め126） -->
        {t('g15.first_registered', {
          date: formatDate(store.lang, d.first_registered, { dateOnly: true }) || '—',
        })}{sep()}{t('g15.last_checked', { date: formatDate(store.lang, d.last_checked) || '—' })}
      </p>
      <ul>
        {#each d.cases as c (c.case_id)}
          <li>
            <button class="case" onclick={() => router.go('G16', { case: c.case_id })}>
              <span class="kind"
                ><StageMark family="status" stage={c.latest_kind} /> {t(`status.${c.latest_kind}`)}</span
              >
              <span class="url" lang="en">{maskUrl(c.url)}</span>
              <span class="note"
                >{formatDate(store.lang, c.registered_at, { dateOnly: true })}{c.timestamp_pending
                  ? ` ${sep()} ${t('g15.timestamp_pending')}`
                  : ''}{c.priority ? ` ${sep()} ${t('status.priority')}` : ''}</span
              >
            </button>
          </li>
        {/each}
      </ul>
      <p class="note">{t('g15.means_hint')}</p>
    </div>
  {/each}
  <!-- 共同での対応の考え方（R-7-5-2、第7章 6.2。G-17 と同じ文。ui の決め232） -->
  <p class="note" data-testid="g15-joint">{t('common.joint_action')}</p>
</section>

<style>
  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .case {
    display: grid;
    grid-template-columns: 140px 1fr auto;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--target);
    background: none;
    border: 0;
    border-bottom: 1px solid var(--c-border);
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    align-items: center;
  }
  .url {
    word-break: break-all;
  }
  .kind {
    font-weight: 700;
  }
  .badge {
    background: var(--c-warn);
    color: var(--c-on-warn);
    border-radius: 999px;
    padding: 0 var(--sp-2);
    font-size: var(--fs-note);
  }
</style>
