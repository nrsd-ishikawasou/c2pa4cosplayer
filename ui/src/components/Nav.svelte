<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 左のナビ（DD-10-3）。1024×700 より小さい窓ではアイコンだけ（第10章 3.3）。開けない画面は押せない。
  import { NAV, NAV_BOTTOM, type ScreenId } from '$lib/router.svelte';
  import { t } from '$lib/t.svelte';
  import Icon from './Icon.svelte';
  let {
    current,
    collapsed,
    canOpen,
    onselect,
    unread = 0,
  }: {
    current: ScreenId;
    collapsed: boolean;
    canOpen: (s: ScreenId) => boolean;
    onselect: (s: ScreenId) => void;
    unread?: number;
  } = $props();
</script>

<nav class="nav" class:collapsed aria-label={t('nav.label')}>
  <ul>
    {#each NAV as item (item.id)}
      <li>
        <button
          class:active={current === item.id}
          disabled={!canOpen(item.id)}
          aria-current={current === item.id ? 'page' : undefined}
          data-testid={`nav-${item.id}`}
          aria-label={collapsed ? t(item.key) : undefined}
          title={collapsed ? t(item.key) : undefined}
          onclick={() => onselect(item.id)}
        >
          <Icon name={item.icon} />
          {#if !collapsed}<span>{t(item.key)}</span>{/if}
        </button>
      </li>
    {/each}
  </ul>
  <ul class="bottom">
    {#each NAV_BOTTOM as item (item.id)}
      <li>
        <button
          class:active={current === item.id}
          disabled={!canOpen(item.id)}
          aria-current={current === item.id ? 'page' : undefined}
          data-testid={`nav-${item.id}`}
          aria-label={collapsed ? t(item.key) : undefined}
          title={collapsed ? t(item.key) : undefined}
          onclick={() => onselect(item.id)}
        >
          <Icon name={item.icon} />
          {#if !collapsed}<span>{t(item.key)}</span>{/if}
          {#if item.id === 'G20' && unread > 0}<span class="badge" aria-label={t('nav.unread', { n: unread })}
              >{unread}</span
            >{/if}
        </button>
      </li>
    {/each}
  </ul>
</nav>

<style>
  .nav {
    width: var(--nav-width);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    background: var(--c-surface);
    border-right: 1px solid var(--c-border);
    padding: var(--sp-3) 0;
  }
  .collapsed {
    width: var(--nav-width-icons);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--target);
    padding: 0 var(--sp-4);
    border: 0;
    background: none;
    color: var(--c-text);
    font: inherit;
    cursor: pointer;
    border-left: 4px solid transparent;
  }
  .collapsed button {
    justify-content: center;
    padding: 0;
  }
  button:disabled {
    color: var(--c-muted);
    cursor: not-allowed;
  }
  .active {
    border-left-color: var(--c-primary);
    color: var(--c-primary);
    font-weight: 700;
  }
  .badge {
    margin-left: auto;
    background: var(--c-primary);
    color: var(--c-on-primary);
    border-radius: 999px;
    padding: 0 var(--sp-2);
    font-size: var(--fs-note);
  }
</style>
