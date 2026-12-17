<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-17 対処の案内（第10章 3.5、第7章 3・6.1・7、第12章 3.2・6）。立場 → 窓口 → 確認の文とチェック → ひな形 → 申立て済み。
  // 窓口の絞りと並べ方、確認の文、警告・添える物・欄の見出しの鍵は core-guidance が決める（段1設計 決め22〜24）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError, argText } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { colon, langAttr, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { asLang, LANG_ATTR } from '$lib/i18n';
  import { formatDate, formatList } from '$lib/format';
  import { maskIn } from '$lib/privacy';
  import type { T } from '$lib/bindings';
  type DraftView = T.app_client.commands.guidance.DraftView;
  type GuidanceOptions = T.app_client.commands.guidance.GuidanceOptions;
  type References = T.app_client.commands.guidance.References;
  type Standing = T.core_case.model.Standing;
  type Warning = T.core_guidance.drafter.Warning;
  type DraftField = T.core_guidance.drafter.Field;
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
  let consentConfirm = $state(false);
  let consentView = $state<DraftView | null>(null);
  let view = $state<DraftView | null>(null);
  let fields = $state<Record<string, string>>({});
  let refs = $state<References | null>(null);
  let failure = $state<string | null>(null);
  let failureDetail = $state<string | null>(null);
  let copied = $state(false);
  let filed = $state(false);
  /** 受付の番号（あれば。申し出た時の窓口が示した物。第6章 6.1。決め134）。 */
  let receiptNo = $state('');
  /** ひな形の表示で伏せる事件の URL（表示の配慮。写し・メールは元の文。ui の段1設計 決め47）。 */
  let caseUrls = $state<string[]>([]);

  onMount(async () => {
    options = await commands.guidance_options(caseId, null);
    refs = await commands.references(null).catch(() => null);
    if (caseId) {
      const c = await commands.case_detail(caseId).catch(() => null);
      caseUrls = c ? [c.view.case.url] : [];
    }
  });
  const venue = $derived(options?.venues.find((v) => v.id === venueId) ?? null);
  function reset() {
    view = null;
    consentView = null;
    consentPersonal = false;
    consentConfirm = false;
    failure = null;
  }
  async function chooseStanding() {
    venueId = '';
    reset();
    options = await commands.guidance_options(caseId, standing as Standing);
  }
  // 窓口を選んだら確認の文を先に受け取る（チェックの前。第7章 3.2）
  async function chooseVenue() {
    reset();
    try {
      consentView = await commands.guidance_draft({
        case_id: caseId,
        venue_id: venueId,
        standing: standing as Standing,
        user_fields: {},
        consented: false,
      });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'CAS-000';
      failureDetail = argText(e, store.lang);
    }
  }
  async function draft() {
    failure = null;
    try {
      view = await commands.guidance_draft({
        case_id: caseId,
        venue_id: venueId,
        standing: standing as Standing,
        user_fields: fields,
        consented: consentPersonal && consentConfirm,
      });
      // 欄の全部に値を用意してから描く（値の無い欄を Field に結ぶと props_invalid_value で描けない。ui の決め94）。
      // 選択は最初の選び、文字は空。入れた値は残す
      for (const f of view.draft?.user_fields ?? [])
        if (!fields[f.name]) fields[f.name] = typeof f.kind === 'object' ? (f.kind.choice[0] ?? '') : '';
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'CAS-000';
      // 無いひな形の道（台帳 REF-012。ui の決め108 (a)）
      failureDetail = argText(e, store.lang);
    }
  }
  function warningText(w: Warning): string {
    return typeof w === 'string'
      ? t(`core.guidance.warning.${w}`)
      : t(`core.guidance.warning.weak_match.${w.weak_match}`);
  }
  function fieldLabel(f: DraftField): string {
    return f.label_key ? t(f.label_key) : f.name;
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
      receipt_no: receiptNo.trim() || null,
      standing: standing as Standing,
      filing_copy: view?.draft?.redacted_copy ?? null,
    });
    filed = true;
  }
</script>

<section aria-labelledby="g17-title">
  <h1 id="g17-title">{t('g17.title')}</h1>
  {#if options?.reference_overdue}<p class="warn" use:announce>
      {t('g17.reference_overdue', {
        date: formatDate(store.lang, options.reference_last_check, { dateOnly: true }),
      })}
    </p>{/if}
  {#if options?.weak_match}<p class="warn" use:announce={'alert'}>
      {t(`core.guidance.warning.weak_match.${options.weak_match}`)}
    </p>{/if}
  {#if options}
    <Choice
      kind="radio"
      name="standing"
      testid="g17-standing"
      legend={t('g17.standing')}
      options={options.standing_choices.map((s) => ({
        value: s,
        label: t(`standing.${s}`),
        help: t(`standing.${s}_help`),
      }))}
      bind:value={standing}
      onchange={chooseStanding}
    />
    {#if standing}
      <div class="card">
        <h2>{t('g17.venues')}</h2>
        <p class="note">{t('g17.venues_help')}</p>
        {#if options.venues.length === 0}
          <p class="note">{t('g17.no_venues')}</p>
        {:else}
          <Choice
            kind="radio"
            name="venue"
            testid="g17-venue"
            legend={t('g17.venue')}
            options={options.venues.map((v) => ({
              value: v.id,
              label: `${v.name[store.lang]}${v.jp_article22 ? ` ${sep()} ${t('g17.jp_article22')}` : ''}`,
              help: t(`venue_kind.${v.kind}`),
            }))}
            bind:value={venueId}
            onchange={chooseVenue}
          />
        {/if}
        {#if venue}
          <p class="note">
            {t('g17.method')}{colon()}{typeof venue.method === 'string'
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
                {#if typeof s === 'string'}
                  {t('g17.operator_give_up')}
                {:else if 'show_whois' in s}
                  <!-- 第7章 5 の手順1：IP、ASN、国、組織、ドメインの登録事業者、窓口（値のある物だけ。ui の決め162） -->
                  {@const w = s.show_whois!}
                  {@const ls = (v: string[]) => formatList(store.lang, v)}
                  <ul data-testid="g17-whois">
                    {#if w.ips.length}<li>{t('g17.whois_ips', { ips: ls(w.ips) })}</li>{/if}
                    {#if w.asns.length}<li>{t('g17.whois_asns', { asns: ls(w.asns) })}</li>{/if}
                    {#if w.countries.length}<li>
                        {t('g17.whois_countries', { countries: ls(w.countries) })}
                      </li>{/if}
                    {#if w.orgs.length}<li>{t('g17.whois_orgs', { orgs: ls(w.orgs) })}</li>{/if}
                    {#if w.registrar}<li>{t('g16.whois_registrar', { name: w.registrar })}</li>{/if}
                    {#if w.abuse_contacts.length}<li>
                        {t('g16.whois_abuse', { contacts: ls(w.abuse_contacts) })}
                      </li>{/if}
                  </ul>
                {:else if 'cdn' in s}
                  {t('g17.operator_cdn', { n: s.cdn!.venues.length })}
                {:else if 'icp' in s}
                  {t('g17.operator_icp', { number: s.icp!.number })}
                  <Button variant="link" onclick={() => commands.open_url(s.icp!.url)}
                    >{t('g17.icp_open')}</Button
                  >
                {/if}
              </li>
            {/each}
          </ol>
        </div>
      {/if}
      <div class="card">
        <p class="note">{t('g17.expert_prep')}</p>
        {#if caseId}<Button variant="link" onclick={() => router.replace('G16', { case: caseId })}
            >{t('g16.title')}</Button
          >{/if}
      </div>
    {/if}
    {#if venue && consentView}
      <div class="card">
        <h2>{t('g17.confirm')}</h2>
        {#each [...consentView.consent.privacy, ...consentView.consent.liability, ...consentView.consent.counter] as k (k)}
          <p class="note" data-testid="g17-consent-note" data-key={k}>{t(k)}</p>
        {/each}
        <label class="chk"
          ><input type="checkbox" data-testid="g17-consent-personal" bind:checked={consentPersonal} />
          {t('g17.consent_personal')}</label
        >
        <label class="chk"
          ><input type="checkbox" data-testid="g17-consent-confirm" bind:checked={consentConfirm} />
          {t(consentView.consent.confirm)}</label
        >
        <!-- 文面ができた後は「申立て済みを記録」が主（第10章 2.6。ui の決め93） -->
        <Button
          testid="g17-show-draft"
          variant={view?.draft ? 'secondary' : 'primary'}
          disabled={!consentPersonal || !consentConfirm}
          onclick={draft}>{t('g17.show_draft')}</Button
        >
      </div>
    {/if}
    {#if failure}<ErrorView number={failure} detail={failureDetail} />{/if}
    {#if view?.draft}
      {@const d = view.draft}
      <div class="card">
        <h2>{t('g17.draft')}</h2>
        <!-- 警告はまとめて1度告げる（告げ役は1つの字なので、1つずつ告げると最後の物だけが読まれる。決め199） -->
        <div use:announce={'alert'}>
          {#each d.warnings as w, i (i)}<p class="warn">{warningText(w)}</p>{/each}
        </div>
        <p class="note">{t('g17.fields_not_saved')}</p>
        {#each d.user_fields as f (f.name)}
          {#if typeof f.kind === 'object'}
            <Choice
              kind="radio"
              name={`uf-${f.name}`}
              legend={fieldLabel(f)}
              options={f.kind.choice.map((c) => ({ value: c, label: t(c) }))}
              bind:value={fields[f.name]}
              onchange={draft}
            />
          {:else}
            <Field
              id={`uf-${f.name}`}
              label={fieldLabel(f)}
              required={f.required}
              bind:value={fields[f.name]}
              onblur={draft}
            />
          {/if}
        {/each}
        <!-- 窓口の国の言語の原文と、その横に画面の言語の参考の訳（第7章 3.3 の「言語」。決め96） -->
        <div class="pair">
          <figure>
            <figcaption>{t('g17.original')}</figcaption>
            <pre lang={LANG_ATTR[asLang(d.lang)]} data-testid="g17-draft-text">{maskIn(
                d.text,
                caseUrls,
              )}</pre>
          </figure>
          {#if d.translation}<figure>
              <figcaption>{t('g17.translation')}</figcaption>
              <pre lang={langAttr()} data-testid="g17-translation">{maskIn(d.translation, caseUrls)}</pre>
            </figure>{/if}
        </div>
        {#if d.translation}<p class="note">{t('g17.translation_note')}</p>{/if}
        <h3>{t('g17.attachments')}</h3>
        <ul>
          {#each d.attachments as a (a)}<li>{t(a)}</li>{/each}
        </ul>
        <div class="row">
          <Button onclick={copy}>{t('common.copy')}</Button>{#if copied}<span use:announce
              >{t('common.copied')}</span
            >{/if}
          <Button onclick={openVenue}>{t('g17.open_venue')}</Button>
        </div>
        <!-- 受付の番号（あれば。第6章 6.1。決め134） -->
        {#if caseId && !filed}<Field
            id="g17-receipt"
            label={t('g17.receipt_no')}
            bind:value={receiptNo}
          />{/if}
        <div class="row">
          {#if caseId}<Button variant="primary" disabled={filed} onclick={recordFiled}
              >{t('g17.record_filed')}</Button
            >{/if}
          {#if filed}<span use:announce>{t('g17.filed')}</span>
            <Button variant="link" onclick={() => router.replace('G16', { case: caseId })}
              >{t('g16.title')}</Button
            >{/if}
        </div>
      </div>
    {/if}
    {#if refs}
      <div class="card">
        <h2>{t('g17.laws')}</h2>
        <ul>
          <!-- 番号（L）は国・領域で重なる（L-32 等）ので、並びの番号を鍵にする -->
          {#each refs.laws as l, i (i)}
            <li>
              {l.country}
              {sep()}
              {l.summary[store.lang]}
              <Button variant="link" onclick={() => commands.open_url(l.url)}>{t('g17.source')}</Button>
            </li>
          {/each}
        </ul>
        <h2>{t('g17.further')}</h2>
        <p class="note">{t('g17.further_help')}</p>
        <ul>
          {#each refs.further_steps as l, i (i)}
            <li>
              {l.country}
              {sep()}
              {l.summary[store.lang]}
              <!-- 注意（実名の登録で本名が公開される等）は囲みで示す（第12章 6。決め98 (c)） -->
              {#if l.note}<p class="warnbox" role="note">{l.note[store.lang]}</p>{/if}
              <Button variant="link" onclick={() => commands.open_url(l.url)}
                >{t('g17.official_window')}</Button
              >
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {/if}
  <!-- 共同での対応の考え方（R-7-5-2、第7章 6.2。G-15 と同じ文。ui の決め232） -->
  <p class="note" data-testid="g17-joint">{t('common.joint_action')}</p>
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
  /* 注意の囲み（G-09 の warnbox と同じ見え方） */
  .warnbox {
    border: 2px solid var(--c-warn);
    padding: var(--sp-2);
    margin: var(--sp-2) 0;
  }
  pre {
    white-space: pre-wrap;
    font: inherit;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-3);
  }
  /* 原文と訳を横に並べ、狭い窓では縦に */
  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(18rem, 1fr));
    gap: var(--sp-3);
  }
  .pair figure {
    margin: 0;
  }
  .pair figcaption {
    font-weight: 600;
  }
  .disclaimer {
    margin-top: var(--sp-6);
    border-top: 1px solid var(--c-border);
    padding-top: var(--sp-2);
  }
</style>
