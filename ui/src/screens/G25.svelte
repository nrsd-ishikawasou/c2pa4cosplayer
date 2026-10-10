<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-25 画像編集（第10章 3.3・3.5、第4章 8・9・10.5・11・13.1）。「テンプレートを直す」と「作業を直す」の2つの状態。
  import { onMount } from 'svelte';
  import { api, AppError } from '$lib/api';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import { formatDate } from '$lib/format';
  import type { EditTarget, HistoryStep, Template } from '$lib/types';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Canvas from '$editor/Canvas.svelte';
  import Inspector from '$editor/Inspector.svelte';
  import LayerList from '$editor/LayerList.svelte';
  let { router }: ScreenProps = $props();
  let templates = $state<Template[]>([]);
  let target = $state<EditTarget | null>((router.params.target as EditTarget | undefined) ?? null);
  let template = $state<Template | null>(null);
  let selected = $state<string[]>([]);
  let selectedLayer = $state<string | null>(null);
  let history = $state<[HistoryStep, boolean][]>([]);
  let showHistory = $state(false);
  let failure = $state<string | null>(null);
  let deleting = $state<Template | null>(null);
  let fontNotice = $state(false);
  let fonts = $state<string[]>(['Klee One', 'Yomogi', 'Caveat', 'LXGW WenKai Lite']);
  let missing = $state<string[]>([]);
  let canvas = $state<Canvas | null>(null);
  const mode = $derived(target?.kind === 'session' ? 'session' : 'template');
  const sessionPhotoCount = $derived((router.params.photo_count as number | undefined) ?? 0);
  const recent = $derived((store.setting<string[]>('edit.recent_colors') ?? []) as string[]);
  const sessionSingle = $derived(mode === 'session' && sessionPhotoCount === 1);

  async function loadTemplates() {
    templates = await api.templatesList();
    if (!target && templates[0]) await open({ kind: 'template', id: templates[0].id });
  }
  async function open(tg: EditTarget) {
    failure = null;
    try {
      await api.openEdit(tg);
      target = tg;
      await refresh();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  async function refresh() {
    if (!target) return;
    templates = await api.templatesList();
    template =
      target.kind === 'template'
        ? (templates.find((x) => x.id === target!.id) ?? null)
        : (((await api.workDetail(target.id).catch(() => null)) as unknown as Template | null) ?? template);
    history = await api.history(target);
    canvas?.refresh();
  }
  onMount(async () => {
    if (target) await open(target);
    else await loadTemplates();
  });
  async function apply(op: unknown) {
    if (!target) return;
    failure = null;
    try {
      await api.applyEdit(target, op);
      await refresh();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  async function action(a: string) {
    if (!target) return;
    if (a === 'undo') await api.undo(target);
    else if (a === 'redo') await api.redo(target);
    else if (a === 'save') await save();
    else if (a === 'delete' && selectedLayer && selected[0])
      await apply({ kind: 'remove_layer', block: selected[0], layer: selectedLayer });
    else if (a === 'duplicate' && selectedLayer && selected[0])
      await apply({ kind: 'duplicate_layer', block: selected[0], layer: selectedLayer });
    await refresh();
  }
  async function save() {
    if (!target) return;
    if (target.kind === 'template') template = await api.saveTemplate(target.id);
    else await apply({ kind: 'save_to_template' });
  }
  async function goto(seq: number) {
    if (!target) return;
    await api.goto(target, seq);
    await refresh();
  }
  async function create() {
    const tp = await api.templatesCreate();
    await open({ kind: 'template', id: tp.id });
  }
  async function rename(tp: Template) {
    const name = prompt(t('g25.rename_prompt'), tp.name);
    if (name) {
      await api.templatesRename(tp.id, name);
      await refresh();
    }
  }
  async function del(v: string | null) {
    if (v === 'delete' && deleting) {
      await api.templatesDelete(deleting.id);
      target = null;
      await loadTemplates();
    }
    deleting = null;
  }
  async function exportTpl(tp: Template) {
    const d = await api.pickFolder();
    if (d) await api.templatesExport(tp.id, d);
  }
  async function importTpl() {
    const f = await api.pickFiles(['nrsdtpl']);
    if (f[0]) {
      await api.templatesImport(f[0]);
      await loadTemplates();
    }
  }
  async function importFont() {
    fontNotice = true;
  }
  async function importFontConfirmed(v: string | null) {
    fontNotice = false;
    if (v !== 'ok') return;
    const f = await api.pickFiles(['ttf', 'otf']);
    if (f[0]) {
      const name = await api.importFont(f[0]);
      fonts = [...fonts, name];
    }
  }
  async function importImage() {
    const f = await api.pickFiles(['png', 'jpg', 'jpeg', 'webp']);
    if (f[0] && selected[0]) {
      const asset = await api.importLayerImage(f[0]);
      await apply({
        kind: 'add_layer',
        block: selected[0],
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
    const f = await api.pickFiles(['jpg', 'jpeg', 'png']);
    if (f[0]) {
      await api.setSamplePhoto(target.id, kind, f[0]);
      canvas?.refresh();
    }
  }
  async function checkGlyphs() {
    const b = template?.blocks.find((x) => x.id === selected[0]);
    const l = b?.layers.find((x) => x.id === selectedLayer);
    if (l && l.kind === 'text')
      missing = await api.missingGlyphs(
        l.content,
        l.style.fonts[0]?.name ?? null,
        l.style.direction === 'vertical',
      );
  }
  $effect(() => {
    void selectedLayer;
    checkGlyphs();
  });
  const block = $derived(template?.blocks.find((b) => b.id === selected[0]) ?? null);
  const layer = $derived(block?.layers.find((l) => l.id === selectedLayer) ?? null);
</script>

<section aria-labelledby="g25-title" class="layout" data-work>
  <header class="top row">
    <h1 id="g25-title" class="state">
      {mode === 'template'
        ? t('g25.state_template', { name: template?.name ?? '' })
        : t('g25.state_session', {
            name: template?.name ?? '',
            photo: String(router.params.photo_name ?? ''),
          })}
    </h1>
    <span class="note" aria-live="polite"
      >{store.saveState
        ? store.saveState.ok
          ? t('g25.saved_at', { time: formatDate(store.lang, store.saveState.saved_at) })
          : t('notice.save_failed.text')
        : t('g25.autosave')}</span
    >
    <div class="grow"></div>
    <Button onclick={save}>{mode === 'template' ? t('common.save') : t('g25.save_to_template')}</Button>
    <Button onclick={() => action('undo')}>{t('common.undo')}</Button>
    <Button onclick={() => action('redo')}>{t('common.redo')}</Button>
    <Button onclick={() => (showHistory = !showHistory)} ariaLabel={t('g25.history')}
      >{t('g25.history')}</Button
    >
  </header>
  <section class="left" aria-label={t('g25.left_label')}>
    {#if mode === 'template'}
      <h2>{t('g25.templates')}</h2>
      <ul class="tpl">
        {#each templates as tp (tp.id)}
          <li class:sel={target?.kind === 'template' && target.id === tp.id}>
            <button class="tname" onclick={() => open({ kind: 'template', id: tp.id })}
              >{tp.name} <span class="note">v{tp.version}</span></button
            >
            <Button ariaLabel={t('common.rename')} onclick={() => rename(tp)}>…</Button>
          </li>
        {/each}
      </ul>
      <div class="row">
        <Button onclick={create}>{t('g25.new_template')}</Button>
        {#if target?.kind === 'template'}
          <Button onclick={() => api.templatesDuplicate(target!.id).then(loadTemplates)}
            >{t('common.duplicate')}</Button
          >
          <Button onclick={() => exportTpl(template!)}>{t('g25.export_tpl')}</Button>
          <Button variant="danger" onclick={() => (deleting = template)}>{t('common.delete')}</Button>
        {/if}
        <Button onclick={importTpl}>{t('g25.import_tpl')}</Button>
      </div>
      <h3>{t('g25.sample')}</h3>
      <div class="row">
        {#each ['bright', 'dark', 'portrait', 'landscape'] as k (k)}<Button onclick={() => setSample(k)}
            >{t(`g25.sample_${k}`)}</Button
          >{/each}
      </div>
    {:else}
      <Button onclick={() => router.back()}>{t('common.back')}</Button>
    {/if}
    <div class="row">
      <Button onclick={importFont}>{t('g25.import_font')}</Button>
      <Button onclick={importImage} disabled={!selected[0]}>{t('g25.import_image')}</Button>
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
      />
    {/if}
  </section>
  <div class="center">
    {#if target}
      <Canvas bind:this={canvas} {target} {template} bind:selected onchange={apply} onaction={action} />
    {/if}
  </div>
  <section class="right" aria-label={t('g25.right_label')}>
    {#if showHistory}
      <h2>{t('g25.history')}</h2>
      <ol class="history">
        {#each [...history].reverse() as [h, active] (h.seq)}<li>
            <button class:undone={!active} onclick={() => goto(h.seq)}
              >{t(h.label)} <span class="note">{formatDate(store.lang, h.at)}</span></button
            >
          </li>{/each}
      </ol>
    {/if}
    {#if block}
      <Inspector
        {block}
        {layer}
        {fonts}
        recentColors={recent}
        sessionMode={mode === 'session' ? 'all' : null}
        onop={apply}
      />
      {#if missing.length}<p class="warn" role="alert">
          {t('g25.missing_glyphs', { chars: missing.join(' ') })}
        </p>{/if}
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
    <div class="grow"></div>
    {#if mode === 'template' && target}
      <Button variant="primary" onclick={() => router.go('G08', { template: target!.id })}
        >{t('g25.export_folder')}</Button
      >
    {:else if sessionSingle && target}
      <Button
        variant="primary"
        onclick={() => router.go('G08', { photo: router.params.photo_path, session: target!.id })}
        >{t('g25.export_single')}</Button
      >
    {/if}
  </footer>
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
  .layout {
    display: grid;
    grid-template-columns: 260px 1fr 320px;
    grid-template-rows: auto 1fr auto;
    gap: var(--sp-3);
    min-height: 640px;
    border-radius: var(--radius);
    padding: var(--sp-3);
  }
  .top,
  .bottom {
    grid-column: 1 / -1;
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
  }
  .tpl {
    list-style: none;
    padding: 0;
  }
  .tpl li {
    display: flex;
    align-items: center;
  }
  .tpl li.sel .tname {
    color: var(--c-primary);
    font-weight: 700;
  }
  .tname {
    flex: 1;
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
    min-height: 32px;
    text-align: left;
  }
  .undone {
    color: var(--c-muted);
    text-decoration: line-through;
  }
  .warn {
    color: var(--c-warn);
  }
  .chk {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    min-height: var(--target);
  }
</style>
