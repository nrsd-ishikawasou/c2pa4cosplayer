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
  import { announce } from '$lib/announce.svelte';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type NoticeItem = T.app_client.notices.NoticeItem;
  type VexRow = T.app_client.notices.VexRow;
  import { NOTICE_LINK, noticeName, noticeTarget } from '$lib/notices';
  import type { ScreenProps } from './index';
  import VexRows from '$components/VexRows.svelte';
  import Button from '$components/Button.svelte';
  import { restartForUpdate } from '$lib/update';
  let { router }: ScreenProps = $props();
  /** 規約の変更の行に添える変更点（規約の前付けの要約。無ければ出さない。項16）。 */
  let termsSummary = $state<string | null>(null);
  async function load() {
    store.notices = await commands.notices();
    if (termsSummary === null && store.notices.some((n) => n.key === 'notice.terms_changed'))
      termsSummary = (await commands.get_terms().catch(() => null))?.summary ?? null;
  }
  onMount(load);
  /** 開いて示す知らせ（参照情報の本文、VEX の行。ui の段1設計 決め59、段2設計 項16）。 */
  const EXPAND = ['reference', 'vex', 'app_updated'];
  let expanded = $state<string | null>(null);
  /** 知らせの名（鍵の `notice.` の後ろ）。`kind` は区分（`backup`・`info` 等）で、文言と行き先は名で引く。 */
  function name(n: NoticeItem): string {
    return noticeName(n.key);
  }
  function detailOf(n: NoticeItem): Record<string, unknown> {
    return (n.detail ?? {}) as Record<string, unknown>;
  }
  /** 参照情報の3言語の字句から画面の言語の物（無ければ日本語・英語）。中身は文字として描く（第1章 6.2）。 */
  function langText(v: unknown): string {
    if (!v || typeof v !== 'object') return '';
    const o = v as Record<string, unknown>;
    return String(o[store.lang] ?? o.ja ?? o.en ?? '');
  }
  function rowText(n: NoticeItem): string {
    if (name(n) === 'reference') return langText(detailOf(n).title) || t('notice.reference.text');
    return t(`notice.${name(n)}.text`, args(n));
  }
  function vexRows(n: NoticeItem): VexRow[] {
    const r = detailOf(n).rows;
    return Array.isArray(r) ? (r as VexRow[]) : [];
  }
  /** 新しい版の変更点（中心が CHANGELOG から利用者の言語で選んだ見出しと行。ui の決め173）。 */
  function changeGroups(n: NoticeItem): { heading: string; items: string[] }[] {
    const c = detailOf(n).changes;
    if (!Array.isArray(c)) return [];
    return c
      .filter((g): g is Record<string, unknown> => !!g && typeof g === 'object')
      .map((g) => ({
        heading: String(g.heading ?? ''),
        items: Array.isArray(g.items) ? g.items.map(String) : [],
      }));
  }
  async function open(n: NoticeItem) {
    await commands.mark_read(n.id);
    await load();
    if (EXPAND.includes(name(n))) {
      expanded = expanded === n.id ? null : n.id;
      return;
    }
    // 移る先は帯の「開く」と同じ表（拡張の記録は既読で行が消え、G-14 を記録と URL を入れて開く。ui の決め73・115）
    const target = noticeTarget(name(n), detailOf(n));
    const link = NOTICE_LINK[name(n)]?.(store.lang);
    if (target) router.go(...target);
    else if (link) await commands.open_url(link);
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
    <div class="card">
      <div use:announce>
        <p>{t('notice.update_ready.text', { version: store.updateReady })}</p>
        <p class="note">{t('g21.update_on_close')}</p>
      </div>
      <!-- 上端と同じ「今すぐ再起動して更新」。一括処理・登録・控えの作成の途中は押せない（第10章 3.5、第9章 DD-9-5。決め103 (c)） -->
      <Button onclick={restartForUpdate} disabled={!!store.busy}>{t('g21.restart_now')}</Button>
    </div>
  {/if}
  {#if store.appState === 'below_minimum_version'}
    <div class="card" use:announce={'alert'}><p>{t('g21.below_minimum')}</p></div>
  {/if}
  {#if store.notices.length === 0}<p class="note">{t('g21.empty')}</p>{/if}
  <ul>
    {#each store.notices as n (n.id)}
      <li>
        <button
          class="notice"
          class:unread={!n.read}
          onclick={() => open(n)}
          aria-expanded={EXPAND.includes(name(n)) ? expanded === n.id : undefined}
        >
          <!-- 名は見える字の全部（種類・本文・番号・日付）から取り、未読は目に見えない字で頭に（WCAG 2.5.3 名に見える字。
               aria-label で本文だけを名にしていた。ui の決め191） -->
          {#if !n.read}<span class="visually-hidden">{t('g21.unread')}</span>{/if}
          <span class="dot" aria-hidden="true">{n.read ? '' : '●'}</span>
          <span class="col">
            <span class="kind">{t(`notice_kind.${name(n)}`)}</span>
            <span
              >{rowText(n)}{#if n.number}
                <span class="note">{n.number}</span>{/if}</span
            >
            {#if name(n) === 'terms_changed' && termsSummary}<span
                class="note changes"
                data-testid="g21-terms-summary">{termsSummary}</span
              >{/if}
            <span class="note">{formatDate(store.lang, n.date, { dateOnly: true })}</span>
          </span>
        </button>
        {#if expanded === n.id && name(n) === 'reference'}
          <div class="body" data-testid="g21-body">{langText(detailOf(n).body)}</div>
        {:else if expanded === n.id && name(n) === 'vex'}
          <div class="body" data-testid="g21-vex">
            <VexRows rows={vexRows(n)} />
            <Button variant="link" onclick={() => router.go('G23')}>{t('g23.title')}</Button>
          </div>
        {:else if expanded === n.id && name(n) === 'app_updated'}
          <div class="body" data-testid="g21-changes">
            {#each changeGroups(n) as g, i (i)}
              <h3>{g.heading}</h3>
              <ul>
                {#each g.items as item, j (j)}
                  <li>{item}</li>
                {/each}
              </ul>
            {/each}
          </div>
        {/if}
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
  .changes {
    white-space: pre-wrap;
  }
  .body {
    white-space: pre-wrap;
    padding: var(--sp-2) var(--sp-3) var(--sp-3) calc(var(--sp-3) * 2);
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
