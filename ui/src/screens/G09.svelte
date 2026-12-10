<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-09 書き出し：一括適用（第10章 3.3・3.5、第4章 12）。格子、状態の絞り込み、まとめての手直し、履歴、「可視署名を直す」。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { stepText, t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type BulkOp = T.core_work.editor.BulkOp;
  type Anchor = T.core_render.style.Anchor;
  type HistoryStep = T.core_work.history.HistoryStep;
  type PhotoStatus = T.core_work.model.PhotoStatus;
  type SessionView = T.app_client.commands.exporting.SessionView;
  type SnapshotRow = T.core_work.model.SnapshotRow;
  import { ANCHORS } from '$lib/anchors';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import VirtualList from '$components/VirtualList.svelte';
  import PreviewPane from '$editor/PreviewPane.svelte';
  let { router }: ScreenProps = $props();
  const sessionId = $derived(router.params.session as string);
  let session = $state<SessionView | null>(null);
  let rows = $state<SnapshotRow[]>([]);
  let filter = $state<string>('all');
  let selected = $state<number[]>([]);
  let current = $state<number | null>(null);
  let askAuto = $state(false);
  let history = $state<[HistoryStep, boolean][]>([]);
  let anchor = $state<string>('');
  let layerVisible = $state<{ layer: string; visible: boolean } | null>(null);
  let color = $state<string>('auto');

  const STATUSES: PhotoStatus[] = ['auto', 'edited', 'needs-fix', 'reposition', 'unreadable'];
  const shown = $derived(filter === 'all' ? rows : rows.filter((r) => r.status === filter));
  const needsFix = $derived(rows.filter((r) => r.status === 'needs-fix').length);
  const target = $derived(
    current === null ? null : ({ kind: 'session', id: sessionId, photo: current } as const),
  );

  async function load() {
    session = await commands.open_session(sessionId);
    const snap = await commands.session_grid(sessionId);
    rows = snap.photos;
    history = await commands.history({ kind: 'session', id: sessionId, photo: null });
  }
  onMount(load);

  function toggle(i: number, additive: boolean) {
    if (additive) selected = selected.includes(i) ? selected.filter((x) => x !== i) : [...selected, i];
    else selected = [i];
    current = i;
  }
  async function bulk(op: BulkOp) {
    if (!selected.length) return;
    await commands.bulk_edit(sessionId, selected, op);
    await load();
  }
  async function autoAll(v: string | null) {
    askAuto = false;
    if (v !== 'redo') return;
    store.busy = 'autoplace';
    try {
      await commands.auto_place_all(sessionId);
    } finally {
      store.busy = null;
      await load();
    }
  }
  async function undo() {
    await commands.undo({ kind: 'session', id: sessionId, photo: null });
    await load();
  }
  async function redo() {
    await commands.redo({ kind: 'session', id: sessionId, photo: null });
    await load();
  }
  async function goto(seq: number) {
    await commands.goto({ kind: 'session', id: sessionId, photo: null }, seq);
    await load();
  }
  async function adopt() {
    session = await commands.adopt_template_version(sessionId);
    await load();
  }
  function next() {
    const delivery = router.params.delivery === true || (session?.presets ?? []).includes('delivery');
    router.replace(delivery ? 'G10' : 'G11', { ...router.params });
  }
  function statusIcon(s: PhotoStatus): string {
    return s === 'needs-fix'
      ? '⚠'
      : s === 'edited'
        ? '✎'
        : s === 'reposition'
          ? '↻'
          : s === 'unreadable'
            ? '✕'
            : '';
  }
</script>

<section aria-labelledby="g09-title" class="layout">
  <h1 id="g09-title" class="visually-hidden">{t('g09.title')}</h1>
  <section class="left card" aria-label={t('g09.left_label')}>
    {#if session}
      <p>
        <strong>{session.name}</strong>
        <span class="note">{t('g07.photos', { n: session.photo_count })}</span>
      </p>
      {#if session.template_newer}
        <p class="note">{t('notice.template_newer.text')}</p>
        <Button onclick={adopt}>{t('g09.adopt_version')}</Button>
      {/if}
    {/if}
    <Choice
      kind="radio"
      name="filter"
      legend={t('g09.filter')}
      options={[
        { value: 'all', label: t('g09.filter_all') },
        ...STATUSES.map((s) => ({ value: s, label: t(`photo_status.${s}`) })),
      ]}
      bind:value={filter}
    />
    <Button
      disabled={current === null}
      onclick={() =>
        router.go('G25', { target: { kind: 'session', id: sessionId, photo: current }, from: 'G09' })}
      >{t('g09.fix_signature')}</Button
    >
    <h2>{t('g09.history')}</h2>
    <ol class="history">
      {#each [...history].reverse() as [h, active] (h.seq)}
        <li><button class:undone={!active} onclick={() => goto(h.seq)}>{stepText(h.label)}</button></li>
      {/each}
    </ol>
    <div class="row">
      <Button onclick={undo}>{t('common.undo')}</Button><Button onclick={redo}>{t('common.redo')}</Button>
    </div>
    {#if store.saveState}<p class="note" aria-live="polite">
        {store.saveState.ok
          ? t('g25.saved_at', { time: store.saveState.saved_at })
          : t('notice.save_failed.text')}
      </p>{/if}
  </section>
  <div class="center" data-work>
    <VirtualList items={shown} rowHeight={150} columns={4} height={560} ariaLabel={t('g09.grid')}>
      {#snippet row(r, _i)}
        <button
          class="cell"
          class:selected={selected.includes(r.index)}
          aria-pressed={selected.includes(r.index)}
          onclick={(e) => toggle(r.index, e.shiftKey)}
        >
          <span class="status" aria-label={t(`photo_status.${r.status}`)}>{statusIcon(r.status)}</span>
          <span class="name">{r.name}</span>
          {#if r.exported.length}<span class="note">{t('g09.exported')}</span>{/if}
        </button>
      {/snippet}
    </VirtualList>
    {#if needsFix}<p class="note">{t('g09.needs_fix_note', { n: needsFix })}</p>{/if}
  </div>
  <section class="right card" aria-label={t('g09.right_label')}>
    {#if target}
      <PreviewPane {target} />
    {:else}
      <p class="note">{t('g09.select_photo')}</p>
    {/if}
    <h2>{t('g09.bulk')} <span class="note">({t('g09.selected', { n: selected.length })})</span></h2>
    <label class="sel"
      >{t('g09.anchor')}
      <select
        bind:value={anchor}
        onchange={() => anchor && bulk({ kind: 'set_anchor', block: '*', anchor: anchor as Anchor })}
      >
        <option value="">—</option>
        {#each ANCHORS as a (a)}<option value={a}>{t(`anchor.${a}`)}</option>{/each}
      </select>
    </label>
    <label class="sel"
      >{t('g09.color')}
      <select
        bind:value={color}
        onchange={() =>
          bulk({
            kind: 'set_layer_color',
            layer: '*',
            color: color === 'auto' ? 'auto' : color === 'white' ? '#ffffff' : '#000000',
          })}
      >
        <option value="auto">{t('color.auto')}</option>
        <option value="white">{t('color.white')}</option>
        <option value="black">{t('color.black')}</option>
      </select>
    </label>
    <div class="row">
      <Button onclick={() => bulk({ kind: 'set_layer_visible', layer: '*', visible: false })}
        >{t('g09.hide_layer')}</Button
      >
      <Button onclick={() => bulk({ kind: 'set_layer_visible', layer: '*', visible: true })}
        >{t('g09.show_layer')}</Button
      >
      <Button onclick={() => bulk({ kind: 'auto_place' })}>{t('g09.auto_selected')}</Button>
      <Button onclick={() => bulk({ kind: 'clear_overrides' })}>{t('g09.clear_overrides')}</Button>
    </div>
    {#if layerVisible}<span class="note">{layerVisible.layer}</span>{/if}
  </section>
  <footer class="bottom row">
    <Button onclick={() => (askAuto = true)}>{t('g09.auto_all')}</Button>
    <!-- 動いている間だけ取り消せる（第1章 10.5。置いた分は残る。ui の段1設計 決め34・UE1） -->
    {#if store.busy === 'autoplace'}<Button
        testid="g09-cancel-auto"
        onclick={() => commands.cancel_auto_place()}>{t('g09.cancel_auto_place')}</Button
      >{/if}
    <div class="grow"></div>
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
    <Button variant="primary" testid="g09-next" onclick={next}>{t('common.next')}</Button>
  </footer>
  <ConfirmDialog
    open={askAuto}
    title={t('dialog.auto_place_all.title')}
    body={t('dialog.auto_place_all.body')}
    actions={[{ value: 'redo', label: t('dialog.auto_place_all.redo') }]}
    onchoose={autoAll}
  />
</section>

<style>
  .layout {
    display: grid;
    grid-template-columns: 240px 1fr 300px;
    grid-template-rows: 1fr auto;
    gap: var(--sp-4);
    min-height: 600px;
  }
  .left,
  .right {
    overflow: auto;
  }
  .center {
    border-radius: var(--radius);
    padding: var(--sp-3);
  }
  .bottom {
    grid-column: 1 / -1;
  }
  .cell {
    width: 100%;
    height: 140px;
    border: 2px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--c-surface);
    color: var(--c-text);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    font: inherit;
  }
  .selected {
    border-color: var(--c-primary);
  }
  .status {
    font-size: var(--fs-h1);
  }
  .name {
    font-size: var(--fs-note);
    word-break: break-all;
  }
  .history {
    max-height: 200px;
    overflow: auto;
    padding-left: var(--sp-4);
  }
  .history button {
    background: none;
    border: 0;
    font: inherit;
    color: inherit;
    cursor: pointer;
    min-height: 32px;
    text-align: left;
  }
  .undone {
    color: var(--c-muted);
    text-decoration: line-through;
  }
  .sel {
    display: flex;
    flex-direction: column;
    margin-bottom: var(--sp-2);
  }
  select {
    font: inherit;
    min-height: var(--target);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
    color: var(--c-text);
  }
</style>
