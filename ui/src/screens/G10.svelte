<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-10 書き出し：許可範囲（第10章 3.3・3.5、第5章 2・3・5）。P1・P2、A1〜A3、常に含む条件、同封文書の国とプレビュー。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError, argText } from '$lib/runtime';
  import ErrorView from '$components/ErrorView.svelte';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type ScopeOptions = T.app_client.commands.exporting.ScopeOptions;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ScopeCard from '$editor/ScopeCard.svelte';
  let { router }: ScreenProps = $props();
  const sessionId = $derived(router.params.session as string);
  let options = $state<ScopeOptions | null>(null);
  let base = $state<string>((store.setting<string>('rights.default_scope') ?? 'P1').split('+')[0] ?? 'P1');
  let addons = $state<string[]>([]);
  let countries = $state<string[]>([]);
  let preview = $state<[string, string][]>([]);
  let previewName = $state('');
  /** 同封文書を作る参照情報の版（作業が固定した版、固定の前は今の版。第10章 4 の R-5-3-1。決め95） */
  let refVersion = $state<number | null>(null);
  const scope = $derived([base, ...addons].join('+'));

  onMount(async () => {
    options = await commands.get_scope_options();
    countries = [...(options.current_countries ?? [])];
    const s = await commands.open_session(sessionId).catch(() => null);
    refVersion = s?.reference_version ?? null;
    // 作業に許可範囲（`P2+A1` の形）があればそれで始める（直しに戻る・続きからで選び直しを既定に戻さない）。無ければ設定の
    // 既定の P に、「AI の学習の既定」が真なら A3 を入れる（第10章 10、第5章 A3。ui の決め104 (b)(c)）
    if (s?.rights) {
      const [b, ...a] = s.rights.split('+');
      base = b || base;
      addons = a;
    } else if (store.setting<boolean>('export.ai_training')) {
      addons = ['A3'];
    }
    await refresh();
  });
  /** 同封文書の作りの誤り（参照情報の文言のファイルが無い REF-012 等。無いファイルの道を詳しくに。ui の決め108 (a)）。 */
  let failure = $state<string | null>(null);
  let failureDetail = $state<string | null>(null);
  async function refresh() {
    failure = null;
    failureDetail = null;
    // 国なしも正しい状態（共通部と JSON を同封する。第5章 5。決め139）なので、国が0でもプレビューを引く
    try {
      await commands.set_scope(sessionId, scope, countries);
      preview = await commands.preview_enclosure(sessionId);
      previewName = preview[0]?.[0] ?? '';
    } catch (e) {
      preview = [];
      failure = e instanceof AppError ? e.number : 'REF-000';
      failureDetail = argText(e, store.lang);
    }
  }
  async function next() {
    try {
      await commands.set_scope(sessionId, scope, countries);
      router.replace('G11', { ...router.params });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
      failureDetail = argText(e, store.lang);
    }
  }
</script>

<section aria-labelledby="g10-title" class="layout">
  <h1 id="g10-title" class="visually-hidden">{t('g10.title')}</h1>
  <div class="main">
    {#if options}
      <fieldset>
        <legend>{t('g10.base')}</legend>
        {#each options.bases as b (b.id)}
          <!-- 基本の範囲ごとの絵（第10章 3.3 の G-10 の上「それぞれに一文と絵」。NRSD が描くまで空の枠。
               assets/placeholders.txt。ui の段1設計 決め66） -->
          <figure
            class="scope-art"
            role="img"
            data-testid={`g10-art-${b.id}`}
            aria-label={t(`g10.art_alt.${b.id === 'P2' ? 'p2' : 'p1'}`)}
          ></figure>
          <ScopeCard
            option={b}
            kind="radio"
            name="base"
            checked={base === b.id}
            onchange={() => {
              base = b.id;
              refresh();
            }}
          />
        {/each}
      </fieldset>
      <fieldset>
        <legend>{t('g10.addons')}</legend>
        {#each options.addons as a (a.id)}
          <ScopeCard
            option={a}
            kind="checkbox"
            name="addons"
            checked={addons.includes(a.id)}
            onchange={() => {
              addons = addons.includes(a.id) ? addons.filter((x) => x !== a.id) : [...addons, a.id];
              refresh();
            }}
          />
        {/each}
      </fieldset>
      <div class="card">
        <h2>{t('g10.always')}</h2>
        <ul>
          <li>{t('g10.always_commercial')}</li>
          <li>{t('g10.always_no_transfer')}</li>
          <li>{t('g10.always_no_rights_transfer')}</li>
          <li>{t('g10.always_keep_provenance')}</li>
        </ul>
        <p class="note">{t('g10.cannot_change_after_sale')}</p>
      </div>
    {/if}
  </div>
  <section class="right card" aria-label={t('g10.right_label')}>
    <h2>{t('g10.countries')}</h2>
    <p class="note">{t('g10.countries_help')}</p>
    {#if options}
      <Choice
        kind="checkbox"
        name="countries"
        testid="g10-countries"
        legend={t('g10.countries')}
        options={options.countries.map((c) => ({ value: c, label: t(`country.${c}`) }))}
        bind:value={countries}
        onchange={refresh}
      />
    {/if}
    {#if !countries.length}<p class="note" data-testid="g10-no-country">{t('g10.no_country')}</p>{/if}
    {#if failure}<ErrorView number={failure} detail={failureDetail} />{/if}
    <h2>{t('g10.preview')}</h2>
    <!-- 版0は参照情報が無い（書き出しは REF-011 で止まる）ので示さない -->
    {#if refVersion}<p class="note" data-testid="g10-enclosure-version">
        {t('g10.enclosure_version', { n: refVersion })}
      </p>{/if}
    {#if preview.length}
      <label class="sel"
        ><span id="g10-preview-label">{t('g10.preview_file')}</span>
        <select id="g10-preview-select" bind:value={previewName}>
          {#each preview as [name] (name)}<option value={name}>{name}</option>{/each}
        </select>
      </label>
      <!-- 字だけのスクロールする箱は、焦点を受ける名前つきの区画にする（名は「見本のファイル」と選んだファイル。
           WCAG 2.1.1。ui の段1設計 決め215） -->
      <pre tabindex="0" role="region" aria-labelledby="g10-preview-label g10-preview-select">{preview.find(
          ([n]) => n === previewName,
        )?.[1] ?? ''}</pre>
    {/if}
  </section>
  <footer class="bottom row">
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
    <div class="grow"></div>
    <Button variant="primary" testid="g10-next" disabled={!countries.length} onclick={next}
      >{t('common.next')}</Button
    >
  </footer>
</section>

<style>
  .scope-art {
    width: 100%;
    max-width: 320px;
    height: 96px;
    margin: var(--sp-2) 0 0;
    border-radius: var(--radius-sm);
    background: repeating-linear-gradient(
      45deg,
      var(--c-surface),
      var(--c-surface) 10px,
      var(--c-bg) 10px,
      var(--c-bg) 20px
    );
    border: 1px dashed var(--c-border);
  }
  .layout {
    display: grid;
    grid-template-columns: 1fr 360px;
    gap: var(--sp-4);
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0 0 var(--sp-4);
  }
  legend {
    font-weight: 700;
    font-size: var(--fs-h2);
  }
  .bottom {
    grid-column: 1 / -1;
  }
  pre {
    white-space: pre-wrap;
    font: inherit;
    font-size: var(--fs-note);
    max-height: 360px;
    overflow: auto;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-2);
  }
  .sel {
    display: flex;
    flex-direction: column;
  }
  select {
    font: inherit;
    min-height: var(--target);
  }
</style>
