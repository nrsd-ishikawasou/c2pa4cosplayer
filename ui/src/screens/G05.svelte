<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-05 控えを作る（画面の題は「バックアップ」。第10章 3.5、第8章 5.1・5.2・5.5・5.6）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatBytes, formatDate } from '$lib/format';
  import { destLabel, stampDate } from '$lib/backup';
  import type { T } from '$lib/bindings';
  type DestinationsView = T.app_client.commands.backup.DestinationsView;
  type Detected = T.core_backup.destinations.Detected;
  type Strength = T.core_backup.passphrase.Strength;
  type OriginalsEstimate = T.core_backup.writer.OriginalsEstimate;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Rule321 from '$components/Rule321.svelte';
  import { LOCALE } from '$lib/i18n';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const readOnly = $derived(store.appState === 'below_minimum_version');
  let view = $state<DestinationsView | null>(null);
  let passphrase = $state('');
  let passphrase2 = $state('');
  let strength = $state<Strength | null>(null);
  let includeOriginals = $state(true);
  let askOriginals = $state(false);
  /** 初回の控えに入れる原本の見積もり（窓の文の数と大きさ。ui の決め90）。 */
  let estimate = $state<OriginalsEstimate | null>(null);
  let failure = $state<string | null>(null);
  /** 利用者が取り消した（BAK-015。誤りの画面にしない。core-backup の段1設計 決め43）。 */
  let cancelled = $state(false);
  let recoverySecret = $state<string | null>(null);
  /** 完了：書いた置き場の名と作った日時（第10章 3.5 の G-05「完了（保存先と作った日時）」。ui の決め102 (b)）。 */
  let done = $state<{ at: string; dests: string[] } | null>(null);
  let upToDate = $state(false);
  let samePc = $state(false);
  let unlockPass = $state('');

  function baseName(p: string): string {
    return p.split(/[\\/]/).pop() ?? p;
  }
  // 別の端末で回復の鍵を作り直した等で、この PC に鍵が無い時（BAK-013。core-backup の段1設計 決め33）
  async function unlock() {
    failure = null;
    try {
      await commands.unlock_backup_key(unlockPass);
      unlockPass = '';
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'BAK-000';
    }
  }

  async function load() {
    view = await commands.backup_destinations();
  }
  onMount(load);

  async function addDetected(d: Detected) {
    const { path, ...kind } = d;
    const r = await commands.add_destination(kind, path);
    if (r.recovery_secret) recoverySecret = r.recovery_secret;
    await load();
  }
  async function addFolder() {
    const p = await commands.pick_folder();
    if (!p) return;
    samePc = true;
    const r = await commands.add_destination({ kind: 'cloud_folder', provider: 'folder' }, p);
    if (r.recovery_secret) recoverySecret = r.recovery_secret;
    await load();
  }
  async function checkStrength() {
    strength = passphrase ? await commands.check_passphrase(passphrase) : null;
  }
  async function printKit() {
    const p = await commands.emergency_kit();
    await commands.open_url(p);
    await load();
  }
  async function backupNow(confirmedOriginals = false) {
    failure = null;
    cancelled = false;
    if (!view?.configured.length) return;
    if (passphrase !== passphrase2) {
      failure = null;
      strength = { accepted: false, reasons: ['weak'], score: 0, crack_time_secs: 0 };
      return;
    }
    // 原本を入れる置き場（Cloud の同期フォルダーでない物）にまだ控えが無く、原本が1つ以上ある時だけ問う（第8章 5.5、
    // 第10章 3.6。ui の決め90）
    const firstForOriginals = view.configured.some(
      (c) => c.dest.kind !== 'cloud_folder' && c.backups.length === 0,
    );
    if (includeOriginals && !confirmedOriginals && firstForOriginals) {
      const est = await commands.backup_originals_estimate();
      if (est.count > 0) {
        estimate = est;
        askOriginals = true;
        return;
      }
    }
    try {
      store.busy = 'backup';
      await commands.set_backup_options(includeOriginals);
      const written: string[] = [];
      for (const c of view.configured) {
        const r = await commands.create_backup(c.dest.id, passphrase || null);
        if (r.kind === 'written') written.push(destLabel(c.dest));
      }
      await commands.set_backup_schedule(true);
      // 変わった物が無ければ書かない（控えは最新。決め29）
      upToDate = written.length === 0;
      done = written.length ? { at: new Date().toISOString(), dests: written } : null;
      await load();
    } catch (e) {
      const n = e instanceof AppError ? e.number : 'BAK-000';
      if (n === 'BAK-015') cancelled = true;
      else failure = n;
    } finally {
      store.busy = null;
    }
  }
</script>

<section aria-labelledby="g05-title">
  <h1 id="g05-title">{t('g05.title')}</h1>
  <p>{t('g05.intro')}</p>
  <div class="card">
    <h2>{t('g05.destinations')}</h2>
    <p class="note">{t('g05.rule_321')}</p>
    <Rule321 />
    {#if view}
      <ul>
        {#each view.configured as c (c.dest.id)}
          <li class="row">
            <span class="grow"
              >{destLabel(c.dest)} <span class="note path">{c.dest.path}</span>
              <!-- 最後に作った日（第10章 3.1 の G-05。控えの名の地方時。ui の決め102 (c)） -->
              {#if c.backups.length}{@const last = stampDate(
                  c.backups[c.backups.length - 1]!.stamp,
                )}{#if last}<span class="note">
                    {sep()}{t('g05.last_created', { date: formatDate(store.lang, last) })}</span
                  >{/if}{/if}
              {#if c.last_verified}<span class="note">
                  {sep()}{t('g05.last_verified', { date: formatDate(store.lang, c.last_verified) })}</span
                >{/if}
              {#if !c.reachable}<span class="warn"> {sep()}{t('g05.unreachable')}</span>{/if}
              {#if c.prunable}<span class="note">
                  {sep()}{t('g05.prunable', { name: baseName(c.prunable) })}</span
                >{/if}
            </span>
            <Button
              disabled={readOnly}
              onclick={async () => {
                await commands.remove_destination(c.dest.id);
                await load();
              }}>{t('common.remove')}</Button
            >
          </li>
        {/each}
      </ul>
      <h3>{t('g05.detected')}</h3>
      {#if view.detected.length === 0}<p class="note">{t('g05.none_detected')}</p>{/if}
      <ul>
        {#each view.detected as d, i (i)}
          <li class="row">
            <span class="grow">{destLabel(d)} <span class="note path">{d.path}</span></span><Button
              disabled={readOnly}
              onclick={() => addDetected(d)}>{t('common.add')}</Button
            >
          </li>
        {/each}
      </ul>
      <Button disabled={readOnly} onclick={addFolder}>{t('g05.choose_folder')}</Button>
      {#if samePc}<p class="warn">{t('g05.same_pc_warning')}</p>{/if}
    {/if}
  </div>
  {#if view?.needs_unlock}
    <div class="card">
      <h2>{t('g05.unlock_title')}</h2>
      <p class="note">{t('g05.unlock_help')}</p>
      <Field
        id="bk-unlock"
        type="password"
        autocomplete="current-password"
        label={t('g05.passphrase')}
        bind:value={unlockPass}
      />
      <Button disabled={!unlockPass || readOnly} onclick={unlock}>{t('g05.unlock_button')}</Button>
    </div>
  {/if}
  <div class="card">
    <h2>{t('g05.kit')}</h2>
    <p class="note">{t('g05.kit_help')}</p>
    {#if recoverySecret}
      <p class="warn">{t('g05.recovery_secret_once')}</p>
      <p class="code" lang="en">{recoverySecret}</p>
    {/if}
    <Button disabled={!view?.has_recovery_key} onclick={printKit}>{t('g05.print_kit')}</Button>
    {#if view?.has_kit}<span class="note">{t('g05.kit_printed')}</span>{/if}
  </div>
  <div class="card">
    <h2>{t('g05.passphrase_title')}</h2>
    <Field
      id="bk-pp"
      type="password"
      autocomplete="new-password"
      label={t('g05.passphrase')}
      help={t('g05.passphrase_help')}
      required
      bind:value={passphrase}
      oninput={checkStrength}
      error={strength && !strength.accepted ? t(`g05.weak_${strength.reasons[0] ?? 'weak'}`) : null}
    />
    <!-- 推定した解読の時間の目安は、受け付けるかに依らず示す（第8章 5.2 の1、台帳 BAK-002。ui の決め108 (b)）。
         中心が推定できなかった時（0）は出さない -->
    {#if strength && strength.crack_time_secs > 0}<p class="note" data-testid="g05-crack-time">
        {t('g05.crack_time', { seconds: strength.crack_time_secs })}
      </p>{/if}
    <Field
      id="bk-pp2"
      type="password"
      autocomplete="new-password"
      label={t('g05.passphrase2')}
      required
      bind:value={passphrase2}
    />
    <Choice kind="switch" name="orig" legend={t('g05.include_originals')} bind:value={includeOriginals} />
    <p class="note">{t('g05.auto_note')}</p>
  </div>
  {#if failure}<ErrorView number={failure} />{/if}
  {#if cancelled}
    <p use:announce data-testid="backup-cancelled">{t('err.BAK-015.what')} {t('err.BAK-015.safe')}</p>
  {/if}
  {#if done}<p use:announce>
      {t('g05.done', {
        dests: new Intl.ListFormat(LOCALE[store.lang], { type: 'conjunction' }).format(done.dests),
        date: formatDate(store.lang, done.at),
      })}
    </p>{/if}
  {#if upToDate}<p use:announce>{t('g05.up_to_date')}</p>{/if}
  <div class="row">
    <Button
      variant="primary"
      disabled={!view?.configured.length || passphrase.length === 0 || readOnly}
      busy={store.busy === 'backup'}
      onclick={() => backupNow()}>{t('g05.backup_now')}</Button
    >
    <Button onclick={() => router.replace(store.appState === 'before_first_run' ? 'G07' : 'G20')}
      >{store.appState === 'before_first_run' ? t('g05.skip') : t('common.done')}</Button
    >
  </div>
  <ConfirmDialog
    open={askOriginals}
    title={t('dialog.include_originals.title')}
    body={t('dialog.include_originals.body', {
      n: estimate?.count ?? 0,
      size: formatBytes(store.lang, estimate?.bytes ?? 0),
    })}
    cancelLabel={t('dialog.include_originals.exclude')}
    actions={[{ value: 'include', label: t('dialog.include_originals.include') }]}
    onchoose={(v) => {
      askOriginals = false;
      if (v !== 'include') includeOriginals = false;
      backupNow(true);
    }}
  />
</section>

<style>
  ul {
    list-style: none;
    padding: 0;
  }
  li {
    min-height: var(--target);
  }
  .warn {
    color: var(--c-warn);
  }
  .code {
    font-family: ui-monospace, monospace;
    user-select: all;
  }
</style>
