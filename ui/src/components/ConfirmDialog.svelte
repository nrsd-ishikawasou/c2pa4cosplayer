<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script module lang="ts">
  /** 開いている確かめの窓（後から開いた物が末尾）。焦点と鍵は末尾の窓だけが受ける。窓の操作の中で別の窓
   *  （本人の確かめ等）が重なると、2つの受けが焦点を戻し合って止まらない（ui の段1設計 決め192 の DF9）。 */
  const openDialogs: object[] = [];
</script>

<script lang="ts">
  // 確かめの窓（第10章 2.6・3.6）：「はい」でなく操作の名前。既定のボタンは取り消せない側にしない（Enter で消えないため）。
  import { FOCUSABLE, isTab, trapFocus } from '$lib/a11y';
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
  /** 開いた順の段（1から）。幕の z-index は 100 にこれを足す。 */
  let depth = $state(0);
  /** 題と本文の id は窓ごと（窓が2つ開くと決め打ちの id が重なり、名と説明が先の窓を指す。決め197）。 */
  const uid = $props.id();

  // 開いている間、焦点は窓の外へ出さない（WAI-ARIA APG のモーダルの窓。WCAG 2.4.3・2.4.11。ui の段1設計 決め192）。
  // 窓の中の字を押すと焦点は body へ移るので、鍵と焦点の移りを文書の捕まえの段で受ける（窓の要素の keydown では届かない）
  $effect(() => {
    if (!open) return;
    const me = {};
    openDialogs.push(me);
    // 後から開いた窓を上に描く（幕の z-index を開いた順に。DOM の順で重ねると、前に書いた窓が後から開いても下に隠れる。決め196）
    depth = openDialogs.length;
    const top = () => openDialogs[openDialogs.length - 1] === me;
    queueMicrotask(() => cancelBtn?.focus());
    const inside = (n: EventTarget | null) => !!root && n instanceof Node && root.contains(n);
    const onKey = (e: KeyboardEvent) => {
      if (!root || !top()) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onchoose(null);
        return;
      }
      if (!isTab(e)) return;
      if (inside(document.activeElement)) {
        trapFocus(root, e);
        return;
      }
      const all = root.querySelectorAll<HTMLElement>(FOCUSABLE);
      const to = e.shiftKey ? all[all.length - 1] : all[0];
      if (to) {
        e.preventDefault();
        to.focus();
      }
    };
    const onFocus = (e: FocusEvent) => {
      if (root && top() && !inside(e.target)) cancelBtn?.focus();
    };
    document.addEventListener('keydown', onKey, true);
    document.addEventListener('focusin', onFocus, true);
    return () => {
      document.removeEventListener('keydown', onKey, true);
      document.removeEventListener('focusin', onFocus, true);
      const i = openDialogs.indexOf(me);
      if (i >= 0) openDialogs.splice(i, 1);
    };
  });

  /** 取り消せない側（danger）は既定にしない：Enter は「やめる」へ。 */
  export function defaultAction(list: Action[]): string | null {
    const safe = list.find((a) => a.kind !== 'danger');
    return safe ? safe.value : null;
  }
</script>

{#if open}
  <div class="backdrop" style={`z-index:${100 + depth}`}>
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby={`${uid}-title`}
      aria-describedby={`${uid}-body`}
      bind:this={root}
    >
      <h2 id={`${uid}-title`}>{title}</h2>
      <p id={`${uid}-body`} data-testid="dialog-body">{body}</p>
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
    background: var(--scrim);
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
