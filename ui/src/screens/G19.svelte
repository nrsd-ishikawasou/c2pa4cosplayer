<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-19 鍵と告知コード（第10章 3.5、第2章 3.4・3.6・6・7）。告知コード、期限、作り直し、掲げ替え、履歴。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { colon, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { maskUrl } from '$lib/privacy';
  import { formatDate, formatDateRange, formatList } from '$lib/format';
  import type { T } from '$lib/bindings';
  type HistoryEntry = T.app_client.commands.identity_status.HistoryEntry;
  type IdentityStatus = T.app_client.commands.identity_status.IdentityStatus;
  type RotateReason = T.core_identity.identity.RotateReason;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  let { router }: ScreenProps = $props();
  let st = $state<IdentityStatus | null>(null);
  let history = $state<HistoryEntry[]>([]);
  // 変更の履歴の示し方（段2設計 2026-12-10 の 2）：欄の名は文言、作り直しは新しい告知コードと理由、証明書の番号は
  // 先頭12字。証明書の base64 や表の中身をそのまま出さない
  const FIELDS = ['handle', 'role', 'accounts', 'cert', 'root', 'epoch'];
  function fieldName(f: string): string {
    return FIELDS.includes(f) ? t(`g19.field.${f}`) : f;
  }
  function plain(v: unknown): string {
    if (v == null) return '';
    if (Array.isArray(v)) return formatList(store.lang, v.map(plain));
    if (typeof v === 'object') return JSON.stringify(v);
    return String(v);
  }
  function historyValue(h: HistoryEntry): string {
    const c = h.change;
    if (c.field === 'root') {
      const reasonOf = (c.after as { reason?: string } | null)?.reason;
      return [h.new_notice_code ?? '', reasonOf ? t(`rotate.${reasonOf}`) : '']
        .filter(Boolean)
        .join(` ${sep()} `);
    }
    if (c.field === 'cert' || c.field === 'epoch') {
      const serial = (v: unknown) => (typeof v === 'string' ? v.slice(0, 12) : '');
      return `${serial(c.before)} → ${serial(c.after)}`;
    }
    return `${plain(c.before)} → ${plain(c.after)}`;
  }
  let askRotate = $state(false);
  let reason = $state<string>('suspected_leak');
  let failure = $state<string | null>(null);
  let copied = $state(false);

  async function load() {
    st = await commands.identity_status();
    history = await commands.identity_history();
  }
  onMount(load);
  async function rotate(v: string | null) {
    askRotate = false;
    if (v !== 'rotate') return;
    failure = null;
    try {
      st = await commands.rotate_root(reason as RotateReason);
      router.go('G04');
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
    }
  }
  async function addPast() {
    const f = await commands.pick_files(['jpg', 'jpeg', 'png']);
    if (f[0]) {
      await commands
        .add_past_root_from_image(f[0])
        .catch((e) => (failure = e instanceof AppError ? e.number : 'AUT-000'));
      await load();
    }
  }
  const rootAge = $derived(
    st?.epoch ? (Date.now() - new Date(st.epoch.root_created_at).getTime()) / (365.25 * 86400000) : 0,
  );
</script>

<section aria-labelledby="g19-title">
  <h1 id="g19-title">{t('g19.title')}</h1>
  {#if st}
    <div class="card">
      <h2>{t('g04.code')}</h2>
      <p class="code" lang="en">{st.notice_code}</p>
      <Button
        onclick={async () => {
          await navigator.clipboard.writeText(st!.notice_code);
          copied = true;
        }}>{t('common.copy')}</Button
      >{#if copied}<span use:announce>{t('common.copied')}</span>{/if}
      <p class="note">{t('g19.code_public')}</p>
    </div>
    <div class="card">
      <h2>{t('g19.certs')}</h2>
      <dl>
        <dt>{t('g19.handle')}</dt>
        <dd>{st.handle} {sep()} {t(`role.${st.role}`)}</dd>
        <dt>{t('g19.accounts')}</dt>
        <dd>
          {formatList(
            store.lang,
            st.accounts.map((a) => maskUrl(a)),
          )}
        </dd>
        <dt>{t('g19.signing_expiry')}</dt>
        <dd>{formatDate(store.lang, st.expiry, { dateOnly: true })}</dd>
        <dt>{t('g19.root_created')}</dt>
        <dd>
          {st.epoch
            ? formatDate(store.lang, st.epoch.root_created_at, { dateOnly: true })
            : '—'}{#if rootAge >= 19}
            <span class="warn">{t(rootAge >= 20 ? 'notice.root_20y.text' : 'notice.root_19y.text')}</span
            >{/if}
        </dd>
      </dl>
      <!-- 進行中の一括の書き出しは開始の時の証明書で続ける（第2章 7。決め99 (c)） -->
      <p class="note">{t('g19.edit_during_export')}</p>
      <div class="row">
        <Button onclick={() => router.go('G03')}>{t('g19.edit_input')}</Button>
        <Button variant="danger" onclick={() => (askRotate = true)}>{t('g19.rotate')}</Button>
        <Button testid="g19-repost" onclick={() => router.go('G04')}>{t('g19.repost')}</Button>
      </div>
    </div>
    {#if st.past_roots.length}
      <div class="card">
        <h2>{t('g19.past_roots')}</h2>
        <ul>
          {#each st.past_roots as p (p.notice_code)}<li>
              <span lang="en">{p.notice_code}</span>
              {sep()}
              {formatDateRange(store.lang, p.period_start, p.period_end)}
              {sep()}
              {t(`rotate.${p.reason}`)}{p.suspected_leak ? ` ${sep()} ${t('g19.leak')}` : ''}{p.unverifiable
                ? ` ${sep()} ${t('g19.unverifiable')}`
                : ''}
            </li>{/each}
        </ul>
      </div>
    {/if}
    <div class="card">
      <h2>{t('g19.history')}</h2>
      {#if history.length === 0}<p class="note">{t('g07.none')}</p>{/if}
      <ul>
        {#each history as h, i (i)}<li data-testid="g19-history-row">
            {formatDate(store.lang, h.change.at)}
            {sep()}
            {fieldName(h.change.field)}{colon()}{historyValue(h)}
          </li>{/each}
      </ul>
      <Button onclick={addPast}>{t('g19.add_past_from_image')}</Button>
    </div>
  {/if}
  {#if failure}<ErrorView number={failure} />{/if}
  <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  <ConfirmDialog
    open={askRotate}
    title={t('dialog.rotate.title')}
    body={t('dialog.rotate.body')}
    actions={[{ value: 'rotate', label: t('dialog.rotate.rotate'), kind: 'danger' }]}
    onchoose={rotate}
  >
    <Choice
      kind="radio"
      name="reason"
      legend={t('g19.reason')}
      options={[
        { value: 'twenty_years', label: t('rotate.twenty_years') },
        { value: 'lost_without_backup', label: t('rotate.lost_without_backup') },
        { value: 'suspected_leak', label: t('rotate.suspected_leak') },
      ]}
      bind:value={reason}
    />
    {#if reason === 'suspected_leak'}<p class="note">{t('dialog.rotate.leak_note')}</p>{/if}
  </ConfirmDialog>
</section>

<style>
  .code {
    font-family: ui-monospace, monospace;
    font-size: var(--fs-h2);
    user-select: all;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--sp-1) var(--sp-3);
  }
  dd {
    margin: 0;
  }
  .warn {
    color: var(--c-warn);
  }
</style>
