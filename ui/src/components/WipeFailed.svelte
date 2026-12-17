<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 記録を消して消せなかった物（場所と理由）の一覧と「終了する」（第9章 2.3 の4・5。ui の段1設計 決め148・WF6）。
  // App が画面・ナビ・帯の代わりに描く（消した後の記録の上で中心の他の命令を呼ばせない）。
  import { commands } from '$lib/bindings';
  import { colon, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import Button from './Button.svelte';

  let { list }: { list: [string, string][] } = $props();
</script>

<section class="card" aria-labelledby="wipe-failed-title" data-testid="g20-wipe-failed">
  <h1 id="wipe-failed-title" use:announce={'alert'}>{t('g20.wipe_failed')}</h1>
  <p class="note">{t('g20.wipe_failed_note')}</p>
  <ul>
    {#each list as [path, why], i (i)}<li><code class="path">{path}</code>{colon()}{why}</li>{/each}
  </ul>
  <Button variant="primary" testid="g20-wipe-exit" onclick={() => commands.exit_app()}
    >{t('g20.wipe_exit')}</Button
  >
</section>
