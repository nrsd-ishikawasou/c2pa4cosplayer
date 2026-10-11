<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-16 事件の詳細（第10章 3.3・3.5、第6章 3〜7、第7章 6.3、第12章 6）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { READ_ONLY_STATES } from '$lib/router.svelte';
  import { t } from '$lib/t.svelte';
  import { formatBytes, formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type CaseDetail = T.app_client.commands.cases.CaseDetail;
  type StatusInput = T.app_client.commands.cases.StatusInput;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const caseId = $derived(router.params.case as string);
  const readOnly = $derived(READ_ONLY_STATES.includes(store.appState));
  let d = $state<CaseDetail | null>(null);
  let failure = $state<string | null>(null);
  let askWithdraw = $state(false);
  let withdrawReason = $state<string>('mistaken');
  let statusKind = $state<string>('response');
  let statusResult = $state('');
  let statusMemo = $state('');
  let done = $state('');

  async function load() {
    try {
      d = await commands.case_detail(caseId);
    } catch (e) {
      // 読めない事件は失敗を出す（「読み込んでいます」のままにしない。L4 で露見）
      failure = e instanceof AppError ? e.number : 'CAS-000';
    }
  }
  onMount(load);
  function daysLeft(due: string): number {
    return Math.ceil((new Date(due).getTime() - Date.now()) / 86400000);
  }
  async function checkNow() {
    failure = null;
    try {
      await commands.check_now(caseId);
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'CAS-000';
    }
  }
  async function exportBundle() {
    const dir = await commands.pick_folder();
    if (!dir) return;
    const p = await commands.export_bundle(caseId, dir, {}, true);
    done = t('g16.bundle_done', { path: p });
  }
  async function exportIcs() {
    const dir = await commands.pick_folder();
    if (!dir) return;
    const p = await commands.export_ics(caseId, dir);
    done = t('g16.ics_done', { path: p });
  }
  async function withdraw(v: string | null) {
    if (v === 'export') {
      await exportBundle();
      return;
    }
    askWithdraw = false;
    if (v === 'withdraw') {
      await commands.withdraw_case(caseId, withdrawReason as 'mistaken' | 'already_licensed' | 'other');
      router.replace('G15');
    }
  }
  async function recordStatus() {
    const input: StatusInput = {
      kind: statusKind as StatusInput['kind'],
      responded_at: new Date().toISOString(),
      result: statusResult || null,
      memo: statusMemo || null,
    };
    await commands.record_status(caseId, input);
    statusResult = '';
    statusMemo = '';
    await load();
  }
  const whois = $derived(
    (d?.view.case.whois ?? null) as { ip_rdap?: { country?: string; org?: string }[]; icp?: string } | null,
  );
</script>

<section aria-labelledby="g16-title">
  {#if d}
    {@const c = d.view.case}
    <div class="top row">
      <h1 id="g16-title" class="grow">
        {t('g16.title')} <span class="note" lang="en" data-testid="g16-case-id">{c.case_id}</span>
      </h1>
      <span class="kind">{t(`status.${d.view.latest_kind}`)}</span>
      {#if (c.user_notes?.commercial ?? []).some((k) => k !== 'none_or_unknown')}<span class="badge"
          >{t('status.priority')}</span
        >{/if}
    </div>
    <p lang="en">{c.host} ・ {c.url}</p>
    {#if d.view.chain_broken}<p class="warn">{t('notice.chain_broken.text')}</p>{/if}
    {#if d.view.timestamp_pending}<p class="note">{t('g15.timestamp_pending')}</p>{/if}
    <div class="grid">
      <div class="card">
        <h2>{t('g16.evidence')} <span class="note">{formatBytes(store.lang, d.evidence_size)}</span></h2>
        <ul>
          {#each c.evidence as e (e.sha256)}
            <li>
              {t(`evidence.${e.kind}`)} ・ {e.original_name}
              <span class="note"
                >{formatBytes(store.lang, e.size)}{e.truncated ? ` ・ ${t('g16.truncated')}` : ''}</span
              >
            </li>
          {/each}
        </ul>
        <p class="note">
          {t('g16.fetch_outcome')}：{t(`fetch_outcome.${c.fetch_outcome}`)}{c.page_capture_declined
            ? ` ・ ${t('g16.capture_declined')}`
            : ''}
        </p>
      </div>
      <div class="card">
        <h2>{t('g16.match')}</h2>
        <p><strong>{t(`match_level.${c.match_level}`)}</strong></p>
        <ul>
          {#each c.work_refs as r (r.work_id)}<li lang="en">
              {r.work_id} ・ {t(`match_level.${r.level}`)}
            </li>{/each}
        </ul>
        {#if c.rights_ref}<p class="note">{t('g16.scope', { scope: c.rights_ref.scope_id })}</p>{/if}
        {#if c.violations?.length}<p>{t('g16.violations', { n: c.violations.length })}</p>{/if}
        <h2>{t('g16.who_where')}</h2>
        {#if whois}
          <ul>
            {#each whois.ip_rdap ?? [] as ip, i (i)}<li>{ip.country ?? '—'} ・ {ip.org ?? '—'}</li>{/each}
            {#if whois.icp}<li>ICP {whois.icp}</li>{/if}
          </ul>
        {:else}
          <p class="note">{t('g16.whois_none')}</p>
        {/if}
      </div>
    </div>
    <div class="card">
      <h2>{t('g16.deadlines')}</h2>
      {#if d.deadlines.length === 0}<p class="note">{t('g16.no_deadline')}</p>{/if}
      <ul>
        {#each d.deadlines as dl (dl.id)}
          {@const left = daysLeft(dl.due)}
          <li>
            {dl.text[store.lang]} ・ {formatDate(store.lang, dl.due, { dateOnly: true })} ・
            <strong class:warn={left <= 3}
              >{left >= 0 ? t('g16.days_left', { n: left }) : t('g16.overdue')}</strong
            > <span class="note">({dl.basis})</span>
          </li>
        {/each}
      </ul>
      <Button onclick={exportIcs}>{t('g16.ics')}</Button>
    </div>
    <div class="card">
      <h2>{t('g16.history')}</h2>
      <ol>
        {#each d.view.status as s (s.seq)}
          <li>
            {formatDate(store.lang, s.row.at, { withOffset: true })} ・ {t(`status.${s.row.kind}`)}{s.row
              .filing
              ? ` ・ ${s.row.filing.venue}`
              : ''}{s.row.response ? ` ・ ${s.row.response.result}` : ''}{s.row.memo
              ? ` ・ ${s.row.memo}`
              : ''}
          </li>
        {/each}
      </ol>
      <h3>{t('g16.record_status')}</h3>
      <Choice
        kind="radio"
        name="skind"
        legend={t('g16.status_kind')}
        options={[
          { value: 'response', label: t('status.response') },
          { value: 'removed', label: t('status.removed') },
          { value: 'reposted', label: t('status.reposted') },
        ]}
        bind:value={statusKind}
      />
      <Field id="sresult" label={t('g16.status_result')} bind:value={statusResult} />
      <Field id="smemo" label={t('g16.status_memo')} bind:value={statusMemo} />
      <Button disabled={readOnly} onclick={recordStatus}>{t('common.save')}</Button>
    </div>
    {#if failure}<ErrorView number={failure} />{/if}
    {#if done}<p role="status">{done}</p>{/if}
    <div class="row">
      <Button disabled={readOnly || d.view.withdrawn} onclick={checkNow}>{t('g16.check_now')}</Button>
      <Button
        variant="primary"
        disabled={readOnly || d.view.withdrawn}
        onclick={() => router.go('G17', { case: caseId })}>{t('g16.act')}</Button
      >
      <Button onclick={exportBundle}>{t('g16.export_bundle')}</Button>
      <Button variant="danger" disabled={readOnly || d.view.withdrawn} onclick={() => (askWithdraw = true)}
        >{t('g16.withdraw')}</Button
      >
      <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
    </div>
    <p class="note disclaimer">{t('legal.disclaimer')}</p>
    <ConfirmDialog
      open={askWithdraw}
      title={t('dialog.withdraw.title')}
      body={t('dialog.withdraw.body')}
      actions={[
        { value: 'export', label: t('g16.export_bundle'), kind: 'secondary' },
        { value: 'withdraw', label: t('dialog.withdraw.withdraw'), kind: 'danger' },
      ]}
      onchoose={withdraw}
    >
      <Choice
        kind="radio"
        name="wreason"
        legend={t('dialog.withdraw.reason')}
        options={[
          { value: 'mistaken', label: t('withdraw.mistaken') },
          { value: 'already_licensed', label: t('withdraw.already_licensed') },
          { value: 'other', label: t('withdraw.other') },
        ]}
        bind:value={withdrawReason}
      />
    </ConfirmDialog>
  {:else if failure}
    <ErrorView number={failure} />
  {:else}
    <p aria-live="polite">{t('common.loading')}</p>
  {/if}
</section>

<style>
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-4);
    margin-bottom: var(--sp-4);
  }
  .kind {
    font-weight: 700;
  }
  .badge {
    background: var(--c-warn);
    color: #000;
    border-radius: 999px;
    padding: 0 var(--sp-2);
  }
  .warn {
    color: var(--c-warn);
  }
  .disclaimer {
    margin-top: var(--sp-6);
    border-top: 1px solid var(--c-border);
    padding-top: var(--sp-2);
  }
</style>
