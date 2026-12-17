<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-07 ホーム（第10章 3.3・3.5）。最近の作品、途中の作業、進行中の事件、お知らせ、時刻証明の待ち、最後のバックアップ。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { READ_ONLY_STATES, type ScreenId } from '$lib/router.svelte';
  import { colon, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatAgo, formatDate } from '$lib/format';
  import { destLabel } from '$lib/backup';
  import type { T } from '$lib/bindings';
  type HomeSummary = T.app_client.commands.home.HomeSummary;
  type SessionBrief = T.app_client.commands.home.SessionBrief;
  type TemplateDraft = T.app_client.commands.home.TemplateDraft;
  type Stage = T.core_work.model.Stage;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Mascot from '$components/Mascot.svelte';
  import Thumb from '$components/Thumb.svelte';
  let { router }: ScreenProps = $props();
  const readOnly = $derived(READ_ONLY_STATES.includes(store.appState));
  let summary = $state<HomeSummary | null>(null);
  /** 進行中の事件（取り下げを除き登録の新しい順に5件。状況と次にすることの一言。第10章 3.3。ui の決め101）。 */
  const activeCases = $derived(
    (summary?.cases ?? [])
      .flatMap((d) => d.cases.map((c) => ({ ...c, host: d.host })))
      .filter((c) => !c.withdrawn)
      .sort((a, b) => b.registered_at.localeCompare(a.registered_at))
      .slice(0, 5),
  );
  let crashed = $state<SessionBrief[]>([]);
  /** 確定していないテンプレートの下書き（前回が正しく閉じられなかった時だけ聞く。第4章 11.5。ui の決め114）。 */
  let drafts = $state<TemplateDraft[]>([]);
  let deleting = $state<SessionBrief | null>(null);
  let renaming = $state<SessionBrief | null>(null);
  let newName = $state('');

  const hour = new Date().getHours();
  const mood = $derived(summary && !summary.last_exit_was_clean ? 'troubled' : hour < 5 ? 'sleep' : 'normal');

  async function load() {
    summary = await commands.home_summary();
    store.notices = await commands.notices().catch(() => []);
    if (summary && !summary.last_exit_was_clean) {
      crashed = await commands.recover_after_crash();
      drafts = await commands.template_drafts();
    }
  }
  onMount(load);

  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G07') && d.paths.length) {
      store.dropped = null;
      router.go('G08', { paths: d.paths });
    }
  });

  /** 続きから開く段の画面（第10章 3.2 の遷移の表の G-07 の行、第4章 11.2。ui の段1設計 決め71、段2設計 項24）：写真の選択は
   *  G-25 の「写真を開く」の作業なので G-25（写真が2枚以上なら段を移す前に作った作業で G-09）。異常終了の後の行も同じ。 */
  function resumeTarget(s: SessionBrief): [ScreenId, Record<string, unknown>] {
    const stage: Stage = s.stage;
    if (stage === 'photos' && s.photos === 1)
      return ['G25', { target: { kind: 'session', id: s.id, photo: 0 }, from: 'G07' }];
    const screen: ScreenId = stage === 'rights' ? 'G10' : stage === 'export' ? 'G11' : 'G09';
    return [screen, { session: s.id }];
  }
  function resume(s: SessionBrief) {
    const [screen, params] = resumeTarget(s);
    router.go(screen, params);
  }
  // 消す・名を変えるの誤り（書き出しの間の作業は STO-016 で断られる。決め244、app-client の決め171）
  let failure = $state<string | null>(null);
  async function confirmDelete(v: string | null) {
    try {
      if (v === 'delete' && deleting) {
        await commands.session_delete(deleting.id);
        await load();
      }
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    } finally {
      deleting = null;
    }
  }
  async function rename() {
    try {
      if (renaming && newName.trim()) {
        await commands.session_rename(renaming.id, newName.trim());
        await load();
      }
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    } finally {
      renaming = null;
    }
  }
  const empty = $derived(
    summary !== null && summary.recent_works.length === 0 && summary.sessions_in_progress.length === 0,
  );
</script>

<section aria-labelledby="g07-title">
  <div class="top row">
    <Mascot
      {mood}
      size={64}
      line={t(`g07.mascot_${hour < 11 ? 'morning' : hour < 18 ? 'day' : 'evening'}`)}
    />
    <div class="grow"></div>
    {#if summary}
      <span class="note" data-testid="g07-pending" data-value={summary.pending_timestamps}
        >{t('g07.pending_timestamps', { n: summary.pending_timestamps })}</span
      >
      <span class="note"
        >{summary.last_backup_at
          ? t('g07.last_backup', { ago: formatAgo(store.lang, summary.last_backup_at) })
          : t('g07.no_backup')}</span
      >
      <!-- 置き場ごとの最後に検証が通った日時（第10章 3.5 の G-07、第8章 5.5。決め100 (d)） -->
      {#if summary.backup_verified.length}<span class="note" data-testid="g07-backup-verified"
          >{#each summary.backup_verified as v, i (v.dest.id)}{i ? ` ${sep()} ` : ''}{destLabel(
              v.dest,
            )}{colon()}{v.last_verified
              ? t('g05.last_verified', { date: formatDate(store.lang, v.last_verified) })
              : t('g07.not_verified')}{/each}</span
        >{/if}
    {/if}
  </div>
  <h1 id="g07-title" class="visually-hidden">{t('g07.title')}</h1>
  {#if summary && !summary.last_exit_was_clean}
    <div class="card">
      <p use:announce>{t('notice.unclean_exit.text')}</p>
      {#each crashed as s (s.id)}
        <Button onclick={() => resume(s)}>{t('g07.resume_named', { name: s.name })}</Button>
      {/each}
      {#each drafts as d, i (i)}
        <Button onclick={() => router.go('G25', { target: { kind: 'template', id: d.id } })}
          >{t('g07.resume_template', { name: d.name })}</Button
        >
      {/each}
    </div>
  {/if}
  <div class="big row">
    <Button variant="primary" testid="g07-export" disabled={readOnly} onclick={() => router.go('G08')}
      >{t('g07.export')}</Button
    >
    <Button testid="g07-register" disabled={readOnly} onclick={() => router.go('G14')}
      >{t('g07.register')}</Button
    >
    <Button testid="g07-make-signature" disabled={readOnly} onclick={() => router.go('G25')}
      >{t('g07.make_signature')}</Button
    >
  </div>
  {#if empty}
    <Mascot mood="happy" line={t('g07.empty')} />
  {/if}
  {#if summary}
    <div class="grid">
      <div class="card">
        <h2>{t('g07.in_progress')}</h2>
        {#if failure}<ErrorView number={failure} />{/if}
        {#if summary.sessions_in_progress.length === 0}<p class="note">{t('g07.none')}</p>{/if}
        <ul>
          {#each summary.sessions_in_progress as s (s.id)}
            <li class="row">
              <!-- 名は隣に文字であるので絵は飾り（代わりの文を重ねない） -->
              <Thumb path={s.thumb ?? null} alt="" size={56} />
              <span class="grow"
                >{s.name}
                <span class="note"
                  >{sep()}{t(`stage.${s.stage}`)}{sep()}{formatDate(store.lang, s.updated_at)}{sep()}{t(
                    'g07.photos',
                    {
                      n: s.photos,
                    },
                  )}</span
                ></span
              >
              <!-- 行ごとの続きは従のボタン（主は「書き出す」の1つ。第10章 2.6。ui の決め93） -->
              <Button disabled={readOnly} onclick={() => resume(s)}>{t('g07.resume')}</Button>
              <Button
                onclick={() => {
                  failure = null;
                  renaming = s;
                  newName = s.name;
                }}>{t('common.rename')}</Button
              >
              <Button
                variant="danger"
                disabled={readOnly}
                onclick={() => {
                  failure = null;
                  deleting = s;
                }}>{t('common.delete')}</Button
              >
            </li>
          {/each}
        </ul>
      </div>
      <div class="card">
        <h2>{t('g07.recent_works')}</h2>
        {#if summary.recent_works.length === 0}<p class="note">{t('g07.none')}</p>{/if}
        <div class="row">
          {#each summary.recent_works.slice(0, 10) as w, i (i)}
            <!-- 最近の作品は一覧の要約（決め75、app-client の決め77） -->
            <button class="thumb" onclick={() => router.go('G12', { work: w.id })}>
              <!-- 中心がキャッシュに作った縮小の画像（利用者のファイルを直に読まない。決め54） -->
              <Thumb key={`work:${w.id}`} load={() => commands.work_thumbnail(w.id)} alt="" size={96} />
              <span class="note">{w.id}</span>
            </button>
          {/each}
        </div>
      </div>
      <div class="card">
        <h2>{t('g07.cases')}</h2>
        {#if summary.cases.length === 0}<p class="note">{t('g07.none')}</p>{/if}
        <ul>
          {#each summary.cases as d (d.host)}
            <li>
              <button class="link" onclick={() => router.go('G15', { host: d.host })}>{d.host}</button>
              <span class="note"
                >{t('g07.case_count', { n: d.count })}{d.priority
                  ? ` ${sep()}${t('status.priority')}`
                  : ''}</span
              >
            </li>
          {/each}
        </ul>
        {#if activeCases.length}
          <ul>
            {#each activeCases as c (c.case_id)}
              <li>
                <button
                  class="link"
                  data-testid="g07-case-row"
                  data-case={c.case_id}
                  onclick={() => router.go('G16', { case: c.case_id })}
                  >{c.host}
                  {sep()}
                  {t(`status.${c.state_kind}`)}
                  {sep()}
                  {t(`g07.next.${c.state_kind}`)}</button
                >
              </li>
            {/each}
          </ul>
        {/if}
        <h2>{t('g07.notices')}</h2>
        <Button testid="g07-notices" onclick={() => router.go('G21')}
          >{t('g07.unread', { n: summary.unread_notices })}</Button
        >
      </div>
    </div>
  {/if}
  <ConfirmDialog
    open={deleting !== null}
    title={t('dialog.delete_session.title')}
    body={t('dialog.delete_session.body')}
    actions={[{ value: 'delete', label: t('dialog.delete_session.delete'), kind: 'danger' }]}
    onchoose={confirmDelete}
  />
  <ConfirmDialog
    open={renaming !== null}
    title={t('g07.rename_title')}
    actions={[{ value: 'ok', label: t('common.save') }]}
    onchoose={(v) => (v === 'ok' ? rename() : (renaming = null))}
  >
    <label>{t('g07.rename_label')} <input bind:value={newName} /></label>
  </ConfirmDialog>
</section>

<style>
  .big :global(button) {
    min-height: 64px;
    font-size: var(--fs-h2);
  }
  .grid {
    display: grid;
    grid-template-columns: 2fr 1fr;
    gap: var(--sp-4);
    margin-top: var(--sp-4);
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  li {
    min-height: var(--target);
  }
  .thumb {
    background: none;
    border: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    cursor: pointer;
    color: inherit;
    font: inherit;
  }
  .link {
    background: none;
    border: 0;
    color: var(--c-accent);
    text-decoration: underline;
    font: inherit;
    cursor: pointer;
    min-height: var(--target);
  }
</style>
