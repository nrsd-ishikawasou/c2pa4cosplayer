<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-06 控えから戻す（第10章 3.5、第8章 5.3・5.5、第1章 13）。戻したい時点の控え（ドラッグ可）、合言葉、緊急キット。
  // 選んだ控えと同じ場所の全体と差分を順に当てる（core-backup の段1設計 決め23）。引き継ぎは別の窓・別の置き場で
  // 開く（決め31）：本人のアプリは窓を起動し、前に開いた引き継ぎを一覧する。引き継ぎの窓では控えと回復の鍵で開く。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { err, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type MergePolicy = T.core_backup.reader.MergePolicy;
  type SuccessorEntry = T.app_client.commands.backup.SuccessorEntry;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const successorWindow = $derived(store.startup?.successor_instance ?? false);
  let path = $state('');
  let mode = $state<string>('passphrase');
  let secret = $state('');
  let failure = $state<string | null>(null);
  /** 利用者が取り消した（BAK-015。誤りの画面にしない。core-backup の段1設計 決め43）。 */
  let cancelled = $state(false);
  let result = $state<Record<string, unknown> | null>(null);
  /** 確かめに通らなかった記録の一覧（連鎖、行（連鎖 #番号）、読めなかった記録。第8章 5.3 の7。ui の決め103 (a)）。 */
  function rejectedOf(r: Record<string, unknown>): string[] {
    const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
    return [
      ...list(r.rejected_streams).map(String),
      ...list(r.rows_rejected).map((x) => (Array.isArray(x) ? `${x[0]} #${x[1]}` : String(x))),
      ...list(r.rejected_files).map(String),
    ];
  }
  let askReplace = $state(false);
  let gap = $state<number | null>(null);
  let busy = $state(false);
  let successors = $state<SuccessorEntry[]>([]);
  let opened = $state<string | null>(null);
  let removing = $state<string | null>(null);

  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G06') && d.paths[0]) {
      path = d.paths[0];
      store.dropped = null;
    }
  });

  async function loadSuccessors() {
    if (!successorWindow) successors = await commands.list_successors();
  }
  onMount(loadSuccessors);

  async function pick() {
    const f = await commands.pick_files(['nrsdbak', 'zip']);
    if (f[0]) path = f[0];
  }
  async function readQr() {
    const f = await commands.pick_files(['png', 'jpg', 'jpeg']);
    if (f[0]) secret = await commands.decode_recovery_qr(f[0]);
  }
  /** BAK-010 の欠けた差分の番号（エラーの引数）。 */
  function missingSeq(e: AppError): number | null {
    const a = e.args[0] as unknown;
    if (typeof a === 'number') return a;
    if (a && typeof a === 'object' && 'Number' in a) return Number((a as { Number: number }).Number);
    return null;
  }
  async function restore(merge: MergePolicy | null = null, stopAtGap = false) {
    failure = null;
    cancelled = false;
    gap = null;
    busy = true;
    // 進みの表示に取り消しの釦を出す（App の Progress。決め43）
    store.busy = 'restore';
    try {
      if (successorWindow) {
        result = (await commands.open_as_successor(path, secret)) as Record<string, unknown>;
      } else {
        const s =
          mode === 'passphrase'
            ? { kind: 'passphrase' as const, value: secret }
            : { kind: 'recovery_key' as const, value: secret };
        result = (await commands.restore_backup(path, s, merge, stopAtGap)) as Record<string, unknown>;
      }
      const st = await commands.get_startup_state();
      store.startup = st;
    } catch (e) {
      const n = e instanceof AppError ? e.number : 'BAK-000';
      // 個人のルートが違う（別の人の控え）：今の記録の控えを作ってから置き換えるか、やめる（第8章 5.3）
      if (n === 'BAK-015') cancelled = true;
      else if (n === 'BAK-007' && merge === null && !successorWindow) askReplace = true;
      // 差分の連なりに欠け：何も当てていない。欠けの手前までで戻すかを選ぶ（第8章 5.1）
      else if (n === 'BAK-010' && e instanceof AppError && !successorWindow) {
        gap = missingSeq(e) ?? 0;
        failure = n;
      } else failure = n;
    } finally {
      busy = false;
      store.busy = null;
    }
  }
  async function openSuccessor(name: string | null) {
    failure = null;
    try {
      opened = await commands.open_successor_window(name);
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'BAK-000';
    }
  }
  function next() {
    if (store.appState === 'before_first_run') router.replace('G02');
    else router.replace('G07');
  }
</script>

<section aria-labelledby="g06-title">
  <h1 id="g06-title">{t('g06.title')}</h1>
  {#if !successorWindow}
    <Choice
      kind="radio"
      name="mode"
      legend={t('g06.mode')}
      options={[
        { value: 'passphrase', label: t('g06.mode_passphrase') },
        { value: 'recovery', label: t('g06.mode_recovery'), help: t('g06.mode_recovery_help') },
        { value: 'successor', label: t('g06.mode_successor'), help: t('g06.mode_successor_help') },
      ]}
      bind:value={mode}
    />
  {:else}
    <p class="note">{t('g06.successor_window_help')}</p>
  {/if}
  {#if mode === 'successor' && !successorWindow}
    <div class="card">
      <p>{t('g06.successor_separate')}</p>
      <Button variant="primary" onclick={() => openSuccessor(null)}>{t('g06.successor_open_new')}</Button>
      {#if opened}<p use:announce>{t('g06.successor_opened')}</p>{/if}
      <h2>{t('g06.successor_list_title')}</h2>
      {#if successors.length === 0}<p class="note">{t('g06.successor_none')}</p>{/if}
      <ul>
        {#each successors as s (s.name)}
          <li class="row">
            <span class="grow"
              >{s.notice_code ?? s.name}
              {#if s.opened_at}<span class="note">
                  {sep()}{formatDate(store.lang, s.opened_at, { dateOnly: true })}</span
                >{/if}</span
            >
            <Button onclick={() => openSuccessor(s.name)}>{t('g06.successor_reopen')}</Button>
            <Button onclick={() => (removing = s.name)}>{t('common.remove')}</Button>
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <div class="drop card" aria-label={t('g06.drop_hint')}>
      <p>{t('g06.drop_hint')}</p>
      <div class="row">
        <Button onclick={pick}>{t('g06.choose_file')}</Button>
        <span class="note">{path || t('g06.no_file')}</span>
      </div>
    </div>
    {#if mode === 'passphrase' && !successorWindow}
      <Field
        id="rs-pp"
        type="password"
        autocomplete="current-password"
        label={t('g06.passphrase')}
        bind:value={secret}
      />
    {:else}
      <Field
        id="rs-key"
        label={t('g06.recovery_key')}
        help={t('g06.recovery_key_help')}
        bind:value={secret}
      />
      <Button onclick={readQr}>{t('g06.read_qr')}</Button>
    {/if}
    {#if failure}<ErrorView number={failure} />{/if}
    {#if cancelled}
      <p use:announce data-testid="restore-cancelled">{t('err.BAK-015.what')} {t('err.BAK-015.safe')}</p>
    {/if}
    {#if gap !== null}
      <div class="card">
        <p use:announce>{t('g06.gap', { n: gap })}</p>
        <Button onclick={() => restore(null, true)}>{t('g06.restore_until_gap')}</Button>
      </div>
    {/if}
    {#if result}
      {@const rejected = rejectedOf(result)}
      <div class="card">
        <!-- 知らせの文だけを告げる（断った行の一覧とボタンは読ませない。ui の決め199 の LR2） -->
        <div use:announce>
          <p>{t('g06.done', { count: Number(result.rows_added ?? 0) })}</p>
          {#if rejected.length}<p class="note">{t('g06.rejected', { count: rejected.length })}</p>{/if}
          <!-- 控えの身元を入れなかった理由（台帳の AUT-013・014。知らせと同じ番号の文。ui の決め103 (a)） -->
          {#if typeof result.identity_error === 'string'}<p class="warn">
              {err(result.identity_error).what}
            </p>{/if}
        </div>
        {#if rejected.length}
          <ul data-testid="g06-rejected">
            {#each rejected as r, i (i)}<li lang="en">{r}</li>{/each}
          </ul>
        {/if}
        <Button variant="primary" onclick={next}>{t('common.next')}</Button>
      </div>
    {:else}
      <div class="row">
        <Button variant="primary" {busy} disabled={!path || !secret} onclick={() => restore()}
          >{successorWindow ? t('g06.open_successor') : t('g06.restore')}</Button
        >
        <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
      </div>
    {/if}
  {/if}
  <ConfirmDialog
    open={askReplace}
    title={t('dialog.replace_backup.title')}
    body={t('dialog.replace_backup.body')}
    actions={[{ value: 'replace', label: t('dialog.replace_backup.replace') }]}
    onchoose={(v) => {
      askReplace = false;
      if (v === 'replace') restore('replace_after_backup');
    }}
  />
  <ConfirmDialog
    open={removing !== null}
    title={t('dialog.remove_successor.title')}
    body={t('dialog.remove_successor.body')}
    actions={[{ value: 'remove', label: t('common.remove') }]}
    onchoose={async (v) => {
      const name = removing;
      removing = null;
      if (v === 'remove' && name) {
        await commands.remove_successor(name);
        await loadSuccessors();
      }
    }}
  />
</section>

<style>
  .drop {
    border: 2px dashed var(--c-border);
    margin-bottom: var(--sp-4);
  }
  ul {
    list-style: none;
    padding: 0;
  }
  .warn {
    color: var(--c-warn);
  }
</style>
