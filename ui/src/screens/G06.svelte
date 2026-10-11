<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-06 控えから戻す（第10章 3.5、第8章 5.3）。ファイル（ドラッグ可）、合言葉、緊急キット、引き継ぎとして開く。
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type MergePolicy = T.core_backup.reader.MergePolicy;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  let path = $state('');
  let mode = $state<string>('passphrase');
  let secret = $state('');
  let failure = $state<string | null>(null);
  let result = $state<Record<string, unknown> | null>(null);
  let askReplace = $state(false);
  let busy = $state(false);

  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G06') && d.paths[0]) {
      path = d.paths[0];
      store.dropped = null;
    }
  });

  async function pick() {
    const f = await commands.pick_files(['nrsdbak', 'zip']);
    if (f[0]) path = f[0];
  }
  async function readQr() {
    const f = await commands.pick_files(['png', 'jpg', 'jpeg']);
    if (f[0]) secret = await commands.decode_recovery_qr(f[0]);
  }
  async function restore(merge: MergePolicy | null = null) {
    failure = null;
    busy = true;
    try {
      if (mode === 'successor') {
        result = (await commands.open_as_successor(path, secret)) as Record<string, unknown>;
      } else {
        const s =
          mode === 'passphrase'
            ? { kind: 'passphrase' as const, value: secret }
            : { kind: 'recovery_key' as const, value: secret };
        result = (await commands.restore_backup(path, s, merge)) as Record<string, unknown>;
      }
      const st = await commands.get_startup_state();
      store.startup = st;
    } catch (e) {
      const n = e instanceof AppError ? e.number : 'BAK-000';
      // 個人のルートが違う（別の人の控え）：置き換えるかやめる（第8章 5.3）
      if (n === 'BAK-006' && merge === null) askReplace = true;
      else failure = n;
    } finally {
      busy = false;
    }
  }
  function next() {
    if (store.appState === 'before_first_run') router.replace('G02');
    else router.replace('G07');
  }
</script>

<section aria-labelledby="g06-title">
  <h1 id="g06-title">{t('g06.title')}</h1>
  <div class="drop card" aria-label={t('g06.drop_hint')}>
    <p>{t('g06.drop_hint')}</p>
    <div class="row">
      <Button onclick={pick}>{t('g06.choose_file')}</Button>
      <span class="note">{path || t('g06.no_file')}</span>
    </div>
  </div>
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
  {#if mode === 'passphrase'}
    <Field id="rs-pp" type="password" label={t('g06.passphrase')} bind:value={secret} />
  {:else}
    <Field id="rs-key" label={t('g06.recovery_key')} help={t('g06.recovery_key_help')} bind:value={secret} />
    <Button onclick={readQr}>{t('g06.read_qr')}</Button>
  {/if}
  {#if failure}<ErrorView number={failure} />{/if}
  {#if result}
    <div class="card" role="status">
      <p>{t('g06.done', { count: Number(result.imported ?? result.rows ?? 0) })}</p>
      {#if Array.isArray(result.rejected) && result.rejected.length}
        <p class="note">{t('g06.rejected', { count: result.rejected.length })}</p>
      {/if}
      <Button variant="primary" onclick={next}>{t('common.next')}</Button>
    </div>
  {:else}
    <div class="row">
      <Button variant="primary" {busy} disabled={!path || !secret} onclick={() => restore()}
        >{mode === 'successor' ? t('g06.open_successor') : t('g06.restore')}</Button
      >
      <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
    </div>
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
</section>

<style>
  .drop {
    border: 2px dashed var(--c-border);
    margin-bottom: var(--sp-4);
  }
</style>
