<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 入力の欄（第10章 2.6）：欄の上に名前、下に説明と誤りの文。必須は名前に「必須」と書く。
  import { paren, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  let {
    id,
    testid,
    label,
    help = '',
    error = null,
    required = false,
    type = 'text',
    value = $bindable(''),
    placeholder = '',
    multiline = false,
    rows = 4,
    disabled = false,
    autocomplete = 'off',
    oninput,
    onblur,
    lang,
  }: {
    id: string;
    /** 端から端の試験の名前（段1設計 21）。 */
    testid?: string;
    label: string;
    help?: string;
    error?: string | null;
    required?: boolean;
    type?: 'text' | 'password' | 'url' | 'number' | 'date';
    value?: string;
    placeholder?: string;
    multiline?: boolean;
    rows?: number;
    disabled?: boolean;
    /** 入力の目的（WCAG 1.3.5。利用者自身の情報の欄は WCAG 2.2 第7節の目的。ui の段1設計 決め217） */
    autocomplete?:
      'off' | 'on' | 'username' | 'current-password' | 'new-password' | 'nickname' | 'url' | 'name';
    oninput?: (v: string) => void;
    onblur?: () => void;
    lang?: string;
  } = $props();
  const helpId = $derived(`${id}-help`);
  const errId = $derived(`${id}-err`);
  function handle(e: Event) {
    value = (e.target as HTMLInputElement).value;
    oninput?.(value);
  }
</script>

<div class="field">
  <label for={id}
    >{label}{#if required}<span class="req">{paren(t('common.required'))}</span>{/if}</label
  >
  {#if multiline}
    <textarea
      data-testid={testid}
      {id}
      {rows}
      {value}
      {placeholder}
      {disabled}
      {lang}
      aria-describedby={`${helpId} ${errId}`}
      aria-invalid={!!error}
      oninput={handle}
      {onblur}></textarea>
  {:else}
    <input
      data-testid={testid}
      {id}
      {type}
      {value}
      {placeholder}
      {disabled}
      {autocomplete}
      {lang}
      aria-describedby={`${helpId} ${errId}`}
      aria-invalid={!!error}
      aria-required={required}
      oninput={handle}
      {onblur}
    />
  {/if}
  <div id={helpId} class="note">{help}</div>
  <div id={errId} class="error" use:announce={'alert'}>{error ?? ''}</div>
</div>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin-bottom: var(--sp-3);
  }
  label {
    font-weight: 700;
  }
  .req {
    font-weight: 400;
    color: var(--c-muted);
  }
  input,
  textarea {
    font: inherit;
    min-height: var(--target);
    padding: var(--sp-2) var(--sp-3);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
    color: var(--c-text);
  }
  textarea {
    resize: vertical;
  }
  input[aria-invalid='true'],
  textarea[aria-invalid='true'] {
    border-color: var(--c-danger);
  }
  .error {
    color: var(--c-danger);
    font-size: var(--fs-note);
    min-height: 1em;
  }
</style>
