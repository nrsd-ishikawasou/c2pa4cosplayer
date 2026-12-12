<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 許可範囲の札（第5章 2.2、第10章 G-10）：一文の説明と、できること・できないことの絵つきの例。
  import { sep, t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type ScopeOption = T.app_client.commands.exporting.ScopeOption;
  import Icon from '$components/Icon.svelte';
  let {
    option,
    kind,
    name,
    checked,
    onchange,
  }: {
    option: ScopeOption;
    kind: 'radio' | 'checkbox';
    name: string;
    checked: boolean;
    onchange: () => void;
  } = $props();
</script>

<label class="scope" class:checked>
  <input type={kind} {name} value={option.id} {checked} {onchange} />
  <span class="body">
    <span class="head">{option.id} {sep()} {t(`scope.${option.id}.title`)}</span>
    <span class="summary">{t(`scope.${option.id}.summary`)}</span>
    <span class="lists">
      <ul class="can" aria-label={t('g10.can')}>
        {#each option.deed as d (d)}<li><Icon name="check" label={t('g10.can')} /> {d}</li>{/each}
      </ul>
      <ul class="cannot" aria-label={t('g10.cannot')}>
        {#each option.cannot as c (c)}<li><Icon name="close" label={t('g10.cannot')} /> {c}</li>{/each}
      </ul>
    </span>
    <span class="pic" role="img" aria-label={t(`scope.${option.id}.picture`)}></span>
  </span>
</label>

<style>
  .scope {
    display: flex;
    gap: var(--sp-3);
    padding: var(--sp-3);
    border: 2px solid var(--c-border);
    border-radius: var(--radius);
    margin-bottom: var(--sp-3);
    cursor: pointer;
    background: var(--c-surface);
  }
  .checked {
    border-color: var(--c-primary);
  }
  input {
    width: 24px;
    height: 24px;
    margin-top: var(--sp-2);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    flex: 1;
  }
  .head {
    font-weight: 700;
  }
  .lists {
    display: flex;
    gap: var(--sp-6);
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .can :global(.icon) {
    color: var(--c-success);
  }
  .cannot :global(.icon) {
    color: var(--c-danger);
  }
  .pic {
    height: 48px;
    border-radius: var(--radius-sm);
    background: var(--c-bg);
    border: 1px dashed var(--c-border);
  }
</style>
