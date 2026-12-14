<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 選択（第10章 2.6）：ラジオボタン・チェックボックス・切り替え。押せる大きさは44画素。
  import { LANG_ATTR } from '$lib/i18n';
  import type { Lang } from '$lib/lang';
  export interface Option {
    value: string;
    label: string;
    help?: string;
    disabled?: boolean;
    /** 名が画面と違う言語で書かれる時の言語（言語の自称の名。WCAG 3.1.2。描く時に LANG_ATTR で BCP 47 に。ui の段1設計 決め176）。 */
    lang?: Lang;
  }
  let {
    kind = 'radio',
    name,
    legend,
    options = [],
    value = $bindable<string | string[] | boolean>(''),
    disabled = false,
    testid,
    onchange,
  }: {
    kind?: 'radio' | 'checkbox' | 'switch';
    name: string;
    legend: string;
    options?: Option[];
    value?: string | string[] | boolean;
    disabled?: boolean;
    /** 端から端の試験の名前（段1設計 21）。選択肢の input は `<名前>-<値>`。 */
    testid?: string;
    onchange?: (v: string | string[] | boolean) => void;
  } = $props();

  function toggleMulti(v: string) {
    const arr = Array.isArray(value) ? [...value] : [];
    const i = arr.indexOf(v);
    if (i >= 0) arr.splice(i, 1);
    else arr.push(v);
    value = arr;
    onchange?.(value);
  }
  function setSingle(v: string) {
    value = v;
    onchange?.(value);
  }
  function flip() {
    value = !value;
    onchange?.(value);
  }
</script>

{#if kind === 'switch'}
  <label class="opt switch">
    <input
      type="checkbox"
      role="switch"
      data-testid={testid}
      checked={!!value}
      {disabled}
      aria-checked={!!value}
      onchange={flip}
    />
    <span class="box"></span>
    <span>{legend}</span>
  </label>
{:else}
  <fieldset {disabled} data-testid={testid}>
    <legend>{legend}</legend>
    {#each options as o (o.value)}
      <label class="opt">
        {#if kind === 'radio'}
          <input
            type="radio"
            {name}
            value={o.value}
            data-testid={testid ? `${testid}-${o.value}` : undefined}
            checked={value === o.value}
            disabled={o.disabled}
            onchange={() => setSingle(o.value)}
          />
        {:else}
          <input
            type="checkbox"
            {name}
            value={o.value}
            data-testid={testid ? `${testid}-${o.value}` : undefined}
            checked={Array.isArray(value) && value.includes(o.value)}
            disabled={o.disabled}
            onchange={() => toggleMulti(o.value)}
          />
        {/if}
        <span class="box"></span>
        <span class="text">
          <span lang={o.lang ? LANG_ATTR[o.lang] : undefined}>{o.label}</span>
          {#if o.help}<span class="note">{o.help}</span>{/if}
        </span>
      </label>
    {/each}
  </fieldset>
{/if}

<style>
  fieldset {
    border: 0;
    padding: 0;
    margin: 0 0 var(--sp-3);
  }
  legend {
    font-weight: 700;
    margin-bottom: var(--sp-1);
  }
  .opt {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--target);
    cursor: pointer;
  }
  .opt input {
    width: 24px;
    height: 24px;
    margin: 0;
    accent-color: var(--c-primary);
  }
  .text {
    display: flex;
    flex-direction: column;
  }
</style>
