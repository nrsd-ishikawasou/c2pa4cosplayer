<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-21 お知らせ（第10章 3.5・3.7、第12章 4.3、第9章 4.1）。一覧（未読・日付・種類）、更新の準備、規約の変更。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type NoticeItem = T.app_client.notices.NoticeItem;
  import type { ScreenId } from '$lib/router.svelte';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  let { router }: ScreenProps = $props();
  async function load() {
    store.notices = await commands.notices();
  }
  onMount(load);
  const DEST: Record<string, ScreenId> = {
    terms_changed: 'G02',
    reference_corrections: 'G12',
    backup_stale: 'G05',
    backup_verify_failed: 'G05',
    root_19y: 'G19',
    root_20y: 'G19',
    deadline_3days: 'G16',
    deadline_today: 'G16',
    grant_renewals: 'G18',
    vex: 'G23',
    free_space: 'G20',
    update_ready: 'G21',
  };
  /** 知らせの名（鍵の `notice.` の後ろ）。`kind` は区分（`backup`・`info` 等）で、文言と行き先は名で引く。 */
  function name(n: NoticeItem): string {
    return n.key.replace(/^notice\./, '');
  }
  async function open(n: NoticeItem) {
    await commands.mark_read(n.id);
    await load();
    const dest = DEST[name(n)];
    if (dest) {
      const detail = (n.detail ?? {}) as Record<string, unknown>;
      router.go(dest, { case: detail.case_id, work: detail.work_id });
    }
  }
  function args(n: NoticeItem): Record<string, unknown> {
    const d = (n.detail ?? {}) as Record<string, unknown>;
    return {
      ...d,
      n: d.count ?? d.n ?? '',
      version: d.version ?? '',
      // 日付は知らせの `date`（規約の変わる日等）か detail の `date`
      date: (d.date ?? n.date) ? formatDate(store.lang, String(d.date ?? n.date), { dateOnly: true }) : '',
    };
  }
</script>

<section aria-labelledby="g21-title">
  <h1 id="g21-title">{t('g21.title')}</h1>
  {#if store.updateReady}
    <div class="card" role="status">
      <p>{t('notice.update_ready.text', { version: store.updateReady })}</p>
      <p class="note">{t('g21.update_on_close')}</p>
    </div>
  {/if}
  {#if store.appState === 'below_minimum_version'}
    <div class="card" role="alert"><p>{t('g21.below_minimum')}</p></div>
  {/if}
  {#if store.notices.length === 0}<p class="note">{t('g21.empty')}</p>{/if}
  <ul>
    {#each store.notices as n (n.id)}
      <li>
        <button
          class="notice"
          class:unread={!n.read}
          onclick={() => open(n)}
          aria-label={`${n.read ? '' : t('g21.unread') + ' '}${t(`notice.${name(n)}.text`, args(n))}`}
        >
          <span class="dot" aria-hidden="true">{n.read ? '' : '●'}</span>
          <span class="col">
            <span class="kind">{t(`notice_kind.${name(n)}`)}</span>
            <span
              >{t(`notice.${name(n)}.text`, args(n))}{#if n.number}
                <span class="note">{n.number}</span>{/if}</span
            >
            <span class="note">{formatDate(store.lang, n.date, { dateOnly: true })}</span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
  <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
</section>

<style>
  ul {
    list-style: none;
    padding: 0;
  }
  .notice {
    display: flex;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--target);
    text-align: left;
    background: var(--c-surface);
    border: 0;
    border-bottom: 1px solid var(--c-border);
    color: inherit;
    font: inherit;
    cursor: pointer;
    padding: var(--sp-2) var(--sp-3);
  }
  .unread {
    font-weight: 700;
  }
  .dot {
    color: var(--c-primary);
    width: 1em;
  }
  .kind {
    font-size: var(--fs-note);
    color: var(--c-muted);
  }
</style>
