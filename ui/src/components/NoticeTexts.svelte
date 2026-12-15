<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 告知の文例（第5章 6、第10章 3.5 の G-04、第10章 10 の「3段の写し（G-04 と同じ）」）：段（短・中・長）と文例の言語を選び、
  // 参照情報の文に名と告知コードを差し込んだ文（中心の `notice_texts`）を示して写す。G-04 と G-20 が使う（ui の段1設計 決め104 (a)）。
  // 見出しは置く画面が持つ。投稿先は引数（G-04 は掲げ方の欄の選び、G-20 は既定の x）。
  import { commands, type T } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { asLang, LANG_ATTR } from '$lib/i18n';
  import Button from './Button.svelte';
  import Choice from './Choice.svelte';
  import ErrorView from './ErrorView.svelte';
  import Field from './Field.svelte';
  type NoticeLevel = T.core_rights.rights_text.NoticeLevel;
  let { platform = 'x' }: { platform?: string } = $props();
  /** 1つの画面に2つ置いても選びの群（radio の name）が混ざらない名。 */
  const uid = $props.id();
  let level = $state<NoticeLevel>('short');
  let lang = $state<string>(store.lang);
  /** 中心の答え（文・字数・選んだ投稿先の自己紹介に入るか）。 */
  let answer = $state<T.core_rights.rights_text.NoticeText | null>(null);
  const text = $derived(answer?.text ?? '');
  /** 作品登録番号（任意。長の段の行に入る。保存しない。第5章 6.1。決め137 (a)）。 */
  let registration = $state('');
  let copied = $state(false);
  let failure = $state<string | null>(null);
  /** 遅れて届いた前の選びの答えで今の文を上書きしない。 */
  let asked = 0;

  async function load(lv: NoticeLevel, lg: string, pf: string, reg: string) {
    const n = ++asked;
    failure = null;
    copied = false;
    try {
      const r = await commands.notice_texts(lv, lg, pf, lv === 'long' ? reg.trim() || null : null);
      if (n === asked) answer = r;
    } catch (e) {
      if (n === asked) failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  // 段・言語・投稿先・作品登録番号のどれが変わっても引き直す（G-04 で投稿先を変えた時も）
  $effect(() => {
    void load(level, lang, platform, registration);
  });
  async function copy() {
    await navigator.clipboard.writeText(text);
    copied = true;
  }
</script>

<div class="row">
  <Choice
    kind="radio"
    name={`${uid}-level`}
    legend={t('g04.level')}
    options={[
      { value: 'short', label: t('g04.level_short') },
      { value: 'medium', label: t('g04.level_medium') },
      { value: 'long', label: t('g04.level_long') },
    ]}
    bind:value={level}
  />
  <Choice
    kind="radio"
    name={`${uid}-tlang`}
    legend={t('g04.text_lang')}
    options={[
      { value: 'ja', label: '日本語', lang: 'ja' },
      { value: 'zh', label: '简体中文', lang: 'zh' },
      { value: 'en', label: 'English', lang: 'en' },
    ]}
    bind:value={lang}
  />
</div>
{#if level === 'long'}
  <Field
    id={`${uid}-reg`}
    testid="notice-registration"
    label={t('g04.registration')}
    help={t('g04.registration_help')}
    bind:value={registration}
  />
{/if}
{#if failure}
  <ErrorView number={failure} />
{:else}
  <pre lang={LANG_ATTR[asLang(lang)]}>{text}</pre>
  <!-- 自己紹介に掲げる短・中の段だけ、選んだ投稿先の上限に入るか（第2章 2.2。決め137 (b)） -->
  {#if level !== 'long' && answer?.fits === false}
    <p class="warn" data-testid="notice-fits">{t('g04.not_fits', { n: answer.chars })}</p>
  {:else if level !== 'long' && answer?.fits === true}
    <p class="note" data-testid="notice-fits">{t('g04.fits', { n: answer.chars })}</p>
  {/if}
  <Button onclick={copy}>{t('common.copy')}</Button>
  {#if copied}<span use:announce>{t('common.copied')}</span>{/if}
{/if}
<p class="note">{t('g04.ai_note')}</p>

<style>
  pre {
    white-space: pre-wrap;
    font: inherit;
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-3);
  }
</style>
