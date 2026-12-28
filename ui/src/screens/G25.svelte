<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-25 画像編集（第10章 3.3・3.5、第4章 8・9・10.5・11・13.1）。「テンプレートを直す」と「作業を直す」の2つの状態。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError, eventNumber } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { err, sep, stepText, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type EditTarget = T.app_client.commands.editor.EditTarget;
  type HistoryStep = T.core_work.history.HistoryStep;
  type Template = T.core_work.model.Template;
  type FontInfo = T.app_client.commands.editor.FontInfo;
  type InsertValue = T.app_client.commands.editor.InsertValue;
  type SessionView = T.app_client.commands.exporting.SessionView;
  type SnapshotRow = T.core_work.model.SnapshotRow;
  type EditOp = T.core_work.editor.EditOp_Deserialize;
  type Peer = T.core_sync.peers.Peer;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import TextDialog from '$components/TextDialog.svelte';
  import Canvas from '$editor/Canvas.svelte';
  import Inspector from '$editor/Inspector.svelte';
  import LayerList from '$editor/LayerList.svelte';
  import * as clip from '$editor/clipboard';
  let { router }: ScreenProps = $props();
  let templates = $state<Template[]>([]);
  let target = $state<EditTarget | null>((router.params.target as EditTarget | undefined) ?? null);
  /** 開いている文書（決め57：テンプレートは下書き、作業は手直しを当てた写し）。 */
  let template = $state<Template | null>(null);
  let photoOnly = $state<string[]>([]);
  let inserts = $state<InsertValue[]>([]);
  let sessionView = $state<SessionView | null>(null);
  let sessionRows = $state<SnapshotRow[]>([]);
  let selected = $state<string[]>([]);
  let selectedLayer = $state<string | null>(null);
  let history = $state<[HistoryStep, boolean][]>([]);
  let showHistory = $state(false);
  let failure = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let deleting = $state<Template | null>(null);
  let fontNotice = $state(false);
  let fontsList = $state<FontInfo[]>([]);
  let missing = $state<string[]>([]);
  /** 足りない字を調べた層の中身（字の下の印の行に写す。決め86）。 */
  let glyphText = $state('');
  const glyphMarks = $derived([...glyphText].map((ch) => ({ ch, miss: missing.includes(ch) })));
  let canvas = $state<Canvas | null>(null);
  /** 前後の比較の間（「前後を比べる」を押す間とキーの `\`。第4章 9.2。決め121）。 */
  let comparing = $state(false);
  // 押したまま窓が前から外れると、離しの知らせが来ないことがある
  $effect(() => {
    const release = () => (comparing = false);
    window.addEventListener('blur', release);
    return () => window.removeEventListener('blur', release);
  });
  /** 比べのボタンのキー：スペースと Enter を押す間だけ。 */
  function compareKey(e: KeyboardEvent, on: boolean) {
    if (e.key !== ' ' && e.key !== 'Enter') return;
    e.preventDefault();
    comparing = on;
  }
  /** 名前の窓（決め58）：テンプレートの名前の変更・作業の名前の確定・別名で保存。 */
  let naming = $state<{ kind: 'rename' | 'session' | 'save_as'; value: string; id?: string } | null>(null);
  let exportAsk = $state<{ tp: Template; dir: string } | null>(null);
  let dragTpl: string | null = null;
  let lastPhoto = $state<number | null>(null);
  let overTpl = $state<string | null>(null);
  const mode = $derived(target?.kind === 'session' ? 'session' : 'template');
  const recent = $derived((store.setting<string[]>('edit.recent_colors') ?? []) as string[]);
  const showSaved = $derived(store.setting<boolean>('edit.show_save_state') !== false);
  const readOnly = $derived(mode === 'session' && sessionView?.read_only === true);
  /** 写真1枚の作業か（道の引数に頼らない。決め62）。 */
  const sessionSingle = $derived(mode === 'session' && sessionView?.photo_count === 1);
  const photoScope = $derived(target?.kind === 'session' && target.photo !== null);
  /** テンプレートの色（文字の色と画像の色づけ。決め61）。 */
  const templateColors = $derived(
    [
      ...new Set(
        (template?.blocks ?? []).flatMap((b) =>
          b.layers.flatMap((l) => {
            const c = l.kind === 'text' ? l.style.color : l.recolor;
            return typeof c === 'string' && c.startsWith('#') ? [c] : [];
          }),
        ),
      ),
    ].slice(0, 12),
  );

  async function loadTemplates() {
    templates = await commands.templates_list();
    if (!target && templates[0]) await open({ kind: 'template', id: templates[0].id });
  }
  async function open(tg: EditTarget) {
    failure = null;
    try {
      await commands.open_edit(tg);
      target = tg;
      if (tg.kind === 'session' && tg.photo !== null) lastPhoto = tg.photo;
      await refresh();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  /** 開いている文書を引き直す（決め57）。左の一覧は確定した版の一覧で、文書は `edit_document`。 */
  async function refresh() {
    if (!target) return;
    templates = await commands.templates_list();
    const d = await commands.edit_document(target);
    template = d.template;
    photoOnly = d.photo_only;
    inserts = d.inserts;
    if (target.kind === 'session') {
      sessionView = await commands.open_session(target.id);
      sessionRows = (await commands.session_grid(target.id)).photos;
    } else {
      sessionView = null;
      sessionRows = [];
    }
    history = await commands.history(target);
    canvas?.refresh();
  }
  onMount(async () => {
    fontsList = await commands.fonts_list();
    peers = await commands.peers().catch(() => []);
    if (target) await open(target);
    else await loadTemplates();
    // 知らせから開いた時は、届いたテンプレートを取り込む（第13章 H-50。決め146）
    const arrived = router.params.importTpl;
    if (typeof arrived === 'string' && arrived) await importFrom(arrived);
  });
  /** テンプレートを直接送る確認済みの相手（第4章 8.3。決め131）。 */
  let peers = $state<Peer[]>([]);
  const confirmedPeers = $derived(peers.filter((p) => p.state === 'confirmed'));
  let sendPeer = $state('');
  $effect(() => {
    if (!sendPeer && confirmedPeers[0]) sendPeer = confirmedPeers[0].id;
  });
  /** 送る前の持ち込みのフォントの確かめ（書き出しの `exportAsk` と別の値。決め135）。 */
  let sendAsk = $state<{ peer: Peer; id: string } | null>(null);
  async function sendTpl() {
    const p = confirmedPeers.find((x) => x.id === sendPeer);
    if (!p || target?.kind !== 'template') return;
    const id = target.id;
    // 書き出すのは保存した版なので、一覧を読み直してその版のフォントの行を見る（第4章 8.3。決め135）
    templates = await commands.templates_list();
    const tp = templates.find((x) => x.id === id);
    if ((tp?.assets ?? []).some((a) => a.kind === 'font')) sendAsk = { peer: p, id };
    else await doSend(p, id, false);
  }
  async function sendChosen(v: string | null) {
    const a = sendAsk;
    sendAsk = null;
    if (!a || v === null) return;
    await doSend(a.peer, a.id, v === 'with_fonts');
  }
  async function doSend(p: Peer, id: string, includeFonts: boolean) {
    failure = null;
    try {
      await commands.send_template(p.id, id, includeFonts);
      notice = t('g25.sent_tpl', { name: p.name });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'SYN-000';
    }
  }
  async function apply(op: EditOp) {
    return applyMany([op]);
  }
  /** 1つでも複数でも1段（矢印キー・ドラッグ・揃え・貼る。決め50）。 */
  async function applyMany(ops: EditOp[]) {
    if (!target || ops.length === 0 || readOnly) return;
    failure = null;
    try {
      if (ops.length === 1) await commands.apply_edit(target, ops[0]!);
      else await commands.apply_edits(target, ops);
      await refresh();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  /** 「この作業のすべての写真／この写真だけ」の切り替え（第4章 4.6）。対象の `photo` を付け外しして開き直す。 */
  async function applyOrScope(op: EditOp | { kind: 'set_edit_scope'; scope: string }) {
    if (op.kind !== 'set_edit_scope') return apply(op);
    if (!target || target.kind !== 'session') return;
    const photo =
      op.scope === 'photo'
        ? (lastPhoto ?? (router.params.photo_index as number | undefined) ?? sessionRows[0]?.index ?? 0)
        : null;
    await open({ kind: 'session', id: target.id, photo });
  }
  async function action(a: string) {
    if (!target) return;
    notice = null;
    if (a === 'undo') await commands.undo(target);
    else if (a === 'redo') await commands.redo(target);
    else if (a === 'save') return save();
    else if (a === 'copy') return copy();
    else if (a === 'paste') return paste();
    else if (a === 'delete' && selectedLayer && selected[0])
      await apply({ kind: 'remove_layer', layer: selectedLayer });
    else if (a === 'duplicate' && selectedLayer && selected[0])
      await apply({ kind: 'duplicate_layer', layer: selectedLayer });
    await refresh();
  }
  /** 保存（Ctrl+S）：テンプレートは版を確定、作業は名前を付けて確定（第4章 11.3・13.1。決め36）。 */
  async function save() {
    if (!target) return;
    if (target.kind === 'template') template = await commands.save_template(target.id);
    else naming = { kind: 'session', value: sessionView?.name ?? '' };
  }
  /** 作業の写しを元のテンプレートの新しい版として確定する（第4章 13.1）。 */
  async function saveToTemplate() {
    if (!target || target.kind !== 'session') return;
    failure = null;
    try {
      await commands.save_from_session(target.id);
      notice = t('g25.saved_to_template');
      await refresh();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  /** 名前の窓の決め（決め36・45・58）。 */
  async function named(v: string | null) {
    const n = naming;
    naming = null;
    if (!n || v === null || !target) return;
    failure = null;
    try {
      if (n.kind === 'session' && target.kind === 'session') {
        await commands.session_rename(target.id, v);
        notice = t('g25.session_named', { name: v });
      } else if (n.kind === 'save_as' && target.kind === 'template') {
        const created = await commands.save_template_as(target.id, v);
        target = { kind: 'template', id: created.id };
        await open(target);
      } else if (n.kind === 'rename' && n.id) {
        await commands.templates_rename(n.id, v);
      }
      await refresh();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  /** 写す（Ctrl+C）：層を選んでいれば層、無ければ選んだまとまり（決め49）。 */
  function copy() {
    if (!template) return;
    const b = template.blocks.filter((x) => selected.includes(x.id));
    const l = b[0]?.layers.find((x) => x.id === selectedLayer);
    if (l) clip.copyLayers([l]);
    else if (b.length) clip.copyBlocks(b);
  }
  /** 貼る（Ctrl+V）：id を付け直して1段で。写真の範囲ではまとまりを貼れない。 */
  async function paste() {
    const c = clip.current();
    if (!c || !template) return;
    const ops = clip.pasteOps(c, selected[0] ?? template.blocks[0]?.id ?? null, photoScope);
    if (!ops) {
      notice = t('g25.paste_block_photo');
      return;
    }
    await applyMany(ops);
  }
  async function goto(seq: number) {
    if (!target) return;
    await commands.goto(target, seq);
    await refresh();
  }
  async function create() {
    const tp = await commands.templates_create();
    await open({ kind: 'template', id: tp.id });
  }
  function rename(tp: Template) {
    naming = { kind: 'rename', value: tp.name, id: tp.id };
  }
  /** テンプレートの一覧の並べ替え（第4章 8.1。決め61）：つまみのドラッグと Alt＋上下。 */
  async function reorderTo(id: string, to: number) {
    const ids = templates.map((x) => x.id);
    const from = ids.indexOf(id);
    if (from < 0 || to < 0 || to >= ids.length || from === to) return;
    ids.splice(to, 0, ids.splice(from, 1)[0]!);
    await commands.templates_reorder(ids);
    templates = await commands.templates_list();
  }
  function tplKey(e: KeyboardEvent, id: string) {
    if (!(e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown'))) return;
    e.preventDefault();
    const i = templates.findIndex((x) => x.id === id);
    void reorderTo(id, e.key === 'ArrowUp' ? i - 1 : i + 1);
  }
  async function endTplDrag() {
    if (dragTpl && overTpl && dragTpl !== overTpl) {
      await reorderTo(
        dragTpl,
        templates.findIndex((x) => x.id === overTpl),
      );
    }
    dragTpl = null;
    overTpl = null;
  }
  /** 写真を開く（写真1枚の作業を作る。第4章 11.1・13.1。決め62）。用途は SNS 用で作り、書き出しの選びは G-08 で入れる。 */
  async function openPhoto() {
    if (!target || target.kind !== 'template') return;
    const f = await commands.pick_files(await commands.photo_extensions());
    if (!f[0]) return;
    failure = null;
    try {
      const s = await commands.create_session({
        name: f[0].split(/[\\/]/).pop() ?? 'photo',
        photos: [f[0]],
        template_id: target.id,
        purpose: 'sns',
        shoot: null,
        id_in_filename: store.setting<boolean>('export.id_in_filename') !== false,
        presets: [],
        coholder: null,
        grant_id: null,
        dest: null,
        // 段は写真の選択（続きからは G-25。ui の段1設計 決め71）
        editing: true,
      });
      await open({ kind: 'session', id: s.id, photo: 0 });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  /** 最近使った色（第10章 10「8つまで」。決め63 の(a)）：自動でない色を当てたら先頭に入れる。 */
  async function rememberColor(c: string) {
    if (!c.startsWith('#')) return;
    const next = [c, ...recent.filter((x) => x !== c)].slice(0, 8);
    await commands.set_setting('edit.recent_colors', next);
    store.settings = await commands.get_settings();
  }
  /** 作業のテンプレートに新しい版がある時の取り込み（第4章 8.2、第10章 3.7。決め61）。 */
  async function adopt() {
    if (!target || target.kind !== 'session') return;
    await commands.adopt_template_version(target.id);
    await refresh();
  }
  async function del(v: string | null) {
    if (v === 'delete' && deleting) {
      await commands.templates_delete(deleting.id);
      target = null;
      await loadTemplates();
    }
    deleting = null;
  }
  /** `.nrsdtpl` の書き出し（第4章 8.3。決め40）：持ち込みのフォントの行があれば入れるかを確かめる（既定は入れない）。 */
  async function exportTpl(tp: Template) {
    const d = await commands.pick_folder();
    if (!d) return;
    if ((tp.assets ?? []).some((a) => a.kind === 'font')) exportAsk = { tp, dir: d };
    else await commands.templates_export(tp.id, d, false);
  }
  async function exportChosen(v: string | null) {
    const a = exportAsk;
    exportAsk = null;
    if (!a || v === null) return;
    await commands.templates_export(a.tp.id, a.dir, v === 'with_fonts');
  }
  /** 取り込みの結果を示す（決め74。第4章 9.2）：断った理由は誤りの表示、ほかは知らせの文。開いている文書は替えない。 */
  async function importTpl() {
    const f = await commands.pick_files(['nrsdtpl']);
    if (!f[0]) return;
    await importFrom(f[0]);
  }
  /** 道から取り込む（選んだファイル、または確認済みの相手から届いたテンプレート。決め146）。 */
  async function importFrom(path: string) {
    failure = null;
    notice = null;
    try {
      const r = await commands.templates_import(path);
      if (r === 'AlreadyHave') {
        notice = t('g25.import_already_have');
        return;
      }
      // 生成した型は、ほかの場合の鍵を「無いはず」（`?: never`）として持つので、値の有無で場合を分ける
      if (r.Rejected) {
        failure = eventNumber(r.Rejected);
        return;
      }
      if (r.Imported) notice = t('g25.import_done', { name: r.Imported.name });
      else if (r.NewVersion)
        notice = t('g25.import_new_version', { name: r.NewVersion.name, version: r.NewVersion.version });
      else if (r.ImportedAsCopy) notice = t('g25.import_as_copy', { name: r.ImportedAsCopy.name });
      await loadTemplates();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  async function importFont() {
    fontNotice = true;
  }
  async function importFontConfirmed(v: string | null) {
    fontNotice = false;
    if (v !== 'ok') return;
    const f = await commands.pick_files(['ttf', 'otf']);
    if (f[0]) {
      const name = await commands.import_font(f[0]);
      void name;
      fontsList = await commands.fonts_list();
    }
  }
  async function importImage(block: string | undefined = selected[0]) {
    // 取り込める形式は PNG と JPEG に限る（第4章 5）
    const f = await commands.pick_files(['png', 'jpg', 'jpeg']);
    if (f[0] && block) {
      const asset = await commands.import_layer_image(f[0]);
      await apply({
        kind: 'add_layer',
        block,
        layer: {
          id: crypto.randomUUID(),
          name: f[0].split(/[\\/]/).pop() ?? 'image',
          visible: true,
          locked: false,
          opacity: 1,
          offset: [0, 0],
          rotation: 0,
          kind: 'image',
          asset,
          width: 0.2,
          recolor: 'none',
        },
      });
    }
  }
  async function setSample(kind: string) {
    if (!target || target.kind !== 'template') return;
    const f = await commands.pick_files(['jpg', 'jpeg', 'png']);
    if (f[0]) {
      await commands.set_sample_photo(target.id, kind, f[0]);
      canvas?.refresh();
    }
  }
  async function checkGlyphs() {
    const b = template?.blocks.find((x) => x.id === selected[0]);
    const l = b?.layers.find((x) => x.id === selectedLayer);
    if (l && l.kind === 'text') {
      // 書式のフォントの並びを渡し、配置と同じ鎖で見る（決め86・app-client の決め91）
      const text = l.content;
      missing = await commands.missing_glyphs(text, l.style.fonts, l.style.direction === 'vertical');
      glyphText = text;
    }
  }
  $effect(() => {
    void selectedLayer;
    checkGlyphs();
  });
  const block = $derived(template?.blocks.find((b) => b.id === selected[0]) ?? null);
  const layer = $derived(block?.layers.find((l) => l.id === selectedLayer) ?? null);
</script>

<!-- 灰色の地は画布（写真を置く所）だけ。帯と欄は通常の地（第10章 2.1・2.3。ui の段1設計 決め224） -->
<section aria-labelledby="g25-title" class="layout">
  <header class="top row">
    <h1 id="g25-title" class="state" data-testid="g25-state" data-target={target?.id ?? ''}>
      {mode === 'template'
        ? t('g25.state_template', { name: template?.name ?? '' })
        : t('g25.state_session', {
            name: template?.name ?? '',
            // 開いた写真の名は作業の写真の並びから番号で引く（行き先は番号だけを渡す。ui の段1設計 決め255）
            photo:
              sessionRows.find((r) => target?.kind === 'session' && r.index === target.photo)?.name ?? '',
          })}
    </h1>
    <!-- 保存の状態の表示は設定で切れる。失敗は必ず出す（第10章 3.7・10。決め63 の(b)） -->
    {#if store.saveState && !store.saveState.ok}<span
        class="warn"
        use:announce={'alert'}
        data-testid="save-failed"
        >{t('notice.save_failed.text')}
        <!-- 理由（第4章 11.3。ui の決め116） -->
        {#if store.saveState.error}{err(store.saveState.error).what}
          <span class="num" lang="en">{store.saveState.error}</span>{/if}</span
      >{:else if showSaved}<span
        class="note"
        use:announce
        data-testid="g25-save-state"
        data-saved={store.saveState?.saved_at ?? ''}
        data-session={store.saveState?.session ?? ''}
        >{store.saveState
          ? t('g25.saved_at', { time: formatDate(store.lang, store.saveState.saved_at) })
          : t('g25.autosave')}</span
      >{/if}
    <div class="grow"></div>
    <Button testid="g25-save" onclick={save} disabled={readOnly}>{t('common.save')}</Button>
    {#if mode === 'template'}
      <Button testid="g25-save-as" onclick={() => (naming = { kind: 'save_as', value: template?.name ?? '' })}
        >{t('g25.save_as')}</Button
      >
    {:else}
      <Button testid="g25-save-to-template" onclick={saveToTemplate} disabled={readOnly}
        >{t('g25.save_to_template')}</Button
      >
    {/if}
    <Button testid="g25-undo" onclick={() => action('undo')}>{t('common.undo')}</Button>
    <Button testid="g25-redo" onclick={() => action('redo')}>{t('common.redo')}</Button>
    <Button onclick={() => (showHistory = !showHistory)} ariaLabel={t('g25.history')}
      >{t('g25.history')}</Button
    >
  </header>
  <section class="left" aria-label={t('g25.left_label')}>
    {#if mode === 'template'}
      <h2>{t('g25.templates')}</h2>
      <ul class="tpl">
        {#each templates as tp (tp.id)}
          <li
            class:sel={target?.kind === 'template' && target.id === tp.id}
            class:over={overTpl === tp.id}
            onpointerover={() => {
              if (dragTpl) overTpl = tp.id;
            }}
          >
            <button
              class="grip"
              aria-label={t('g25.reorder', { name: tp.name })}
              onpointerdown={(e) => {
                dragTpl = tp.id;
                (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
              }}
              onpointerup={endTplDrag}
              onkeydown={(e) => tplKey(e, tp.id)}>⋮⋮</button
            >
            <button class="tname" onclick={() => open({ kind: 'template', id: tp.id })}
              >{tp.name}
              <span class="note">v{tp.version}</span
              >{#if target?.kind === 'template' && target.id === tp.id && template && template.version === tp.version && JSON.stringify(template.blocks) !== JSON.stringify(tp.blocks)}
                <span class="note">{sep()}{t('g25.draft')}</span>{/if}</button
            >
            <Button ariaLabel={t('common.rename')} onclick={() => rename(tp)}>…</Button>
          </li>
        {/each}
      </ul>
      <div class="row">
        <Button testid="g25-new-template" onclick={create}>{t('g25.new_template')}</Button>
        {#if target?.kind === 'template'}
          {@const ti = templates.findIndex((x) => x.id === target!.id)}
          <!-- ドラッグしない並べ替え（WCAG 2.5.7。第4章 8.1。決め188）：開いているテンプレートを1つずつ動かす -->
          <Button testid="g25-template-up" disabled={ti <= 0} onclick={() => reorderTo(target!.id, ti - 1)}
            >{t('g25.template_up')}</Button
          >
          <Button
            testid="g25-template-down"
            disabled={ti < 0 || ti >= templates.length - 1}
            onclick={() => reorderTo(target!.id, ti + 1)}>{t('g25.template_down')}</Button
          >
          <Button testid="g25-open-photo" onclick={openPhoto}>{t('g25.open_photo')}</Button>
          <Button onclick={() => commands.templates_duplicate(target!.id).then(loadTemplates)}
            >{t('common.duplicate')}</Button
          >
          <Button onclick={() => exportTpl(template!)}>{t('g25.export_tpl')}</Button>
          <Button variant="danger" onclick={() => (deleting = template)}>{t('common.delete')}</Button>
        {/if}
        <Button testid="g25-import" onclick={importTpl}>{t('g25.import_tpl')}</Button>
      </div>
      <!-- 確認済みの相手へ直接送る（第4章 8.3。持ち込みのフォントは入れない。決め131） -->
      {#if target?.kind === 'template' && confirmedPeers.length}
        <div class="row">
          <label class="sel"
            >{t('g25.send_to')}
            <select data-testid="g25-send-peer" bind:value={sendPeer}
              >{#each confirmedPeers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select
            >
          </label>
          <Button testid="g25-send-tpl" onclick={sendTpl}>{t('g25.send_tpl')}</Button>
        </div>
      {/if}
      <h3>{t('g25.sample')}</h3>
      <div class="row">
        {#each ['bright', 'dark', 'portrait', 'landscape'] as k (k)}<Button onclick={() => setSample(k)}
            >{t(`g25.sample_${k}`)}</Button
          >{/each}
      </div>
    {:else}
      <Button testid="g25-back" onclick={() => router.back()}>{t('common.back')}</Button>
      {#if readOnly}<p class="warn" use:announce data-testid="g25-read-only">{t('g25.read_only')}</p>{/if}
      {#if sessionView?.template_newer}
        <p class="note" data-testid="g25-template-newer">{t('notice.template_newer.text')}</p>
        <Button onclick={adopt} disabled={readOnly}>{t('g09.adopt_version')}</Button>
      {/if}
      <!-- 作業を開いた時の写真の問題（G-09 と同じ文。場所の選び直しは G-09。第4章 11.4・11.6。決め147） -->
      {#if sessionView && sessionView.restored_from !== null}<p
          class="note"
          use:announce
          data-testid="g25-restored"
        >
          {t('g09.restored_from', { seq: sessionView.restored_from })}
        </p>{/if}
      {#if sessionView?.missing.length}
        <p class="warn" data-testid="g25-missing">{t('g09.missing', { n: sessionView.missing.length })}</p>
      {/if}
      {#if sessionView?.changed.length}<p class="note">
          {t('g09.changed', { n: sessionView.changed.length })}
        </p>{/if}
      {#if sessionView?.broken.length}<p class="note">
          {t('g09.broken', { n: sessionView.broken.length })}
        </p>{/if}
      {#if sessionView && (sessionView.missing.length || sessionView.broken.length)}
        <Button testid="g25-fix-in-grid" onclick={() => router.go('G09', { session: sessionView!.id })}
          >{t('g25.fix_in_grid')}</Button
        >
      {/if}
      <h2>{t('g25.session_photos')}</h2>
      <ul class="tpl" data-testid="g25-session-photos">
        {#each sessionRows as r (r.index)}
          <li class:sel={target?.kind === 'session' && target.photo === r.index}>
            <button
              class="tname"
              onclick={() =>
                target?.kind === 'session' && open({ kind: 'session', id: target.id, photo: r.index })}
              >{r.name}</button
            >
          </li>
        {/each}
      </ul>
    {/if}
    <div class="row">
      <Button onclick={importFont}>{t('g25.import_font')}</Button>
      <Button onclick={() => importImage()} disabled={!selected[0]}>{t('g25.import_image')}</Button>
    </div>
    {#if template}
      <LayerList
        blocks={template.blocks}
        selectedBlock={selected[0] ?? null}
        {selectedLayer}
        onselect={(b, l) => {
          selected = [b];
          selectedLayer = l;
        }}
        onop={apply}
        onaddimage={(b) => importImage(b)}
      />
    {/if}
  </section>
  <div class="center">
    {#if target}
      <Canvas
        bind:this={canvas}
        {target}
        {template}
        bind:selected
        bind:selectedLayer
        bind:compare={comparing}
        readonly={readOnly}
        onchange={apply}
        onchangeMany={applyMany}
        onaction={action}
      />
    {/if}
  </div>
  <section class="right" aria-label={t('g25.right_label')}>
    {#if showHistory}
      <h2>{t('g25.history')}</h2>
      <ol class="history">
        {#each [...history].reverse() as [h, active] (h.seq)}<li>
            <button class:undone={!active} onclick={() => goto(h.seq)}
              >{stepText(h.label)} <span class="note">{formatDate(store.lang, h.at)}</span></button
            >
          </li>{/each}
      </ol>
    {/if}
    {#if block}
      <Inspector
        {block}
        {layer}
        fonts={fontsList}
        {inserts}
        {templateColors}
        photoOnly={photoOnly.includes(layer?.id ?? '')}
        onpickColor={() => canvas?.pickColor() ?? Promise.resolve(null)}
        onusedcolor={rememberColor}
        oncopystyle={(s) => clip.copyStyle(s)}
        onpastestyle={() => {
          const s = clip.currentStyle();
          if (s && selectedLayer) void applyMany(clip.styleOps(s, [selectedLayer]));
        }}
        recentColors={recent}
        sessionMode={mode === 'session'
          ? target?.kind === 'session' && target.photo !== null
            ? 'photo'
            : 'all'
          : null}
        onop={applyOrScope}
      />
      {#if missing.length}
        <!-- 層の中身を写し、足りない字の下に印（第4章 3.4。読み上げは下の警告の行。決め86） -->
        <p class="glyph-marks" aria-hidden="true" data-testid="g25-glyph-marks">
          {#each glyphMarks as m, n (n)}<span class:miss={m.miss}>{m.ch}</span>{/each}
        </p>
        <p class="warn" use:announce={'alert'}>
          {t('g25.missing_glyphs', { chars: missing.join(' ') })}
        </p>
      {/if}
    {:else}
      <p class="note">{t('g25.select_hint')}</p>
    {/if}
    {#if template && mode === 'template'}
      <label class="chk"
        ><input
          type="checkbox"
          checked={template.delivery_too}
          onchange={(e) =>
            apply({ kind: 'set_delivery_too', delivery_too: (e.currentTarget as HTMLInputElement).checked })}
        />
        {t('g25.delivery_too')}</label
      >
    {/if}
  </section>
  <footer class="bottom row">
    {#if failure}<ErrorView number={failure} />{/if}
    {#if notice}<p class="note" use:announce data-testid="g25-notice">{notice}</p>{/if}
    {#if target}
      <!-- 押す間だけ可視署名を隠す（第4章 9.2 の表の「前後の比較」、第10章 3.5 の G-25 の「下」。決め121） -->
      <Button
        testid="g25-compare"
        pressed={comparing}
        onpointerdown={(e) => {
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          comparing = true;
        }}
        onpointerup={() => (comparing = false)}
        onpointercancel={() => (comparing = false)}
        onpointerleave={() => (comparing = false)}
        onkeydown={(e) => compareKey(e, true)}
        onkeyup={(e) => compareKey(e, false)}>{t('g25.compare')}</Button
      >
    {/if}
    <div class="grow"></div>
    {#if mode === 'template' && target}
      <Button variant="primary" onclick={() => router.go('G08', { template: target!.id })}
        >{t('g25.export_folder')}</Button
      >
    {:else if sessionSingle && target}
      <!-- 写真1枚の作業は作業の番号だけを渡し、G-08 は写真を作業から取る（決め62） -->
      <Button
        variant="primary"
        testid="g25-export-single"
        onclick={() => router.go('G08', { session: target!.id })}>{t('g25.export_single')}</Button
      >
    {/if}
  </footer>
  <TextDialog
    open={naming !== null}
    title={naming?.kind === 'session'
      ? t('dialog.session_name.title')
      : naming?.kind === 'save_as'
        ? t('dialog.save_as.title')
        : t('dialog.rename_template.title')}
    label={t('dialog.name.label')}
    value={naming?.value ?? ''}
    okLabel={naming?.kind === 'session'
      ? t('dialog.session_name.ok')
      : naming?.kind === 'save_as'
        ? t('dialog.save_as.ok')
        : t('dialog.rename_template.ok')}
    testid="g25-name"
    onchoose={named}
  />
  <ConfirmDialog
    open={exportAsk !== null}
    title={t('dialog.export_fonts.title')}
    body={t('dialog.export_fonts.body')}
    actions={[
      { value: 'with_fonts', label: t('dialog.export_fonts.with') },
      { value: 'without_fonts', label: t('dialog.export_fonts.without') },
    ]}
    onchoose={exportChosen}
  />
  <!-- 確認済みの相手へ送る時の持ち込みのフォント（第4章 8.3。決め135） -->
  <ConfirmDialog
    open={sendAsk !== null}
    title={t('dialog.send_fonts.title')}
    body={t('dialog.export_fonts.body')}
    actions={[
      { value: 'with_fonts', label: t('dialog.send_fonts.with') },
      { value: 'without_fonts', label: t('dialog.send_fonts.without') },
    ]}
    onchoose={sendChosen}
  />
  <ConfirmDialog
    open={deleting !== null}
    title={t('dialog.delete_template.title')}
    body={t('dialog.delete_template.body')}
    actions={[{ value: 'delete', label: t('dialog.delete_template.delete'), kind: 'danger' }]}
    onchoose={del}
  />
  <ConfirmDialog
    open={fontNotice}
    title={t('dialog.font_license.title')}
    body={t('dialog.font_license.body')}
    actions={[{ value: 'ok', label: t('dialog.font_license.ok') }]}
    onchoose={importFontConfirmed}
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
    grid-template-columns: 260px 1fr 320px;
    grid-template-rows: auto 1fr auto;
    gap: var(--sp-3);
    /* 最小の高さは余白を含めて数える（content-box では 640px に上下の余白 24px が足され、最小の窓の main の中の 652px を
       越えて main が送った。決め256） */
    box-sizing: border-box;
    min-height: 640px;
    /* 窓の高さに収めた main（App の fill）の残りを埋め、中身の最小（上端・画布の最小・下端）より低くはしない（決め256） */
    flex: 1 0 auto;
    border-radius: var(--radius);
    padding: var(--sp-3);
  }
  .top,
  .bottom {
    grid-column: 1 / -1;
  }
  .center {
    /* 最小の窓（1024×700、字の倍率 1）で上端・画布・下端が送らずに収まる画布の最小（決め256 の (d)）。上端 100px・
       下端 44px・「表示を動かす」の2行 92px と間と余白で、画布に残るのは 360px ほど。OS の字の高さの差の余りを見て 320px */
    --canvas-min-height: 320px;
  }
  .state {
    font-size: var(--fs-h2);
    margin: 0;
  }
  .left,
  .right {
    background: var(--c-surface);
    color: var(--c-text);
    border-radius: var(--radius-sm);
    padding: var(--sp-3);
    overflow: auto;
    /* 中身の高さを行の高さに出さず、行の高さの中を送る（画布が長い欄に引かれて伸びない。決め256 の (b)） */
    contain: size;
  }
  .tpl {
    list-style: none;
    padding: 0;
    /* 一覧が長くても下の層の一覧に届くよう、上限の中を送る（G-09 の履歴の一覧と同じ上限。決め256 の (c)） */
    max-height: 200px;
    overflow: auto;
  }
  .tpl li {
    display: flex;
    align-items: center;
  }
  .tpl li.sel .tname {
    color: var(--c-primary);
    font-weight: 700;
  }
  .tpl li.over {
    outline: 2px dashed var(--c-accent);
  }
  .grip {
    cursor: grab;
    background: none;
    border: 0;
    color: var(--c-muted);
    /* 的の大きさ（第10章 2.7。e2e の測りで 32〜38×44 だった。ui の段1設計 決め174 の (d)） */
    min-width: var(--target);
    min-height: var(--target);
  }
  .tname {
    flex: 1;
    /* 名は利用者が入れる。空白の無い長い名も欄の中で折り返す（左の欄を横に動かさない。決め208） */
    min-width: 0;
    overflow-wrap: anywhere;
    background: none;
    border: 0;
    text-align: left;
    color: inherit;
    font: inherit;
    cursor: pointer;
    min-height: var(--target);
  }
  .history button {
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    min-height: var(--target);
    text-align: left;
  }
  .undone {
    color: var(--c-muted);
    text-decoration: line-through;
  }
  .warn {
    color: var(--c-warn);
  }
  .glyph-marks {
    white-space: pre-wrap;
  }
  .glyph-marks .miss {
    text-decoration: underline wavy var(--c-danger);
    text-underline-offset: 4px;
  }
  .chk {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    min-height: var(--target);
  }
</style>
