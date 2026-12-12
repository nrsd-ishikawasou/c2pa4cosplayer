<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 第10章 2.6：主（画面に1つ）・従（枠のみ）・危ない操作（danger。押すと確かめの窓）。
  import type { Snippet } from 'svelte';
  let {
    variant = 'secondary',
    type = 'button',
    disabled = false,
    busy = false,
    ariaLabel,
    testid,
    pressed,
    onclick,
    onpointerdown,
    onpointerup,
    onpointerleave,
    onpointercancel,
    onkeydown,
    onkeyup,
    children,
  }: {
    variant?: 'primary' | 'secondary' | 'danger' | 'link';
    type?: 'button' | 'submit';
    disabled?: boolean;
    busy?: boolean;
    ariaLabel?: string;
    /** 端から端の試験の名前（`<画面>-<役割>`。段1設計 21）。 */
    testid?: string;
    /** 押す間だけ働くボタンの今の状態（`aria-pressed`。渡さない時は付けない。決め121）。 */
    pressed?: boolean;
    onclick?: (e: MouseEvent) => void;
    onpointerdown?: (e: PointerEvent) => void;
    onpointerup?: (e: PointerEvent) => void;
    onpointerleave?: (e: PointerEvent) => void;
    onpointercancel?: (e: PointerEvent) => void;
    onkeydown?: (e: KeyboardEvent) => void;
    onkeyup?: (e: KeyboardEvent) => void;
    children?: Snippet;
  } = $props();
</script>

<button
  class={`btn ${variant}`}
  {type}
  disabled={disabled || busy}
  aria-busy={busy}
  aria-label={ariaLabel}
  aria-pressed={pressed}
  data-testid={testid}
  {onclick}
  {onpointerdown}
  {onpointerup}
  {onpointerleave}
  {onpointercancel}
  {onkeydown}
  {onkeyup}
>
  {@render children?.()}
</button>

<style>
  .btn {
    min-height: var(--target);
    min-width: var(--target);
    padding: 0 var(--sp-4);
    border-radius: var(--radius-sm);
    border: 2px solid transparent;
    font: inherit;
    font-size: var(--fs-button);
    font-weight: 700;
    cursor: pointer;
    background: transparent;
    color: var(--c-text);
    transition: background var(--motion);
  }
  .btn:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }
  .primary {
    background: var(--c-primary);
    color: var(--c-on-primary);
  }
  .secondary {
    border-color: var(--c-border);
  }
  .danger {
    background: var(--c-danger);
    color: var(--c-on-danger);
  }
  .link {
    color: var(--c-accent);
    text-decoration: underline;
    padding: 0 var(--sp-2);
    font-weight: 400;
  }
</style>
