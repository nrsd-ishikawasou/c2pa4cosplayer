<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-14 転載の登録（第10章 3.3・3.5、第6章 2・3.2・4、第12章 6）。URL、転載画像、画面の画像、ページの記録、証拠の入力欄、照合。
  import { onMount } from 'svelte';
  import { api, AppError } from '$lib/api';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import type { CaseInput, CommercialKind, Hint, MatchResult, TsaAccount } from '$lib/types';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const openedAt = new Date().toISOString();
  let url = $state('');
  let hint = $state<Hint | null>(null);
  let imageKind = $state<string>('file');
  let imageFile = $state((router.params.image as string | undefined) ?? '');
  let imageUrl = $state('');
  let screenshots = $state<string[]>([]);
  let wacz = $state('');
  let capture = $state(true);
  let askCapture = $state(false);
  let tsa = $state<string>('free');
  let accounts = $state<TsaAccount[]>([]);
  let match = $state<MatchResult | null>(null);
  let notes = $state({
    account: '',
    posted_at_shown: '',
    counts: '',
    commercial: [] as string[],
    other_posts: '',
    free_text: '',
  });
  let open = $state(false);
  let failure = $state<string | null>(null);
  let busy = $state(false);

  onMount(async () => {
    accounts = await api.tsaAccounts().catch(() => []);
    if (imageFile) await doMatch();
  });
  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G14') && d.paths[0]) {
      store.dropped = null;
      if (!imageFile) {
        imageFile = d.paths[0];
        doMatch();
      } else screenshots = [...screenshots, ...d.paths];
    }
  });
  async function onUrl() {
    hint = url ? await api.normalizeUrl(url).catch(() => null) : null;
  }
  async function pickImage() {
    const f = await api.pickFiles(['jpg', 'jpeg', 'png', 'webp']);
    if (f[0]) {
      imageFile = f[0];
      await doMatch();
    }
  }
  async function doMatch() {
    match = imageFile ? await api.matchImage(imageFile).catch(() => null) : null;
  }
  async function pickShots() {
    const f = await api.pickFiles(['png', 'jpg', 'jpeg']);
    screenshots = [...screenshots, ...f];
  }
  async function pickWacz() {
    const f = await api.pickFiles(['wacz']);
    if (f[0]) {
      try {
        await api.importCapture(f[0]);
        wacz = f[0];
      } catch (e) {
        failure = e instanceof AppError ? e.number : 'CAS-000';
      }
    }
  }
  const evidenceThin = $derived(!imageFile && !imageUrl && screenshots.length === 0);
  function register() {
    if (
      capture &&
      !store.setting<boolean>('cases.capture_confirmed') &&
      !sessionStorage.getItem('capture_confirmed')
    ) {
      askCapture = true;
      return;
    }
    submit();
  }
  async function submit() {
    failure = null;
    busy = true;
    try {
      const input: CaseInput = {
        url,
        image:
          imageKind === 'file'
            ? imageFile
              ? { file: imageFile }
              : null
            : imageUrl
              ? { url: imageUrl }
              : null,
        screenshots,
        wacz: wacz || null,
        capture_page: capture,
        notes: {
          account: notes.account || null,
          posted_at_shown: notes.posted_at_shown || null,
          counts: notes.counts || null,
          commercial: notes.commercial as CommercialKind[],
          other_posts: notes.other_posts
            .split('\n')
            .map((s) => s.trim())
            .filter(Boolean),
          free_text: notes.free_text || null,
        },
        tsa: tsa === 'free' ? 'free' : { paid: tsa },
        screen_opened_at: openedAt,
      };
      store.busy = 'register';
      const r = await api.registerCase(input);
      router.replace('G16', { case: r.case.case_id, pending: r.timestamp_pending });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'CAS-000';
    } finally {
      store.busy = null;
      busy = false;
    }
  }
</script>

<section aria-labelledby="g14-title">
  <h1 id="g14-title">{t('g14.title')}</h1>
  <p class="note">{t('g13.probability')}</p>
  <Field id="url" type="url" label={t('g14.url')} required bind:value={url} onblur={onUrl} />
  {#if hint}
    <p class="note" role="status">
      {hint.platform ? t('g14.platform', { platform: hint.platform }) : t('g14.platform_unknown')}
      {#if hint.same_domain}・{t('g14.same_domain', { n: hint.same_domain })}{/if}
      {#if hint.mixed_script}・<span class="warn">{t('g14.mixed_script', { host: hint.host_unicode })}</span
        >{/if}
    </p>
  {/if}
  <div class="grid">
    <div class="card">
      <h2>{t('g14.image')}</h2>
      <Choice
        kind="radio"
        name="imgkind"
        legend={t('g14.image_kind')}
        options={[
          { value: 'file', label: t('g14.image_file') },
          { value: 'url', label: t('g14.image_url') },
        ]}
        bind:value={imageKind}
      />
      {#if imageKind === 'file'}
        <div class="row">
          <Button onclick={pickImage}>{t('common.choose_file')}</Button><span class="note">{imageFile}</span>
        </div>
      {:else}
        <Field id="imgurl" type="url" label={t('g14.image_url')} bind:value={imageUrl} />
      {/if}
      {#if match}
        <p><strong>{t(`match_level.${match.level}`)}</strong></p>
        <ul>
          {#each match.work_refs as r (r.work_id)}<li lang="en">
              {r.work_id}{r.pdq_distance != null ? ` ・ ${t('g14.pdq_distance', { d: r.pdq_distance })}` : ''}
            </li>{/each}
        </ul>
      {/if}
    </div>
    <div class="card">
      <h2>
        {t('g14.screenshots')}
        {#if hint?.platform}<span class="note">({t('g14.screenshots_required_login')})</span>{/if}
      </h2>
      <p class="note">{t('g14.screenshots_howto')}</p>
      <Button onclick={pickShots}>{t('common.choose_file')}</Button>
      <ul>
        {#each screenshots as s (s)}<li class="note">{s}</li>{/each}
      </ul>
      <h2>{t('g14.capture')}</h2>
      <Choice kind="switch" name="capture" legend={t('g14.capture_switch')} bind:value={capture} />
      <p class="note">{t('g14.capture_ip')} {t('g14.capture_vpn')} {t('g14.capture_only_page')}</p>
      <div class="row">
        <Button onclick={pickWacz}>{t('g14.wacz')}</Button><span class="note">{wacz}</span>
      </div>
      <Choice
        kind="radio"
        name="tsa"
        legend={t('g14.tsa')}
        options={[
          { value: 'free', label: t('g14.tsa_free') },
          ...accounts.map((a) => ({ value: a.id, label: a.name })),
        ]}
        bind:value={tsa}
      />
    </div>
  </div>
  <details bind:open>
    <summary>{t('g14.notes')} <span class="note">{t('g14.notes_hint')}</span></summary>
    <Field id="n-account" label={t('g14.n_account')} bind:value={notes.account} />
    <Field id="n-posted" label={t('g14.n_posted')} bind:value={notes.posted_at_shown} />
    <Field id="n-counts" label={t('g14.n_counts')} bind:value={notes.counts} />
    <Choice
      kind="checkbox"
      name="commercial"
      legend={t('g14.n_commercial')}
      options={['paid_distribution', 'advertising', 'merchandise', 'ai_training'].map((c) => ({
        value: c,
        label: t(`commercial.${c}`),
      }))}
      bind:value={notes.commercial}
    />
    <Field id="n-other" label={t('g14.n_other_posts')} multiline bind:value={notes.other_posts} />
    <Field id="n-free" label={t('g14.n_free')} multiline bind:value={notes.free_text} />
  </details>
  <p class="note">{t('g14.save_warning')}</p>
  {#if failure}<ErrorView number={failure} />{/if}
  <div class="row">
    {#if evidenceThin}<span class="note">{t('g14.thin_evidence')}</span>{/if}
    <Button variant="primary" {busy} disabled={!url} onclick={register}>{t('g14.register')}</Button>
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  </div>
  <ConfirmDialog
    open={askCapture}
    title={t('dialog.first_capture.title')}
    body={t('dialog.first_capture.body')}
    cancelLabel={t('dialog.first_capture.skip')}
    actions={[{ value: 'capture', label: t('dialog.first_capture.capture') }]}
    onchoose={(v) => {
      askCapture = false;
      sessionStorage.setItem('capture_confirmed', '1');
      if (v !== 'capture') capture = false;
      submit();
    }}
  />
</section>

<style>
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-4);
    margin-bottom: var(--sp-3);
  }
  .warn {
    color: var(--c-warn);
  }
  details {
    margin-bottom: var(--sp-3);
  }
  summary {
    min-height: var(--target);
    display: flex;
    align-items: center;
    cursor: pointer;
    font-weight: 700;
  }
</style>
