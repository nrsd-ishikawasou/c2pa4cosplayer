<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-17 対処の案内（第10章 3.5、第7章 3・6.1・7、第12章 3.2・6）。立場 → 窓口 → 確かめ → ひな形 → 申立て済み。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type DraftView = T.app_client.commands.guidance.DraftView;
  type GuidanceOptions = T.app_client.commands.guidance.GuidanceOptions;
  type References = T.app_client.commands.guidance.References;
  type Standing = T.core_case.model.Standing;
  type Venue = T.core_guidance.venues.Venue;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const caseId = $derived((router.params.case as string | undefined) ?? null);
  let options = $state<GuidanceOptions | null>(null);
  let standing = $state<string>('');
  let venueId = $state('');
  let consentPersonal = $state(false);
  let consentResponsibility = $state(false);
  let view = $state<DraftView | null>(null);
  let fields = $state<Record<string, string>>({});
  let refs = $state<References | null>(null);
  let failure = $state<string | null>(null);
  let copied = $state(false);
  let filed = $state(false);
  let weakMatch = $state(false);

  onMount(async () => {
    options = await commands.guidance_options(caseId);
    if (caseId) {
      const d = await commands.case_detail(caseId).catch(() => null);
      weakMatch =
        d?.view.case.match_level === 'unconfirmed' || d?.view.case.match_level === 'other_owner' || false;
    }
    refs = await commands.references(null).catch(() => null);
  });
  const venue = $derived(options?.venues.find((v) => v.id === venueId) ?? null);
  const venues = $derived.by(() => {
    if (!options) return [] as Venue[];
    const notice = standing === 'subject' ? 'portrait' : 'copyright';
    const list = options.venues.filter((v) => v.notice === notice || standing === '');
    return [...list].sort((a, b) => Number(b.jp_article22) - Number(a.jp_article22));
  });
  async function draft() {
    failure = null;
    view = null;
    try {
      view = await commands.guidance_draft({
        case_id: caseId,
        venue_id: venueId,
        standing: standing as Standing,
        user_fields: fields,
        consented: consentPersonal && consentResponsibility,
      });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'CAS-000';
    }
  }
  async function copy() {
    if (view?.draft) {
      await navigator.clipboard.writeText(view.draft.text);
      copied = true;
    }
  }
  async function openVenue() {
    if (!venue) return;
    if (typeof venue.method === 'object' && 'web_form' in venue.method)
      await commands.open_url(venue.method.web_form ?? '');
    else if (typeof venue.method === 'object' && 'email' in venue.method)
      await commands.open_mailto(venue.method.email, '', view?.draft?.text ?? '');
  }
  async function recordFiled() {
    if (!caseId || !venue) return;
    const method = typeof venue.method === 'object' && 'email' in venue.method ? 'email' : 'form';
    await commands.record_filing({
      case_id: caseId,
      venue: venue.id,
      method,
      sent_at: new Date().toISOString(),
      receipt_no: null,
      standing: standing as Standing,
      filing_copy: view?.draft?.redacted_copy ?? null,
    });
    filed = true;
  }
</script>

<section aria-labelledby="g17-title">
  <h1 id="g17-title">{t('g17.title')}</h1>
  {#if weakMatch}<p class="warn" role="alert">{t('g17.weak_match_warning')}</p>{/if}
  {#if options}
    <Choice
      kind="radio"
      name="standing"
      legend={t('g17.standing')}
      options={options.standing_choices.map((s) => ({
        value: s,
        label: t(`standing.${s}`),
        help: t(`standing.${s}_help`),
      }))}
      bind:value={standing}
      onchange={() => {
        venueId = '';
        view = null;
      }}
    />
    {#if standing}
      <div class="card">
        <h2>{t('g17.venues')}</h2>
        <p class="note">{t('g17.venues_help')}</p>
        <Choice
          kind="radio"
          name="venue"
          legend={t('g17.venue')}
          options={venues.map((v) => ({
            value: v.id,
            label: `${v.name[store.lang]}${v.jp_article22 ? ` ・ ${t('g17.jp_article22')}` : ''}`,
            help: t(`venue_kind.${v.kind}`),
          }))}
          bind:value={venueId}
          onchange={() => (view = null)}
        />
        {#if venue}
          <p class="note">
            {t('g17.method')}：{typeof venue.method === 'string'
              ? t(`method.${venue.method}`)
              : 'web_form' in venue.method
                ? venue.method.web_form
                : venue.method.email}
          </p>
          {#if venue.note}<p class="note">{venue.note}</p>{/if}
          {#each venue.sources as s (s)}<Button variant="link" onclick={() => commands.open_url(s)}
              >{t('g17.source')}</Button
            >{/each}
        {/if}
      </div>
      {#if options.operator_steps.length}
        <div class="card">
          <h2>{t('g17.operator')}</h2>
          <ol>
            {#each options.operator_steps as s, i (i)}
              <li>
                {typeof s === 'string'
                  ? t('g17.operator_give_up')
                  : 'show_whois' in s
                    ? t('g17.operator_whois', {
                        countries: s.show_whois!.countries.join(', '),
                        contacts: s.show_whois!.abuse_contacts.join(', '),
                      })
                    : 'cdn' in s
                      ? t('g17.operator_cdn', { n: s.cdn!.venues.length })
                      : t('g17.operator_icp', { number: s.icp!.number })}
              </li>
            {/each}
          </ol>
        </div>
      {/if}
    {/if}
    {#if venue}
      <div class="card">
        <h2>{t('g17.confirm')}</h2>
        <label class="chk"
          ><input type="checkbox" bind:checked={consentPersonal} /> {t('g17.consent_personal')}</label
        >
        <label class="chk"
          ><input type="checkbox" bind:checked={consentResponsibility} />
          {t('g17.consent_responsibility')}</label
        >
        <p class="note">{t('g17.counter_notice')}</p>
        <Button variant="primary" disabled={!consentPersonal || !consentResponsibility} onclick={draft}
          >{t('g17.show_draft')}</Button
        >
      </div>
    {/if}
    {#if failure}<ErrorView number={failure} />{/if}
    {#if view}
      <div class="card">
        {#each view.consent_texts as c (c)}<p class="note">{c}</p>{/each}
        {#if view.draft}
          <h2>{t('g17.draft')}</h2>
          <p class="note">{t('g17.fields_not_saved')}</p>
          {#each view.draft.user_fields as f (f.name)}
            <Field
              id={`uf-${f.name}`}
              label={f.name}
              required={f.required}
              bind:value={fields[f.name]}
              onblur={draft}
            />
          {/each}
          <pre lang={view.draft.lang}>{view.draft.text}</pre>
          {#if view.draft.translation}<details>
              <summary>{t('g17.translation')}</summary>
              <pre>{view.draft.translation}</pre>
            </details>{/if}
          <h3>{t('g17.attachments')}</h3>
          <ul>
            {#each view.draft.attachments as a (a)}<li>{a}</li>{/each}
          </ul>
          <div class="row">
            <Button onclick={copy}>{t('common.copy')}</Button>{#if copied}<span aria-live="polite"
                >{t('common.copied')}</span
              >{/if}
            <Button onclick={openVenue}>{t('g17.open_venue')}</Button>
            {#if caseId}<Button variant="primary" disabled={filed} onclick={recordFiled}
                >{t('g17.record_filed')}</Button
              >{/if}
            {#if filed}<span role="status">{t('g17.filed')}</span>
              <Button variant="link" onclick={() => router.replace('G16', { case: caseId })}
                >{t('g16.title')}</Button
              >{/if}
          </div>
        {/if}
      </div>
    {/if}
    {#if refs}
      <div class="card">
        <h2>{t('g17.laws')}</h2>
        <ul>
          {#each refs.laws as l (l.L)}
            <li>
              {l.country} ・ {l.summary[store.lang]}
              <Button variant="link" onclick={() => commands.open_url(l.url)}>{t('g17.source')}</Button>
            </li>
          {/each}
        </ul>
        <h2>{t('g17.further')}</h2>
        <p class="warn">{t('g17.real_name_warning')}</p>
        <ul>
          {#each refs.further_steps as f (f.id)}<li>{f.country} ・ {t(f.summary_key)}</li>{/each}
        </ul>
      </div>
    {/if}
  {/if}
  <p class="note disclaimer">{t('legal.disclaimer')}</p>
  <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
</section>

<style>
  .chk {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--target);
  }
  .chk input {
    width: 24px;
    height: 24px;
  }
  .warn {
    color: var(--c-warn);
  }
  pre {
    white-space: pre-wrap;
    font: inherit;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-3);
  }
  .disclaimer {
    margin-top: var(--sp-6);
    border-top: 1px solid var(--c-border);
    padding-top: var(--sp-2);
  }
</style>
