<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-22 ヘルプと指摘（第10章 3.5・6.3・9、DD-10-6）。画面ごとのヘルプ、照合の手順、指摘の文面（自分の電子メールで送る）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { hasKey } from '$lib/i18n';
  import { ABBREVIATIONS } from '$lib/abbreviations';
  import { store } from '$lib/store.svelte';
  import type { T } from '$lib/bindings';
  type CrashReportView = T.app_client.commands.notices.CrashReportView;
  type Feedback = T.app_client.commands.notices.Feedback;
  type References = T.app_client.commands.guidance.References;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const from = $derived((router.params.from as string | undefined) ?? 'G07');
  let helpKey = $state('');
  let kind = $state<string>('bug');
  let body = $state('');
  let attach = $state(true);
  let fb = $state<Feedback | null>(null);
  let copied = $state(false);
  let crash = $state<CrashReportView | null>(null);
  // 各国法の参照先（R-7-3-1。事件の無い時も読める。G-17 と同じ並び。ui の決め230）
  let refs = $state<References | null>(null);

  onMount(async () => {
    helpKey = await commands.help(from);
    const id = router.params.crash as string | undefined;
    if (id) crash = (await commands.crash_reports()).find((c) => c.id === id) ?? null;
    refs = await commands.references(null).catch(() => null);
  });
  async function compose() {
    fb = await commands.compose_feedback(kind, body, attach);
  }
  async function openMail() {
    if (fb) await commands.open_mailto(fb.to, fb.subject, fb.body);
  }
  async function copy() {
    if (fb) {
      await navigator.clipboard.writeText(`${fb.to}\n${fb.subject}\n\n${fb.body}`);
      copied = true;
    }
  }
</script>

<section aria-labelledby="g22-title">
  <h1 id="g22-title">{t('g22.title')}</h1>
  <div class="card">
    <h2>{hasKey(store.lang, `${helpKey}.title`) ? t(`${helpKey}.title`) : t('g22.help')}</h2>
    <p>{hasKey(store.lang, `${helpKey}.body`) ? t(`${helpKey}.body`) : t('g22.no_help')}</p>
  </div>
  <div class="card">
    <h2>{t('g22.verify_howto')}</h2>
    <ol>
      {#each [1, 2, 3, 4] as i (i)}<li>{t(`g22.verify_step_${i}`)}</li>{/each}
    </ol>
    <p class="note">{t('common.pre_app_photos')}</p>
    {#if refs && refs.laws.length}
      <!-- 各国法の参照先（R-7-3-1。事件の無い時も読める。G-17 と同じ並び。ui の決め230） -->
      <div data-testid="g22-laws">
        <h3>{t('g22.laws')}</h3>
        <ul>
          <!-- 番号（L）は国・領域で重なる（L-32 等）ので、並びの番号を鍵にする -->
          {#each refs.laws as l, i (i)}
            <li>
              {l.country}
              {sep()}
              {l.summary[store.lang]}
              <Button variant="link" onclick={() => commands.open_url(l.url)}>{t('g22.source')}</Button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
    <h3>{t('g22.glossary')}</h3>
    <dl>
      {#each ['identifier', 'notice_code', 'scope', 'enclosure', 'case', 'repost', 'c2pa_signature', 'manifest', 'timestamp', 'original'] as term (term)}
        <dt>{t(`glossary.${term}.term`)}</dt>
        <dd>{t(`glossary.${term}.def`)}</dd>
      {/each}
    </dl>
    <!-- 略語の展開と意味（第10章 2.7「言葉の平易さ」、WCAG 3.1.4 の G62。ui の決め201） -->
    <h3>{t('g22.abbreviations')}</h3>
    <dl data-testid="g22-abbreviations">
      {#each ABBREVIATIONS as a (a)}
        <dt>{a}</dt>
        <dd>{t(`abbr.${a.toLowerCase()}`)}</dd>
      {/each}
    </dl>
  </div>
  {#if crash}
    <div class="card">
      <h2>{t('g22.crash')}</h2>
      <p class="note">
        {crash.app_version}
        {sep()}
        {crash.os}
        {sep()}
        {crash.error_number ?? '—'}
        {sep()}
        {crash.last_operation}
      </p>
      <p class="note path">{crash.dir}</p>
    </div>
  {/if}
  <div class="card">
    <h2>{t('g22.feedback')}</h2>
    <Choice
      kind="radio"
      name="kind"
      legend={t('g22.kind')}
      options={['bug', 'confusing', 'reference_error', 'other'].map((k) => ({
        value: k,
        label: t(`feedback_kind.${k}`),
      }))}
      bind:value={kind}
    />
    <Field id="fb-body" label={t('g22.body')} multiline rows={6} bind:value={body} />
    <Choice kind="switch" name="attach" legend={t('g22.attach')} bind:value={attach} />
    <p class="note">{t('g22.attach_help')}</p>
    <!-- 文面ができた後は「電子メールのソフトで開く」が主（第10章 2.6。ui の決め93） -->
    <Button variant={fb ? 'secondary' : 'primary'} disabled={!body} onclick={compose}
      >{t('g22.compose')}</Button
    >
    {#if fb}
      <p class="note">
        {t(fb.privacy_key)}
        <Button variant="link" onclick={() => router.go('G23', { show: 'terms' })}>{t('g23.terms')}</Button>
      </p>
      <pre>{fb.subject}\n\n{fb.body}</pre>
      <div class="row">
        {#if fb.mailto}<Button variant="primary" onclick={openMail}>{t('g22.open_mail')}</Button>{:else}<span
            class="note">{t('g22.too_long')}</span
          >{/if}
        <Button onclick={copy}>{t('g22.copy_all')}</Button>{#if copied}<span use:announce
            >{t('common.copied')}</span
          >{/if}
      </div>
      <p class="note">{t('g22.reply_note')}</p>
    {/if}
  </div>
  <Button variant="link" onclick={() => router.back()}>{t('common.close')}</Button>
</section>

<style>
  pre {
    white-space: pre-wrap;
    font: inherit;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-3);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--sp-1) var(--sp-3);
  }
  dd {
    margin: 0;
  }
</style>
