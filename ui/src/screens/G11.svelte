<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-11 書き出し：実行と結果（第10章 3.5、第3章 9・10・10.3、第4章 14）。確かめ、進み、結果、失敗、識別番号、残り方。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { colon, paren, t, presetLabel } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatList } from '$lib/format';
  import type { T } from '$lib/bindings';
  type ExportResult = T.app_client.commands.exporting.ExportResult;
  type PrecheckView = T.app_client.commands.exporting.PrecheckView;
  type PresetId = T.core_work.presets.PresetId;
  type SessionView = T.app_client.commands.exporting.SessionView;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Mascot from '$components/Mascot.svelte';
  let { router }: ScreenProps = $props();
  const sessionId = $derived(router.params.session as string);
  /** 書き出し先：画面の引数 → 作業の記録（続きから）→ ここで選ぶ（ui の段1設計 決め71、段2設計 項24・UG9・UG10）。
   *  記録の書き出し先を範囲に足すのは中心の `open_session`（作業を読む時）なので、決めるのはその戻りの後。 */
  let dest = $state<string | null>(null);
  let session = $state<SessionView | null>(null);
  let pre = $state<PrecheckView | null>(null);
  let result = $state<ExportResult | null>(null);
  let started = $state(false);
  let failure = $state<string | null>(null);
  /** 投稿先ごとの残り方の案内（第3章 10.3）：型ごとに1行。名は presetLabel（決め84）。 */
  let residual = $state<{ p: PresetId; v: boolean | null }[]>([]);
  let copied = $state(false);
  let timer: ReturnType<typeof setInterval> | null = null;

  async function init() {
    session = await commands.open_session(sessionId);
    dest = (router.params.dest as string | undefined) || session.dest || null;
    if (dest) pre = await commands.precheck(sessionId, dest);
    for (const p of session.presets) {
      const v = await commands.platform_residual(p as PresetId).catch(() => null);
      residual.push({ p: p as PresetId, v });
    }
  }
  onMount(() => {
    init();
    return () => {
      if (timer) clearInterval(timer);
    };
  });

  /** 書き出し先の無い作業（2026-12-11 より前に作った物）は選ばせ、選んだ値で前の確かめを引き直す（UG10）。 */
  async function chooseDest() {
    const d = await commands.pick_folder();
    if (!d) return;
    dest = d;
    pre = await commands.precheck(sessionId, d);
  }
  async function start() {
    failure = null;
    if (!dest) return;
    try {
      store.busy = 'export';
      started = true;
      await commands.start_export(sessionId, dest);
      timer = setInterval(async () => {
        result = await commands.export_result(sessionId);
        if (!result.running) {
          if (timer) clearInterval(timer);
          timer = null;
          store.busy = null;
        }
      }, 1000);
    } catch (e) {
      store.busy = null;
      started = false;
      failure = e instanceof AppError ? e.number : 'SIG-000';
    }
  }
  function backToFix() {
    if (router.params.single)
      router.go('G25', { target: { kind: 'session', id: sessionId, photo: 0 }, from: 'G11' });
    else router.replace('G09', { ...router.params });
  }
  async function copyIds() {
    if (!result) return;
    await navigator.clipboard.writeText(result.exported.map(([, , id]) => id).join('\n'));
    copied = true;
  }
  const uniqueFailures = $derived(Array.from(new Set((result?.failures ?? []).map((f) => f.number))));
  /** 番号ごとの失敗の理由（読み戻しのどの確かめか等。重ねない。ui の決め108、app-client の決め103）。 */
  function detailsOf(n: string): string | null {
    const d = Array.from(
      new Set(
        (result?.failures ?? []).filter((f) => f.number === n && f.detail).map((f) => f.detail as string),
      ),
    );
    return d.length ? formatList(store.lang, d) : null;
  }
  // 処理の一覧の知らせ（位置情報を消した等。第3章 2・8.4。core-sign の段2設計 B1）
  const uniqueNotes = $derived(Array.from(new Set((result?.notes ?? []).map((n) => n.key))));
</script>

<section aria-labelledby="g11-title">
  <h1 id="g11-title">{t('g11.title')}</h1>
  {#if session && !dest && !started}
    <div class="card" data-testid="g11-no-dest">
      <p>{t('g11.choose_dest_note')}</p>
      <Button variant="primary" testid="g11-choose-dest" onclick={chooseDest}>{t('g11.choose_dest')}</Button>
    </div>
  {/if}
  {#if dest && !started}<p class="note" data-testid="g11-dest">{t('g11.dest', { path: dest })}</p>{/if}
  {#if pre && !started}
    <div class="card">
      <h2>{t('g11.precheck')}</h2>
      {#if pre.issues.length === 0}<p>{t('g11.precheck_ok')}</p>{/if}
      <ul>
        <!-- 種類の文言と写真の番号（1から）。番号を鍵にする（決め83） -->
        {#each pre.issues as i, n (n)}<li>
            {t(`g11.issue.${i.kind}`)}{#if i.photos.length}{paren(
                formatList(
                  store.lang,
                  i.photos.map((p) => String(p + 1)),
                ),
              )}{/if}
          </li>{/each}
      </ul>
      {#if pre.stop20}<p class="warn">{t('notice.root_20y.text')}</p>{/if}
      {#if pre.grant_revoked}<p class="warn">{t('g11.grant_revoked')}</p>{/if}
      {#if pre.grant_mismatch.length}<p class="warn">
          {t('g11.grant_mismatch', {
            n: pre.grant_mismatch.length,
            photos: pre.grant_mismatch.map((i) => i + 1).join(', '),
          })}
        </p>{/if}
      <!-- 始めない時の理由はエラーの型で（第10章 6.3。何が起きたか・無事か・次にすること・番号。ui の決め159） -->
      {#if pre.refuse}<ErrorView number={pre.refuse} />{/if}
      <div class="row">
        {#if pre.issues.length}<Button onclick={backToFix}>{t('g11.back_to_fix')}</Button>{/if}
        <!-- 書き出し先の問題（空き・原本と同じフォルダー）は、ここで選び直して確かめを引き直す（台帳 STO-006・INP-027） -->
        {#if pre.refuse === 'STO-006' || pre.refuse === 'INP-027'}<Button
            testid="g11-rechoose-dest"
            onclick={chooseDest}>{t('g11.choose_dest')}</Button
          >{/if}
        <Button variant="primary" testid="g11-start" disabled={!pre.can_start || !dest} onclick={start}
          >{t('g11.start')}</Button
        >
      </div>
    </div>
  {/if}
  {#if failure}<ErrorView number={failure} withMascot />{/if}
  {#if result && !result.running}
    {#if !result.running}
      <Mascot
        mood={result.failures.length ? 'troubled' : 'happy'}
        line={result.failures.length
          ? t('g11.done_with_failures', { ok: result.exported.length, ng: result.failures.length })
          : t('g11.done', { n: result.exported.length })}
      />
      {#if result.pending_timestamps}<p
          class="note"
          data-testid="g11-pending"
          data-value={result.pending_timestamps}
        >
          {t('g11.pending_timestamps', { n: result.pending_timestamps })}
        </p>{/if}
      {#if result.finish_failures.length}<p class="warn">
          {t('g11.finish_failed', { numbers: result.finish_failures.join(', ') })}
        </p>{/if}
    {/if}
    {#each uniqueFailures as n (n)}
      <ErrorView number={n} detail={detailsOf(n)} />
      <p class="note">
        {t('g11.failed_photos', {
          list: result.failures
            .filter((f) => f.number === n)
            .map((f) => f.photo + 1)
            .join(', '),
        })}
      </p>
    {/each}
    {#each uniqueNotes as k (k)}
      <p class="note" data-testid="g11-note">
        {t('g11.note_photos', {
          note: t(k),
          list: (result.notes ?? [])
            .filter((x) => x.key === k)
            .map((x) => x.photo + 1)
            .join(', '),
        })}
      </p>
    {/each}
    <div class="card">
      <h2 data-testid="g11-output">{t('g11.output')}</h2>
      {#each result.output_dirs as d (d)}
        <div class="row">
          <span class="grow note path" data-testid="g11-output-dir">{d}</span><Button
            onclick={() => commands.open_output_folder(d)}>{t('g11.open_folder')}</Button
          >
        </div>
      {/each}
      <h2>{t('g11.ids')}</h2>
      <ul class="ids" lang="en" data-testid="g11-ids">
        <!-- 型は境界の型（自分で決めた型は物）なので番号を鍵にする（決め84） -->
        {#each result.exported as [, preset, id], n (n)}<li>
            {id} <span class="note">({presetLabel(preset)})</span>
          </li>{/each}
      </ul>
      <Button onclick={copyIds}>{t('common.copy')}</Button>{#if copied}<span use:announce
          >{t('common.copied')}</span
        >{/if}
    </div>
    <div class="card">
      <h2>{t('g11.residual_title')}</h2>
      {#each residual as r, n (n)}
        <p>
          {presetLabel(r.p)}{colon()}{r.v === true
            ? t('g11.residual_keeps')
            : r.v === false
              ? t('g11.residual_lost')
              : t('g11.residual_unknown')}
        </p>
      {/each}
    </div>
    {#if !result.running}
      <div class="row">
        <Button variant="primary" onclick={() => router.replace('G07')}>{t('nav.home')}</Button>
        <Button onclick={() => router.replace('G12')}>{t('nav.works')}</Button>
      </div>
    {/if}
  {:else if started}
    <p use:announce>{t('g11.running')}</p>
    <!-- ここまでに失敗した数（第3章 9 の進捗の表示。決め141） -->
    {#if result?.failures.length}<p class="warn" data-testid="g11-running-failures">
        {t('g11.running_failures', { n: result.failures.length })}
      </p>{/if}
  {/if}
</section>

<style>
  .warn {
    color: var(--c-warn);
  }
  .ids {
    font-family: ui-monospace, monospace;
  }
</style>
