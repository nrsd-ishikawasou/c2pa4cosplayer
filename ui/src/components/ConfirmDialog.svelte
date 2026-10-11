<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 確かめの窓（第10章 2.6・3.6）：「はい」でなく操作の名前。既定のボタンは取り消せない側にしない（Enter で消えないため）。
  import { trapFocus } from '$lib/a11y';
  import { t } from '$lib/t.svelte';
  import Button from './Button.svelte';
  import type { Snippet } from 'svelte';

  export interface Action {
    value: string;
    label: string;
    kind?: 'primary' | 'secondary' | 'danger';
    /** 押せる条件（確かめの語の入力の後、等）。 */
    enabled?: boolean;
  }
  let {
    open,
    title,
    body = '',
    actions,
    cancelLabel = t('common.cancel'),
    onchoose,
    children,
  }: {
    open: boolean;
    title: string;
    body?: string;
    actions: Action[];
    cancelLabel?: string;
    onchoose: (value: string | null) => void;
    children?: Snippet;
  } = $props();

  let root = $state<HTMLDivElement | null>(null);
  let cancelBtn = $state<HTMLButtonElement | null>(null);

  $effect(() => {
    if (open) queueMicrotask(() => cancelBtn?.focus());
  });

  /** 取り消せない側（danger）は既定にしない：Enter は「やめる」へ。 */
  export function defaultAction(list: Action[]): string | null {
    const safe = list.find((a) => a.kind !== 'danger');
    return safe ? safe.value : null;
  }

  function onkeydown(e: KeyboardEvent) {
    if (!root) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      onchoose(null);
      return;
    }
    trapFocus(root, e);
  }
</script>

{#if open}
  <div class="backdrop">
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="dlg-title"
      aria-describedby="dlg-body"
      bind:this={root}
      {onkeydown}
    >
      <h2 id="dlg-title">{title}</h2>
      <p id="dlg-body">{body}</p>
      {@render children?.()}
      <div class="actions">
        <button
          class="cancel"
          data-testid="dialog-cancel"
          bind:this={cancelBtn}
          onclick={() => onchoose(null)}>{cancelLabel}</button
        >
        {#each actions as a (a.value)}
          <Button
            variant={a.kind ?? 'primary'}
            disabled={a.enabled === false}
            testid={`dialog-${a.value}`}
            onclick={() => onchoose(a.value)}>{a.label}</Button
          >
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.4);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .dialog {
    background: var(--c-surface);
    color: var(--c-text);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    padding: var(--sp-6);
    max-width: 560px;
    width: calc(100% - 2 * var(--sp-6));
  }
  h2 {
    margin-top: 0;
  }
  .actions {
    display: flex;
    gap: var(--sp-3);
    justify-content: flex-end;
    margin-top: var(--sp-4);
  }
  .cancel {
    min-height: var(--target);
    min-width: var(--target);
    padding: 0 var(--sp-4);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--c-text);
    font: inherit;
    font-weight: 700;
    cursor: pointer;
  }
</style>
