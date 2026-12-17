<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-09 書き出し：一括適用（第10章 3.3・3.5、第4章 12）。格子、状態の絞り込み、まとめての手直し、履歴、「可視署名を直す」。
  import { onDestroy, onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { err, sep, stepText, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate } from '$lib/format';
  import * as thumbs from '$lib/thumbqueue';
  import type { T } from '$lib/bindings';
  type BulkOp = T.core_work.editor.BulkOp;
  type Template = T.core_work.model.Template;
  type EditOp = T.core_work.editor.EditOp_Deserialize;
  import Thumb from '$components/Thumb.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Canvas from '$editor/Canvas.svelte';
  import PhotoTools from '$editor/PhotoTools.svelte';
  type Anchor = T.core_render.style.Anchor;
  type HistoryStep = T.core_work.history.HistoryStep;
  type PhotoStatus = T.core_work.model.PhotoStatus;
  type SessionView = T.app_client.commands.exporting.SessionView;
  type SnapshotRow = T.core_work.model.SnapshotRow;
  type LayoutIssueView = T.app_client.commands.editor.LayoutIssueView;
  /** 格子の縮小の画像を作った時の配置の問題（要手直しの理由。第4章 3.2・12.2。決め125）。写真の番号 → 問題。 */
  let thumbIssues = $state<Record<number, LayoutIssueView[]>>({});
  /** 要手直しの理由の短い文（種類で重ねない。足りない字は字を並べる。Canvas の示し方と同じ）。 */
  function issueTexts(index: number): string[] {
    const seen: Record<string, string[]> = {};
    for (const i of thumbIssues[index] ?? []) seen[i.kind] = [...(seen[i.kind] ?? []), ...i.chars];
    return Object.entries(seen).map(([kind, chars]) =>
      t(`layout_issue.${kind}`, { chars: [...new Set(chars)].join(' ') }),
    );
  }
  import { ANCHORS } from '$lib/anchors';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import VirtualList from '$components/VirtualList.svelte';
  let { router }: ScreenProps = $props();
  const sessionId = $derived(router.params.session as string);
  let session = $state<SessionView | null>(null);
  let rows = $state<SnapshotRow[]>([]);
  let filter = $state<string>('all');
  let selected = $state<number[]>([]);
  let current = $state<number | null>(null);
  /** 自動で置き直す確かめ（全部・選んだ写真。第4章 12.3、第10章 3.6。決め44・48）。 */
  let askAuto = $state<'all' | 'selected' | null>(null);
  let history = $state<[HistoryStep, boolean][]>([]);
  let anchor = $state<string>('');
  let color = $state<string>('auto');
  let customColor = $state<string>('#ff0000');
  /** まとめての手直しのまとまりと層（作業のテンプレートの写しから。`'*'` は中心が断る。決め48）。 */
  let bulkBlock = $state<string>('');
  let bulkLayer = $state<string>('');
  let sessionDoc = $state<Template | null>(null);
  let photoDoc = $state<Template | null>(null);
  let removing = $state<number | null>(null);
  let failure = $state<string | null>(null);
  let message = $state<string | null>(null);
  /** 格子の縮小の画像の版（中心は同じ場所に置き換えて書く。持ち直すたびに上げる。決め37）。初めの読み込みでは
   *  上げない（上げると頼んだ直後に同じ絵を頼み直す）。 */
  let gridVersion = $state(0);
  // 1度読み終わるまで「次へ」を止める（読む前に押すと受け渡しの作業でも G-11 へ行き、押した直後に配置が始まると押しが
  // 届かない。ui の段1設計 決め170）
  let loadedOnce = $state(false);
  /** 最初の自動配置が動いている間（第4章 7.2 の「時間」の1・3。決め82）。取り消した後は、この画面のうちは始め直さない。 */
  let placing = $state(false);
  let placingTried = false;

  const STATUSES: PhotoStatus[] = ['pending', 'auto', 'edited', 'needs-fix', 'reposition', 'unreadable'];
  const shown = $derived(filter === 'all' ? rows : rows.filter((r) => r.status === filter));
  const pendingCount = $derived(rows.filter((r) => r.status === 'pending').length);
  const needsFix = $derived(rows.filter((r) => r.status === 'needs-fix').length);
  const readOnly = $derived(session?.read_only === true);
  const showSaved = $derived(store.setting<boolean>('edit.show_save_state') !== false);
  const target = $derived(
    current === null ? null : ({ kind: 'session', id: sessionId, photo: current } as const),
  );
  const allLayers = $derived((sessionDoc?.blocks ?? []).flatMap((b) => b.layers));

  async function load() {
    session = await commands.open_session(sessionId);
    const snap = await commands.session_grid(sessionId);
    rows = snap.photos;
    history = await commands.history({ kind: 'session', id: sessionId, photo: null });
    sessionDoc = (await commands.edit_document({ kind: 'session', id: sessionId, photo: null })).template;
    if (!bulkBlock || !sessionDoc.blocks.some((b) => b.id === bulkBlock))
      bulkBlock = sessionDoc.blocks[0]?.id ?? '';
    if (!bulkLayer || !allLayers.some((l) => l.id === bulkLayer)) bulkLayer = allLayers[0]?.id ?? '';
    photoDoc =
      selected.length === 1 && current !== null
        ? (await commands.edit_document({ kind: 'session', id: sessionId, photo: current })).template
        : null;
    if (loadedOnce) gridVersion++;
    loadedOnce = true;
    if (!placingTried && !readOnly && rows.some((r) => r.status === 'pending')) startPlacing();
  }
  /** 置く前の写真に最初の自動配置を裏で流す（待たない。終わったら読み直す。決め82）。 */
  function startPlacing() {
    placingTried = true;
    placing = true;
    void placeUntilFree();
  }
  /**
   * 中心で配置（前の G-09 が始めた物）か書き出しが動いていると INP-022 で断られる。その間は「次へ」を止めたまま、1秒
   * 待って呼び直す（第4章 7.2 の「時間」の3。決め242、app-client の決め170）。ほかの誤りと通った時は止めて読み直す。
   */
  async function placeUntilFree() {
    for (;;) {
      try {
        await commands.place_pending(sessionId);
        break;
      } catch (e) {
        if (closed || !(e instanceof AppError && e.number === 'INP-022')) break;
        await new Promise((r) => setTimeout(r, 1000));
        if (closed) break;
      }
    }
    placing = false;
    if (!closed) void load();
  }
  // 置けた束ごとの保存の知らせで格子を読み直す（置けた写真から描く。第10章 G-09。決め82）
  $effect(() => {
    const s = store.saveState;
    if (placing && s && s.session === sessionId) void load();
  });
  onMount(load);
  // 閉じた後は配置を呼び直さない（決め242）
  let closed = false;
  onDestroy(() => {
    closed = true;
    thumbs.clear();
  });

  async function toggle(i: number, additive: boolean) {
    if (additive) selected = selected.includes(i) ? selected.filter((x) => x !== i) : [...selected, i];
    else selected = [i];
    current = i;
    photoDoc =
      selected.length === 1
        ? (await commands.edit_document({ kind: 'session', id: sessionId, photo: i })).template
        : null;
  }
  async function run(f: () => Promise<unknown>) {
    failure = null;
    try {
      await f();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
    await load();
  }
  async function bulk(op: BulkOp) {
    if (!selected.length || readOnly) return;
    await run(() => commands.bulk_edit(sessionId, selected, op));
  }
  /** 選んだ1枚の写真の手直し（右の道具。写真の範囲。決め53）。 */
  async function photoOp(op: EditOp) {
    if (current === null || readOnly) return;
    const c = current;
    await run(() => commands.apply_edit({ kind: 'session', id: sessionId, photo: c }, op));
  }
  /** 選んだまとまり全部の矢印キー・ドラッグは1回で送る（1段。ui の段1設計 決め50）。 */
  async function photoOps(ops: EditOp[]) {
    if (current === null || readOnly || ops.length === 0) return;
    const c = current;
    await run(() => commands.apply_edits({ kind: 'session', id: sessionId, photo: c }, ops));
  }
  async function autoChosen(v: string | null) {
    const which = askAuto;
    askAuto = null;
    if (v !== 'redo' || !which) return;
    if (which === 'selected') return bulk({ kind: 'auto_place' });
    store.busy = 'autoplace';
    try {
      await run(() => commands.auto_place_all(sessionId));
    } finally {
      store.busy = null;
    }
  }
  /** 欠けた写真の選び直し・フォルダーから探す・作業から除く（第4章 11.6。決め38）。 */
  async function relinkPhoto(index: number) {
    const f = await commands.pick_files(await commands.photo_extensions());
    if (f[0]) await run(() => commands.relink_photo(sessionId, index, f[0]!));
  }
  async function relinkFolder() {
    const d = await commands.pick_folder();
    if (!d) return;
    await run(async () => {
      const found = await commands.relink_folder(sessionId, d);
      message = t('g09.relinked', { n: found.length });
    });
  }
  async function removeChosen(v: string | null) {
    const i = removing;
    removing = null;
    if (v === 'remove' && i !== null) await run(() => commands.remove_photo(sessionId, i));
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
    return s === 'pending'
      ? '…'
      : s === 'needs-fix'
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
      <!-- 作業を開いた時の知らせ（第4章 11.4・11.6・11.7、第10章 3.7。決め38・55） -->
      {#if session.read_only}<p class="warn" use:announce data-testid="g09-read-only">
          {t('g09.read_only')}
        </p>{/if}
      {#if session.restored_from !== null}<p class="note" use:announce data-testid="g09-restored">
          {t('g09.restored_from', { seq: session.restored_from })}
        </p>{/if}
      {#if session.missing.length}
        <div class="card warnbox" role="group" aria-label={t('g09.missing_title')} data-testid="g09-missing">
          <p>{t('g09.missing', { n: session.missing.length })}</p>
          <ul class="missing">
            {#each session.missing as i (i)}
              <li>
                <span>{rows.find((r) => r.index === i)?.name ?? `#${i}`}</span>
                <Button disabled={readOnly} onclick={() => relinkPhoto(i)}>{t('g09.relink')}</Button>
                <Button variant="danger" disabled={readOnly} onclick={() => (removing = i)}
                  >{t('g09.remove_photo')}</Button
                >
              </li>
            {/each}
          </ul>
          <Button disabled={readOnly} onclick={relinkFolder}>{t('g09.relink_folder')}</Button>
        </div>
      {/if}
      {#if session.changed.length}<p class="note">{t('g09.changed', { n: session.changed.length })}</p>{/if}
      {#if session.broken.length}<p class="note">{t('g09.broken', { n: session.broken.length })}</p>{/if}
      {#if message}<p class="note" use:announce>{message}</p>{/if}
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
      testid="g09-fix-signature"
      disabled={current === null || readOnly}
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
      <Button disabled={readOnly} onclick={undo}>{t('common.undo')}</Button><Button
        disabled={readOnly}
        onclick={redo}>{t('common.redo')}</Button
      >
    </div>
    <!-- 保存の状態の表示は設定で切れる。失敗は必ず出す（第10章 3.7・10。決め63 の(b)） -->
    {#if store.saveState && !store.saveState.ok}<p
        class="warn"
        use:announce={'alert'}
        data-testid="save-failed"
      >
        {t('notice.save_failed.text')}
        <!-- 理由（第4章 11.3。ui の決め116） -->
        {#if store.saveState.error}{err(store.saveState.error).what}
          <span class="num" lang="en">{store.saveState.error}</span>{/if}
      </p>
    {:else if store.saveState && showSaved}<p class="note" use:announce>
        {t('g25.saved_at', { time: formatDate(store.lang, store.saveState.saved_at) })}
      </p>{/if}
    {#if failure}<ErrorView number={failure} />{/if}
  </section>
  <div class="center" data-work>
    <!-- 列は箱の幅に入るだけ（最大4。1列の最小は縮小の画像 96 にセルの余白 8 と枠 4 と余り。決め208） -->
    <VirtualList
      items={shown}
      rowHeight={150}
      columns={4}
      minColumnWidth={112}
      height={560}
      ariaLabel={t('g09.grid')}
    >
      {#snippet row(r, _i)}
        <button
          class="cell"
          class:selected={selected.includes(r.index)}
          aria-pressed={selected.includes(r.index)}
          data-testid={`g09-cell-${r.index}`}
          onclick={(e) => toggle(r.index, e.shiftKey)}
        >
          <!-- 可視署名を重ねた縮小の画像（第4章 12.1 の3。決め37：1つずつ頼み、見えなくなれば捨てる） -->
          <Thumb
            key={`${sessionId}:${r.index}`}
            load={async () => {
              const g = await commands.grid_thumbnail(sessionId, r.index);
              thumbIssues[r.index] = g.issues;
              return g.path;
            }}
            version={gridVersion}
            alt=""
            size={96}
          />
          <!-- 要手直しの理由は印と同じ行に置き、収まらない分は切る（セルの高さは決まっている。第4章 3.2「格子に『読みにくい』の印
               を付ける」。決め125） -->
          <span class="mark">
            <span class="status" aria-label={t(`photo_status.${r.status}`)}>{statusIcon(r.status)}</span>
            {#if r.status === 'needs-fix' && issueTexts(r.index).length}<span
                class="issues"
                data-testid="g09-cell-issues">{issueTexts(r.index).join(sep())}</span
              >{/if}
          </span>
          <span class="name">{r.name}</span>
          {#if r.exported.length}<span class="note">{t('g09.exported')}</span>{/if}
        </button>
      {/snippet}
    </VirtualList>
    {#if needsFix}<p class="note">{t('g09.needs_fix_note', { n: needsFix })}</p>{/if}
  </div>
  <section class="right card" aria-label={t('g09.right_label')}>
    {#if target && selected.length === 1 && photoDoc}
      <!-- 選んだ1枚の拡大と手直しの道具（第10章 3.3・3.5、第4章 12.1 の4。決め53） -->
      <div class="zoom-area">
        <Canvas {target} template={photoDoc} readonly={readOnly} onchange={photoOp} onchangeMany={photoOps} />
      </div>
      <PhotoTools doc={photoDoc} readonly={readOnly} onop={photoOp} />
    {:else}
      {#if selected.length === 0}<p class="note">{t('g09.select_photo')}</p>{/if}
      <h2>{t('g09.bulk')} <span class="note">({t('g09.selected', { n: selected.length })})</span></h2>
      <fieldset class="bulk" disabled={readOnly || selected.length === 0}>
        <label class="sel"
          >{t('g09.block')}
          <select bind:value={bulkBlock} data-testid="g09-bulk-block">
            {#each sessionDoc?.blocks ?? [] as b (b.id)}<option value={b.id}>{b.name || b.id}</option>{/each}
          </select>
        </label>
        <label class="sel"
          >{t('g09.anchor')}
          <select
            bind:value={anchor}
            data-testid="g09-bulk-anchor"
            onchange={() =>
              anchor && bulkBlock && bulk({ kind: 'set_anchor', block: bulkBlock, anchor: anchor as Anchor })}
          >
            <option value="">—</option>
            {#each ANCHORS as a (a)}<option value={a}>{t(`anchor.${a}`)}</option>{/each}
          </select>
        </label>
        <label class="sel"
          >{t('g09.layer')}
          <select bind:value={bulkLayer} data-testid="g09-bulk-layer">
            {#each allLayers as l (l.id)}<option value={l.id}>{l.name || l.id}</option>{/each}
          </select>
        </label>
        <label class="sel"
          >{t('g09.color')}
          <select bind:value={color} data-testid="g09-bulk-color">
            <option value="auto">{t('color.auto')}</option>
            <option value="white">{t('color.white')}</option>
            <option value="black">{t('color.black')}</option>
            <option value="custom">{t('color.custom')}</option>
          </select>
        </label>
        {#if color === 'custom'}<label
            >{t('color.hex')}
            <input type="color" bind:value={customColor} data-testid="g09-bulk-custom" /></label
          >{/if}
        <div class="row">
          <Button
            testid="g09-bulk-apply-color"
            onclick={() =>
              bulkLayer &&
              bulk({
                kind: 'set_layer_color',
                layer: bulkLayer,
                color:
                  color === 'auto'
                    ? 'auto'
                    : color === 'white'
                      ? '#ffffff'
                      : color === 'black'
                        ? '#000000'
                        : customColor,
              })}>{t('g09.apply_color')}</Button
          >
          <Button
            testid="g09-bulk-hide"
            onclick={() => bulkLayer && bulk({ kind: 'set_layer_visible', layer: bulkLayer, visible: false })}
            >{t('g09.hide_layer')}</Button
          >
          <Button
            onclick={() => bulkLayer && bulk({ kind: 'set_layer_visible', layer: bulkLayer, visible: true })}
            >{t('g09.show_layer')}</Button
          >
          <Button testid="g09-auto-selected" onclick={() => (askAuto = 'selected')}
            >{t('g09.auto_selected')}</Button
          >
          <Button onclick={() => bulk({ kind: 'clear_overrides' })}>{t('g09.clear_overrides')}</Button>
        </div>
      </fieldset>
    {/if}
  </section>
  <footer class="bottom row">
    <Button disabled={readOnly} onclick={() => (askAuto = 'all')}>{t('g09.auto_all')}</Button>
    <!-- 動いている間だけ取り消せる（第1章 10.5。置いた分は残る。ui の段1設計 決め34・UE1） -->
    {#if store.busy === 'autoplace'}<Button
        testid="g09-cancel-auto"
        onclick={() => commands.cancel_auto_place()}>{t('g09.cancel_auto_place')}</Button
      >{/if}
    <div class="grow"></div>
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
    <!-- 読むだけの作業は書き出せない（使用中の印が要る。段2設計 UG1） -->
    {#if placing}<p class="note" data-testid="g09-placing" use:announce>
        {t('g09.placing_remaining', { n: pendingCount })}
      </p>{/if}
    <Button variant="primary" testid="g09-next" disabled={readOnly || placing || !loadedOnce} onclick={next}
      >{t('common.next')}</Button
    >
  </footer>
  <ConfirmDialog
    open={askAuto !== null}
    title={askAuto === 'selected' ? t('dialog.auto_place_selected.title') : t('dialog.auto_place_all.title')}
    body={t('dialog.auto_place_all.body')}
    actions={[{ value: 'redo', label: t('dialog.auto_place_all.redo') }]}
    onchoose={autoChosen}
  />
  <ConfirmDialog
    open={removing !== null}
    title={t('dialog.remove_photo.title')}
    body={t('dialog.remove_photo.body')}
    actions={[{ value: 'remove', label: t('dialog.remove_photo.remove'), kind: 'danger' }]}
    onchoose={removeChosen}
  />
</section>

<style>
  /* 保存の失敗の理由の番号（帯の番号と同じ見た目） */
  .num {
    margin-left: var(--sp-2);
    font-size: var(--fs-note);
  }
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
  .warnbox {
    border: 2px solid var(--c-warn);
    padding: var(--sp-2);
  }
  .missing {
    list-style: none;
    padding: 0;
  }
  .missing li {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    align-items: center;
  }
  /* 拡大の画布は 280px と、その下の「表示を動かす」の列。画布の既定の最小の高さ（480px）を外し、下の写真の道具に
     重ならない（ui の段1設計 決め189。最小の高さで入れ物の外へはみ出し、写真の道具の上を覆っていた） */
  .zoom-area {
    position: relative;
    --canvas-min-height: 0px;
    height: calc(280px + var(--target) + var(--sp-2));
  }
  .bulk {
    border: 0;
    padding: 0;
    display: grid;
    gap: var(--sp-2);
  }
  /* 高さは最小だけ決め、字の倍率・理由の文の折り返しで伸びる（2.0倍で中身が 162〜174 になった。e2e の T-L4-11。
     行の間隔は仮想化の一覧が描いた高さに合わせる。ui の段1設計 決め198） */
  .cell {
    width: 100%;
    min-height: 140px;
    /* 余白を決めて、1列の最小（minColumnWidth の 112）に縮小の画像と余白と枠を収める（決め208） */
    padding: var(--sp-1);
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
  .mark {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    max-width: 100%;
  }
  /* 理由の文は折り返して全部を見せる（1行で省略記号付きに切ると、最小の窓のセルでは等倍でも4分の1ほどしか見えず、
     全文は選んだ時の拡大の画布の札にしか無かった。決め198） */
  .issues {
    font-size: var(--fs-note);
    min-width: 0;
    overflow-wrap: anywhere;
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
    min-height: var(--target);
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
