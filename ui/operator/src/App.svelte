<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<!-- 運営者ツールの画面（第1章 19。app-operator の段1設計 決め15）：M-01・M-02・設定の3つを切り替える。 -->
<script lang="ts">
  import { untrack } from 'svelte';
  import M01 from './screens/M01.svelte';
  import M02 from './screens/M02.svelte';
  import Settings from './screens/Settings.svelte';
  import { TEXT } from './lib/text';

  type Tab = 'm01' | 'm02' | 'settings';
  let { initial = 'm01' }: { initial?: Tab } = $props();
  // 最初に開く画面（試験が選ぶ）。後から props が変わっても画面は切り替えない
  let tab = $state<Tab>(untrack(() => initial));
  const TABS: Tab[] = ['m01', 'm02', 'settings'];
</script>

<header>
  <h1>{TEXT.title}</h1>
  <nav aria-label={TEXT.title}>
    {#each TABS as t (t)}
      <button
        type="button"
        data-testid={`op-tab-${t}`}
        aria-current={tab === t ? 'page' : undefined}
        onclick={() => (tab = t)}>{TEXT.tabs[t]}</button
      >
    {/each}
  </nav>
</header>
<main>
  {#if tab === 'm01'}
    <M01 />
  {:else if tab === 'm02'}
    <M02 />
  {:else}
    <Settings />
  {/if}
</main>

<style>
  :global(body) {
    font-family: system-ui, sans-serif;
    margin: 0 1rem 2rem;
    color: #222;
    background: #fafafa;
  }
  nav button[aria-current='page'] {
    font-weight: bold;
    text-decoration: underline;
  }
</style>
